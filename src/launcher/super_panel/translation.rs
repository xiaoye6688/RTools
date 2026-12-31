//! 翻译在后台执行。协议与地址共同确定访问凭据，失败不转发到其他服务。
use super::{
    Arc, AtomicBool, Event, Launcher, Msg, Ordering, Panel, ResultView, Task, Translator, blocking,
};
use rtools_i18n::tr;
use rtools_store::AiProfile;
use rtools_translate::{Provider, ai};
use rtools_utilities::credentials;
use std::fmt;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::launcher) enum Language {
    #[default]
    Smart,
    Target(&'static str, &'static str),
}

impl Language {
    pub(super) const ALL: [Self; 8] = [
        Self::Smart,
        Self::Target("zh-CN", "简体中文"),
        Self::Target("en", "英语"),
        Self::Target("ja", "日语"),
        Self::Target("ko", "韩语"),
        Self::Target("fr", "法语"),
        Self::Target("de", "德语"),
        Self::Target("es", "西班牙语"),
    ];

    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Smart => "smart",
            Self::Target(code, _) => code,
        }
    }
    pub(super) fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| v.code() == code)
            .unwrap_or_default()
    }
    pub(super) fn target(self, text: &str) -> &'static str {
        if self != Self::Smart {
            return self.code();
        }
        rtools_translate::smart_target(text)
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Smart => tr("智能互译"),
            Self::Target(_, name) => tr(name),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::launcher) enum Service {
    Google,
    Memory,
    Libre,
    Custom,
    Chat,
    Responses,
    Claude,
    Gemini,
    Ollama,
}

impl Service {
    pub(super) const ALL: [Self; 9] = [
        Self::Google,
        Self::Memory,
        Self::Libre,
        Self::Custom,
        Self::Chat,
        Self::Responses,
        Self::Claude,
        Self::Gemini,
        Self::Ollama,
    ];
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Memory => "memory",
            Self::Libre => "libre",
            Self::Custom => "custom",
            Self::Chat => "chat",
            Self::Responses => "responses",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Ollama => "ollama",
        }
    }

    pub(super) fn from(config: &Translator) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.id() == config.service)
            .unwrap_or(Self::Google)
    }

    pub(super) fn profile(self) -> AiProfile {
        let endpoint = match self {
            Self::Chat | Self::Responses => "https://api.openai.com/v1",
            Self::Claude => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::Ollama => "http://127.0.0.1:11434/v1",
            _ => "",
        };
        AiProfile {
            endpoint: endpoint.into(),
            ..Default::default()
        }
    }

    pub(super) fn format(self) -> Option<ai::Format> {
        Some(match self {
            Self::Chat | Self::Ollama => ai::Format::Chat,
            Self::Responses => ai::Format::Responses,
            Self::Claude => ai::Format::Claude,
            Self::Gemini => ai::Format::Gemini,
            _ => return None,
        })
    }

    pub(super) fn web(self, config: &Translator) -> bool {
        self == Self::Google && !has_key(config)
    }
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Google => tr("Google 翻译"),
            Self::Memory => "MyMemory",
            Self::Libre => "LibreTranslate",
            Self::Custom => tr("自定义 JSON"),
            Self::Chat => tr("OpenAI 兼容"),
            Self::Responses => "OpenAI Responses",
            Self::Claude => "Claude Messages",
            Self::Gemini => "Google Gemini",
            Self::Ollama => tr("Ollama 本地"),
        })
    }
}

enum Adapter<'a> {
    Standard(Provider, &'a str),
    Ai(ai::Config<'a>),
}

impl<'a> Adapter<'a> {
    fn new(config: &'a Translator) -> Result<Self, String> {
        use Service::*;
        let s = Service::from(config);
        if s.id() != config.service {
            return Err(tr("请重新选择翻译服务").into());
        }
        Ok(match s {
            Google => Self::Standard(Provider::Google, ""),
            Memory => Self::Standard(Provider::MyMemory, ""),
            Libre => Self::Standard(Provider::LibreTranslate, &config.libre_url),
            Custom => Self::Standard(Provider::Custom, &config.custom_url),
            _ => {
                let profile = config.ai.get(s.id()).ok_or(tr("请先填写模型和接口地址"))?;
                if s == Ollama {
                    rtools_translate::require_local(&profile.endpoint)?;
                }
                Self::Ai(ai::Config {
                    format: s.format().ok_or(tr("未知接口格式"))?,
                    endpoint: &profile.endpoint,
                    model: &profile.model,
                    instruction: &profile.instruction,
                })
            }
        })
    }

    fn account(&self) -> Result<String, String> {
        match self {
            Self::Standard(p, url) => rtools_translate::account(*p, url),
            Self::Ai(ai) => ai.account(),
        }
    }
}

pub(super) fn account(config: &Translator) -> Result<String, String> {
    Adapter::new(config)?.account()
}

pub(super) fn has_key(config: &Translator) -> bool {
    let id = match Adapter::new(config) {
        Ok(Adapter::Ai(ai)) => ai::model_account(ai.format, ai.endpoint),
        Ok(api) => api.account(),
        Err(_) => return false,
    };
    id.is_ok_and(|id| config.accounts.contains(&id))
}

// 查询列表和翻译共用凭据逻辑。未保存的新密钥只用于当前请求。
fn request_key(
    config: &Translator,
    id: &str,
    override_key: &str,
    cancelled: &AtomicBool,
) -> Result<Option<String>, String> {
    if cancelled.load(Ordering::Acquire) {
        return Err(tr("已取消").into());
    }
    let key = if !override_key.is_empty() {
        Some(override_key.to_owned())
    } else if config.accounts.iter().any(|account| account == id) {
        Some(credentials::read(id)?.ok_or(tr("未找到凭据，请在超级面板中重新保存密钥"))?)
    } else {
        None
    };
    if cancelled.load(Ordering::Acquire) {
        return Err(tr("已取消").into());
    }
    Ok(key)
}

pub(super) fn models(
    config: &Translator,
    override_key: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<String>, String> {
    let Adapter::Ai(ai) = Adapter::new(config)? else {
        return Err(tr("请选择 AI 翻译服务").into());
    };
    let id = ai::model_account(ai.format, ai.endpoint)?;
    let key = request_key(config, &id, override_key, cancelled)?;
    ai::list_models(ai.format, ai.endpoint, key.as_deref(), cancelled)
}

pub(super) fn request(
    config: &Translator,
    input: &str,
    override_key: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let api = Adapter::new(config)?;
    let key = request_key(config, &api.account()?, override_key, cancelled)?;
    let target = Language::from_code(&config.target).target(input);
    match api {
        Adapter::Standard(p, url) => {
            rtools_translate::translate(p, url, key.as_deref(), input, target)
        }
        Adapter::Ai(ai) => ai.translate(key.as_deref(), input, target),
    }
}

pub(in crate::launcher) fn after_command(query: &str) -> Option<&str> {
    let (cmd, rest) = query.trim().split_once(char::is_whitespace)?;
    (cmd == "翻译" || cmd.eq_ignore_ascii_case("translate")).then_some(rest.trim_start())
}

pub(super) fn web_url(input: &str, language: Language) -> Result<String, String> {
    let mut url = url::Url::parse("https://translate.google.com/").map_err(|_| tr("网址无效"))?;
    url.query_pairs_mut()
        .append_pair("sl", "auto")
        .append_pair("tl", language.target(input))
        .append_pair("text", input)
        .append_pair("op", "translate");
    if url.as_str().len() > 4096 {
        return Err(tr("网页翻译网址过长，请缩短选文或切换到 API 服务").into());
    }
    Ok(url.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TranslationMode {
    Automatic,
    Configured,
    Quick,
    Web,
}

// 只有默认的网页模式才提供独立的免密钥操作。点击后仅本次使用 MyMemory。
pub(super) fn can_quick_translate(input: &str, language: Language) -> bool {
    input.len() <= 500
        && rtools_translate::source_hint(input).is_some_and(|src| src != language.target(input))
}

impl Launcher {
    pub(super) fn translate(&mut self, mode: TranslationMode) -> Task<Msg> {
        if self.smoke.is_some() {
            return Task::none();
        }
        let s = &mut self.panel.session;
        let input = s.input.clone();
        if s.translating || input.trim().is_empty() || !s.files.is_empty() {
            return Task::none();
        }
        let saved = &self.state.settings.super_panel.translator;
        if mode == TranslationMode::Automatic && !super::automatic::allowed(saved, &input) {
            return Task::none();
        }
        let mut c = if mode == TranslationMode::Quick {
            if !Service::from(saved).web(saved) || !can_quick_translate(&input, s.language) {
                return Task::none();
            }
            Translator {
                service: Service::Memory.id().into(),
                ..Translator::default()
            }
        } else {
            saved.clone()
        };
        c.target = s.language.code().into();
        if mode == TranslationMode::Web || Service::from(&c).web(&c) {
            // 只有用户主动点击网页翻译才会向外部浏览器传递文本。
            if mode == TranslationMode::Automatic {
                return Task::none();
            }
            match web_url(&input, s.language) {
                Ok(url) => return self.open_panel_url(url),
                Err(e) => s.notice = Some(e),
            }
            return Task::none();
        }
        self.panel.begin_translation(mode);
        let rev = self.panel.revision;
        let cancelled = self.panel.session.cancelled.clone();
        blocking(
            move || request(&c, &input, "", &cancelled),
            move |result| Msg::Super(Event::Translated(rev, result)),
        )
    }
}

impl Panel {
    pub(super) fn begin_translation(&mut self, mode: TranslationMode) {
        self.invalidate();
        self.session.translating = true;
        self.session.cancelled = Arc::new(AtomicBool::new(false));
        if mode == TranslationMode::Automatic {
            self.session.result_view = ResultView::Summary;
        }
    }

    pub(super) fn toggle_result(&mut self) {
        if self.session.output.is_some() {
            self.session.result_view = match self.session.result_view {
                ResultView::Summary => ResultView::Expanded,
                ResultView::Expanded => ResultView::Summary,
                ResultView::Inline | ResultView::Consent => return,
            };
        }
    }

    pub(super) fn finish(&mut self, rev: u64, result: Result<String, String>) {
        if self.revision != rev || !self.session.translating {
            return;
        }
        self.session.translating = false;
        match result {
            Ok(value) => self.session.output = Some(value),
            Err(err) if self.session.result_view == ResultView::Summary => {
                self.session.summary_error = Some(err);
            }
            Err(err) => {
                self.session.result_view = ResultView::Inline;
                self.session.notice = Some(err);
            }
        }
    }
}
