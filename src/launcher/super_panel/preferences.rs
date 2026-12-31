//! 翻译设置先编辑、测试，再显式保存。更改翻译服务或地址后必须重新选择是否自动发送。
use super::{
    Arc, AtomicBool, Event, Language, Launcher, MAX_TOOLS, Msg, Ordering, Panel, Service, Task,
    Translator, blocking, desktop, translation, trigger,
};
use rtools_i18n::{tr, trf};
use rtools_utilities::credentials;
pub(super) mod models;
use models::Picker;

#[derive(Clone)]
pub(in crate::launcher) enum Change {
    Gesture(&'static str),
    Favorite(&'static str),
    Ffmpeg(bool),
    YtDlp(bool),
    Provider(Service),
    Language(Language),
    Endpoint(String),
    Model(String),
    Models(models::Action),
    Prompt(String),
    Secret(String),
    Forget(bool),
    Auto(bool),
    Test,
    Tested(u64, Result<String, String>),
    Save,
    Saved(Result<Box<Translator>, String>),
}

pub(super) struct Draft {
    pub config: Translator,
    pub secret: String,
    pub forget: bool,
    pub report: Option<Result<String, String>>,
    pub saving: bool,
    pub testing: bool,
    pub models: Picker,
    cancelled: Arc<AtomicBool>,
    seq: u64,
}

impl Draft {
    pub(super) fn new(settings: &Translator) -> Self {
        Self {
            config: settings.clone(),
            secret: String::new(),
            forget: false,
            report: None,
            saving: false,
            testing: false,
            models: Picker::default(),
            cancelled: Arc::default(),
            seq: 0,
        }
    }

    pub fn service(&self) -> Service {
        Service::from(&self.config)
    }
    pub fn endpoint(&self) -> &str {
        match self.service() {
            Service::Libre => &self.config.libre_url,
            Service::Custom => &self.config.custom_url,
            s => self.config.ai.get(s.id()).map_or("", |p| &p.endpoint),
        }
    }

    pub fn has_key(&self) -> bool {
        !self.secret.trim().is_empty() || (!self.forget && translation::has_key(&self.config))
    }

    fn update(&mut self, change: Change, saved: &Translator) {
        self.cancelled.store(true, Ordering::Release);
        self.report = None;
        self.seq = self.seq.wrapping_add(1);
        self.testing = false;
        let service = self.service();
        match change {
            Change::Provider(next) if next != service => {
                let target = self.config.target.clone();
                self.config = saved.clone();
                self.config.target = target;
                self.config.service = next.id().into();
                if next.format().is_some() {
                    self.config
                        .ai
                        .entry(next.id().into())
                        .or_insert_with(|| next.profile());
                }
                self.reset_consent();
            }
            Change::Endpoint(address) => {
                match service {
                    Service::Libre => self.config.libre_url = address,
                    Service::Custom => self.config.custom_url = address,
                    s if s.format().is_some() => {
                        self.config.ai.entry(s.id().into()).or_default().endpoint = address
                    }
                    _ => return,
                }
                self.reset_consent();
            }
            Change::Model(model) => {
                self.models.close();
                self.config.ai.entry(service.id().into()).or_default().model = model
            }
            Change::Prompt(prompt) => {
                self.config
                    .ai
                    .entry(service.id().into())
                    .or_default()
                    .instruction = prompt
            }
            Change::Secret(value) => {
                self.models = Picker::default();
                self.secret = value;
                self.forget = false;
            }
            Change::Forget(value) => {
                self.models = Picker::default();
                self.forget = value;
                self.secret.clear();
            }
            Change::Language(language) => self.config.target = language.code().into(),
            Change::Auto(on) => self.config.automatic = on,
            _ => (),
        }
        if self.service() == Service::Google && !self.has_key() {
            self.config.automatic = false;
        }
    }

    fn reset_consent(&mut self) {
        self.models = Picker::default();
        self.secret.clear();
        self.forget = false;
        self.config.automatic = false;
    }

    fn checked_key(&self) -> Result<String, String> {
        let key = self.secret.trim();
        if key.len() > 2560 || !key.bytes().all(|v| v.is_ascii_graphic()) {
            return Err(tr("请填写有效的 API 密钥，不能含空格或控制字符").into());
        }
        Ok(key.to_owned())
    }

    fn checked(&self) -> Result<(Translator, String), String> {
        let mut c = self.config.clone();
        let id = translation::account(&c)?;
        let key = self.checked_key()?;
        if self.forget {
            c.accounts.retain(|a| a != &id);
        } else if !key.is_empty() && !c.accounts.contains(&id) {
            c.accounts.push(id);
        }
        if self.service().web(&c) && c.automatic {
            return Err(tr("Google 面板内翻译需要 Cloud API 密钥，免密钥可选 MyMemory").into());
        }
        Ok((c, key))
    }

    fn start(&mut self, test: bool) -> Task<Msg> {
        if self.saving || self.testing || self.models.loading() {
            return Task::none();
        }
        self.models.close();
        let (config, key) = match self.checked() {
            Ok(pair) => pair,
            Err(e) => {
                self.report = Some(Err(e));
                return Task::none();
            }
        };
        self.report = None;
        if test {
            if self.service().web(&config) {
                self.report = Some(Err(
                    tr("请填写 Google Cloud 密钥后测试，或选择 MyMemory").into()
                ));
                return Task::none();
            }
            self.testing = true;
            self.cancelled = Arc::default();
            let cancelled = self.cancelled.clone();
            self.seq = self.seq.wrapping_add(1);
            let seq = self.seq;
            return blocking(
                move || {
                    let text = if config.target == "en" {
                        "你好，世界！"
                    } else {
                        "Hello, world!"
                    };
                    translation::request(&config, text, &key, &cancelled)
                },
                move |r| Msg::Super(Event::Configure(Change::Tested(seq, r))),
            );
        }
        self.saving = true;
        let forget = self.forget;
        blocking(
            move || {
                let id = translation::account(&config)?;
                if forget {
                    credentials::remove(&id)?;
                } else if !key.is_empty() {
                    credentials::write(&id, &key)?;
                }
                Ok(Box::new(config))
            },
            |r| Msg::Super(Event::Configure(Change::Saved(r))),
        )
    }
}

impl Panel {
    pub(in crate::launcher) fn reset_draft(&mut self, settings: &Translator) {
        self.draft.cancelled.store(true, Ordering::Release);
        if self.draft.saving {
            self.draft.models = Picker::default();
            self.draft.secret.clear();
            return;
        }
        let seq = self.draft.seq.wrapping_add(1);
        self.draft = Draft::new(settings);
        self.draft.seq = seq;
    }
}

impl Launcher {
    pub(super) fn configure_panel(&mut self, change: Change) -> Task<Msg> {
        let settings = &mut self.state.settings.super_panel;
        let draft = &mut self.panel.draft;
        match change {
            Change::Ffmpeg(value) => {
                settings.ffmpeg = value;
                self.persist();
            }
            Change::YtDlp(value) => {
                settings.yt_dlp = value;
                self.persist();
            }
            Change::Saved(result) if draft.saving => {
                draft.saving = false;
                match result {
                    Ok(mut saved) => {
                        if !saved.automatic {
                            saved.hide_auto_prompt = true;
                        }
                        settings.translator = *saved;
                        self.panel.invalidate();
                        self.persist();
                        let current = &mut self.state.settings.super_panel.translator;
                        let report = if self.dirty {
                            current.automatic = false;
                            Err(tr("配置写入失败，已暂停自动翻译。请检查数据目录后重试。").into())
                        } else {
                            Ok(tr("翻译设置已保存").into())
                        };
                        let items = std::mem::take(&mut self.panel.draft.models.items);
                        self.panel.reset_draft(current);
                        self.panel.draft.models.items = items;
                        self.panel.draft.report = Some(report);
                    }
                    Err(e) => draft.report = Some(Err(e)),
                }
            }
            Change::Tested(seq, result) if seq == draft.seq && draft.testing => {
                draft.testing = false;
                draft.report = Some(
                    result.map(|s| trf!("连接成功 · {}", super::super::views::shorten(&s, 60))),
                );
            }
            Change::Saved(_) | Change::Tested(_, _) => (),
            _ if draft.saving => (),
            Change::Models(action) => return draft.model_action(action, &settings.translator),
            Change::Gesture(value) => {
                if self.smoke.is_none()
                    && let Err(err) = desktop::set_panel_trigger(trigger(value))
                {
                    self.notice = Some(err);
                    return Task::none();
                }
                settings.gesture = value.into();
                self.notice = None;
                self.persist();
            }
            Change::Favorite(id) => {
                let tools = &mut settings.tools;
                if let Some(pos) = tools.iter().position(|s| s == id) {
                    tools.remove(pos);
                } else if tools.len() < MAX_TOOLS {
                    tools.push(id.into());
                } else {
                    self.notice = Some(tr("最多显示五个常用工具，请先取消一个").into());
                    return Task::none();
                }
                self.notice = None;
                self.persist();
            }
            Change::Save => return draft.start(false),
            Change::Test => return draft.start(true),
            other => draft.update(other, &settings.translator),
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_endpoints_invalidates_tests_keys_and_consent() {
        let saved = Translator::default();
        let mut draft = Draft::new(&saved);
        draft.update(Change::Provider(Service::Chat), &saved);
        draft.update(Change::Model("sample".into()), &saved);
        draft.update(Change::Secret("fake-test-key".into()), &saved);
        draft.update(Change::Auto(true), &saved);
        let (c, key) = draft.checked().unwrap();
        assert_eq!(key, "fake-test-key");
        assert!(!serde_json::to_string(&c).unwrap().contains(&key));
        assert!(translation::has_key(&c));
        let mut draft = Draft::new(&c);
        draft.update(Change::Secret("test-override".into()), &c);
        draft.testing = true;
        draft.cancelled = Arc::default();
        let cancel = draft.cancelled.clone();
        draft.update(Change::Endpoint("https://example.org/v1".into()), &c);
        assert!(cancel.load(Ordering::Acquire) && !draft.testing);
        assert!(!draft.has_key() && !draft.config.automatic);
        draft.update(Change::Provider(Service::Claude), &c);
        assert!(!draft.has_key());
        assert_eq!(draft.endpoint(), "https://api.anthropic.com/v1");
        draft.update(Change::Provider(Service::Chat), &c);
        assert!(draft.has_key() && !draft.config.automatic);
        draft.update(Change::Forget(true), &c);
        let (no_key, _) = draft.checked().unwrap();
        assert!(no_key.accounts.is_empty());
    }

    #[test]
    fn model_is_required_and_local_preset_never_sends_to_remote_hosts() {
        let saved = Translator::default();
        let mut draft = Draft::new(&saved);
        draft.update(Change::Provider(Service::Ollama), &saved);
        assert!(draft.checked().is_err());
        draft.update(Change::Model("demo".into()), &saved);
        for endpoint in [
            "http://127.0.0.1:11434/v1",
            "http://[::1]/v1",
            "http://localhost/v1",
        ] {
            draft.update(Change::Endpoint(endpoint.into()), &saved);
            assert!(draft.checked().is_ok());
        }
        for endpoint in ["https://example.org/v1", "https://localhost.example.org/v1"] {
            draft.update(Change::Endpoint(endpoint.into()), &saved);
            assert!(draft.checked().is_err());
        }
        draft.update(Change::Provider(Service::Google), &saved);
        draft.update(Change::Auto(true), &saved);
        assert!(!draft.config.automatic);
    }
}
