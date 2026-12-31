//! 短选文需要用户主动唤起面板并同意发送。手动翻译不受自动发送的限制。
use super::{
    Language, Launcher, Msg, ResultView, Selection, Service, Task, TranslationMode, Translator,
    translation::can_quick_translate,
};
use rtools_i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::launcher) enum Action {
    Enable,
    Dismiss,
    Retry,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Plan {
    Skip,
    Invite,
    Translate,
}

// 只放行短单行文字，保守排除网址、邮箱、路径、文件名和带参数的选区。
// 不依赖平台的路径解析规则，Windows 与 macOS 都要跳过对方的路径。
fn short_text(text: &str) -> bool {
    let mut has_letter = false;
    let mut after_dot = false;
    for (index, c) in text.chars().enumerate() {
        if index >= 80
            || c.is_control()
            || matches!(
                c,
                '\u{2028}' | '\u{2029}' | '/' | '\\' | '@' | '=' | ':' | '{' | '}'
            )
            || (after_dot && c.is_alphanumeric())
        {
            return false;
        }
        has_letter |= c.is_alphabetic();
        after_dot = matches!(c, '.' | '．');
    }
    has_letter
}

fn for_text(config: &Translator, text: &str) -> Plan {
    if !short_text(text) {
        return Plan::Skip;
    }
    let service = Service::from(config);
    if service.id() != config.service {
        return Plan::Skip;
    }
    let web = service.web(config);
    if (web || service == Service::Memory)
        && !can_quick_translate(text, Language::from_code(&config.target))
    {
        return Plan::Skip;
    }
    if config.automatic && !web {
        Plan::Translate
    } else if !config.hide_auto_prompt && (web || service == Service::Memory) {
        Plan::Invite
    } else {
        Plan::Skip
    }
}

pub(super) fn plan(
    config: &Translator,
    external: bool,
    selected: &Result<Selection, String>,
) -> Plan {
    match selected {
        Ok(Selection::Text(text)) if external => for_text(config, text),
        _ => Plan::Skip,
    }
}

pub(super) fn allowed(config: &Translator, text: &str) -> bool {
    for_text(config, text) == Plan::Translate
}

fn consent(config: &Translator, action: Action) -> Translator {
    let mut next = config.clone();
    next.hide_auto_prompt = true;
    next.automatic = action == Action::Enable;
    if next.automatic {
        next.service = Service::Memory.id().into();
    }
    next
}

impl Launcher {
    // 使用真实的短选文判定与结果显示，隔离自检只注入合成的响应。
    pub(super) fn sample_short_word(&mut self, page: &str) -> Task<Msg> {
        assert!(self.smoke.is_some());
        if page == "super-consent" {
            let _ = self.panel_action(super::Event::RestoreOriginal);
            assert_eq!(
                self.panel.input(),
                "Build small tools that work beautifully together."
            );
        }
        let settings = &mut self.state.settings;
        settings.theme = "light".into();
        let config = &mut settings.super_panel.translator;
        *config = Translator::default();
        let selected = Ok(Selection::Text("Activity".into()));
        if page == "super-consent" {
            let task = self.present_panel(selected, true);
            assert!(self.panel.session.result_view == ResultView::Consent);
            return task;
        }
        *config = consent(config, Action::Enable);
        assert!(plan(config, true, &selected) == Plan::Translate);
        let task = self.present_panel(selected, true);
        self.panel.begin_translation(TranslationMode::Automatic);
        let response = if page == "super-activity" {
            self.panel.direction = rtools_desktop::PanelDirection::Up;
            Ok("活动".into())
        } else {
            self.panel.direction = rtools_desktop::PanelDirection::Down;
            Err(tr("翻译服务未返回有效译文，请检查接口配置").into())
        };
        self.panel.finish(self.panel.revision, response);
        assert!(self.panel.session.result_view == ResultView::Summary);
        task
    }

    pub(super) fn short_translation(&mut self, revision: u64, action: Action) -> Task<Msg> {
        let s = &self.panel.session;
        if revision != self.panel.revision || self.smoke.is_some() || self.panel.draft.saving {
            return Task::none();
        }
        let config = &self.state.settings.super_panel.translator;
        if action == Action::Retry {
            return if s.result_view == ResultView::Summary && s.summary_error.is_some() {
                self.translate(TranslationMode::Automatic)
            } else {
                Task::none()
            };
        }
        if s.result_view != ResultView::Consent || for_text(config, &s.input) != Plan::Invite {
            return Task::none();
        }
        let next = consent(config, action);
        let previous = std::mem::replace(&mut self.state.settings.super_panel.translator, next);
        self.persist();
        let current = &mut self.state.settings.super_panel.translator;
        if self.dirty {
            // 授权未写入时不能发请求，也不能在下一次保存其他配置时意外生效。
            *current = previous;
            self.panel.session.notice =
                Some(tr("配置写入失败，已暂停自动翻译。请检查数据目录后重试。").into());
            return Task::none();
        }
        self.panel.reset_draft(current);
        if action == Action::Enable {
            self.translate(TranslationMode::Automatic)
        } else {
            self.panel.invalidate();
            Task::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::super_panel::{Panel, translation};

    #[test]
    fn activity_requires_consent_and_respects_a_saved_opt_out() {
        let word = Ok(Selection::Text("Activity".into()));
        let initial = Translator::default();
        assert!(plan(&initial, true, &word) == Plan::Invite);
        assert!(plan(&initial, false, &word) == Plan::Skip);
        assert!(!allowed(&initial, "Activity"));
        let dismissed = consent(&initial, Action::Dismiss);
        assert_eq!(dismissed.service, "google");
        assert!(!dismissed.automatic && plan(&dismissed, true, &word) == Plan::Skip);

        let mut enabled = consent(&initial, Action::Enable);
        assert_eq!(enabled.service, "memory");
        assert!(enabled.automatic && plan(&enabled, true, &word) == Plan::Translate);
        assert!(plan(&enabled, false, &word) == Plan::Skip);
        enabled.automatic = false;
        let saved = serde_json::to_vec(&enabled).unwrap();
        let loaded: Translator = serde_json::from_slice(&saved).unwrap();
        assert!(plan(&loaded, true, &word) == Plan::Skip);
    }

    #[test]
    fn automatic_requests_do_not_silently_switch_providers_or_send_to_the_web() {
        let mut google = Translator {
            automatic: true,
            ..Translator::default()
        };
        assert!(!allowed(&google, "Activity"));
        google.accounts.push(translation::account(&google).unwrap());
        assert!(allowed(&google, "Activity"));
        google.automatic = false;
        assert!(for_text(&google, "Activity") == Plan::Skip);
        google.service = "unknown".into();
        google.automatic = true;
        assert!(for_text(&google, "Activity") == Plan::Skip);
        let mut memory = consent(&google, Action::Enable);
        memory.target = "en".into();
        assert!(for_text(&memory, "Activity") == Plan::Skip);
        assert!(allowed(&memory, "活动"));
    }

    #[test]
    fn short_text_counts_characters_and_skips_private_structured_selections() {
        let initial = Translator::default();
        let enabled = consent(&initial, Action::Enable);
        for letter in ["字", "a"] {
            assert!(allowed(&enabled, &letter.repeat(80)));
            assert!(!allowed(&enabled, &letter.repeat(81)));
        }
        assert!(allowed(&enabled, "Hello. This is a sentence."));
        for raw in [
            "Hello\n",
            "Hello\rworld",
            "Hello\tworld",
            "a\u{2028}b",
            "a\u{2029}b",
            "123",
            "see https://example.test",
            "www.example.test",
            "example.test",
            "name@host",
            "mailto:private",
            r"C:\Users\name",
            r"\\host\folder",
            "/home/user",
            "notes.txt",
            "token=secret",
            "file:///home/user",
            "{\"key\": 42}",
        ] {
            assert!(for_text(&initial, raw) == Plan::Skip, "{raw}");
            assert!(!allowed(&enabled, raw), "{raw}");
        }
        // 较长的原文仍允许用户主动点击快捷翻译。
        assert!(can_quick_translate(&"字".repeat(81), Language::Smart));
    }

    #[test]
    fn retry_preserves_the_bottom_row_and_rejects_late_errors() {
        let mut panel = Panel::new(&Translator::default());
        panel.replace(Ok(Selection::Text("Activity".into())), Language::Smart);
        panel.begin_translation(TranslationMode::Automatic);
        let height = panel.body_height(5);
        let old = panel.revision;
        panel.finish(old, Err("offline".into()));
        assert!(panel.session.result_view == ResultView::Summary);
        assert_eq!(panel.session.summary_error.as_deref(), Some("offline"));
        assert_eq!(panel.body_height(5), height);
        panel.begin_translation(TranslationMode::Automatic);
        panel.finish(old, Err("late error".into()));
        assert!(panel.session.summary_error.is_none());
        panel.finish(panel.revision, Ok("活动".into()));
        assert_eq!(panel.session.output.as_deref(), Some("活动"));
        assert_eq!(panel.body_height(5), height);
    }
}
