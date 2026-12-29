//! 鼠标、键盘共用同一组操作。生成菜单时只使用当前会话，不读取文件和剪贴板。
use super::{
    Event, Item, Language, Launcher, MAX_TOOLS, Msg, Named, Panel, Service, Session, Task,
    Translator, dispatch, translation,
};
use crate::launcher::views::shorten;
use rtools_i18n::{tr, trf};

pub(super) struct Choice {
    pub label: String,
    pub icon: &'static str,
    pub event: Event,
    pub hint: String,
}

impl Choice {
    fn new(label: impl Into<String>, icon: &'static str, event: Event) -> Self {
        Self {
            label: label.into(),
            icon,
            event,
            hint: String::new(),
        }
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    fn tool(id: &'static str, label: &'static str) -> Self {
        Self::new(label, "grid", Event::Tool(id))
    }
}

impl Panel {
    pub(super) fn choices(&self, config: &Translator, plugins: Vec<Item>) -> Vec<Choice> {
        let session = &self.session;
        if session.files.is_empty() {
            return session.text_choices(config);
        }
        let mut actions: Vec<_> = session
            .file_tools()
            .into_iter()
            .map(|(id, label)| Choice::tool(id, label))
            .collect();
        if !session.with_folder {
            actions.extend(plugins.into_iter().map(|item| {
                let label = shorten(&item.name, 32);
                Choice::new(label, "grid", Event::Plugin(item, self.revision)).hint(tr("插件"))
            }));
        }
        actions.push(Choice::new(
            session.copy_label(false),
            "copy",
            Event::Copy(false),
        ));
        let reveal = if session.files.len() == 1 {
            tr("打开所在文件夹")
        } else {
            tr("定位第一个文件")
        };
        actions.push(Choice::new(reveal, "folder", Event::Reveal));
        actions
    }
}

impl Session {
    fn text_choices(&self, config: &Translator) -> Vec<Choice> {
        let input = self.input.text();
        if input.trim().is_empty() {
            return vec![Choice::new(tr("粘贴文字"), "copy", Event::Paste).hint(
                if cfg!(target_os = "macos") {
                    "⌘ V"
                } else {
                    "Ctrl V"
                },
            )];
        }
        let mut actions = self.translation_choices(config, &input);
        let tool = dispatch::suggested(&input);
        let link = dispatch::web_action(input.trim());
        let is_url = link.as_ref().is_some_and(|i| i.name.starts_with("http"));
        let local = match tool {
            "calculator" => Choice::tool(tool, tr("计算表达式")),
            "json-format" => Choice::tool(tool, tr("格式化 JSON")),
            _ => Choice::tool(tool, tr("生成二维码")),
        };
        // 计算式、JSON 和链接的专用操作紧靠选区；不自动执行外部操作。
        if is_url {
            actions.insert(0, Choice::new(tr("打开网址"), "open", Event::Web));
        }
        if tool == "qr-code" {
            actions.push(local);
        } else {
            actions.insert(0, local);
        }
        if !is_url && link.is_some() {
            actions.push(Choice::new(tr("Google 搜索"), "search", Event::Web));
        }
        actions.push(Choice::new(
            self.copy_label(false),
            "copy",
            Event::Copy(false),
        ));
        actions
    }

    fn translation_choices(&self, config: &Translator, input: &str) -> Vec<Choice> {
        let service = Service::from(config);
        let web = service.web(config);
        let language = Language::from_code(self.language.target(input));
        let mut choices = Vec::new();
        if web && translation::can_quick_translate(input, self.language) {
            choices.push(
                Choice::new(
                    trf!("翻译为{}", language),
                    "translate",
                    Event::QuickTranslate,
                )
                .hint("MyMemory"),
            );
        }
        let action = if web {
            Choice::new(tr("Google 网页翻译"), "open", Event::Translate)
        } else {
            Choice::new(trf!("翻译为{}", language), "translate", Event::Translate)
                .hint(service.to_string())
        };
        choices.push(action);
        choices
    }

    pub(super) fn can_navigate(&self) -> bool {
        self.preview || !self.files.is_empty()
    }

    fn move_highlight(&mut self, len: usize, down: bool) {
        self.highlighted = match (len, self.highlighted, down) {
            (0, _, _) => None,
            (_, None, true) => Some(0),
            (_, None, false) => Some(len - 1),
            (_, Some(i), true) => Some((i + 1) % len),
            (_, Some(i), false) => Some((i + len - 1) % len),
        };
    }
}

impl Launcher {
    pub(super) fn panel_choices(&self) -> Vec<Choice> {
        #[cfg(feature = "legacy-js")]
        let plugins = self.panel_file_plugins();
        #[cfg(not(feature = "legacy-js"))]
        let plugins = Vec::new();
        self.panel
            .choices(&self.state.settings.super_panel.translator, plugins)
    }

    pub(super) fn panel_menu_key(&mut self, key: Named) -> Task<Msg> {
        if !self.panel.session.can_navigate()
            || !matches!(key, Named::ArrowUp | Named::ArrowDown | Named::Enter)
        {
            return Task::none();
        }
        let actions = self.panel_choices();
        let session = &mut self.panel.session;
        if key == Named::Enter {
            if let Some(choice) = session.highlighted.and_then(|i| actions.into_iter().nth(i)) {
                return self.panel_action(choice.event);
            }
        } else {
            session.move_highlight(actions.len(), key == Named::ArrowDown);
            return self.panel.scroll_to_action(actions.len());
        }
        Task::none()
    }

    pub(in crate::launcher) fn panel_pins(&self) -> impl Iterator<Item = &Item> {
        let session = &self.panel.session;
        let empty = session.files.is_empty() && session.input.is_empty();
        let tools = &self.state.settings.super_panel.tools;
        let pins = if empty {
            self.state.pins.as_slice()
        } else {
            &[]
        };
        pins.iter()
            .filter(|pin| {
                pin.target
                    .strip_prefix("tool:")
                    .is_none_or(|id| id != "super-panel" && !tools.iter().any(|tool| tool == id))
            })
            .take(MAX_TOOLS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::super_panel::Selection;

    #[test]
    fn recommendations_follow_the_current_selection() {
        let config = Translator::default();
        let mut panel = Panel::new(&config);
        for (input, id) in [("3 * 9", "calculator"), ("{\"ok\":true}", "json-format")] {
            panel.replace(Ok(Selection::Text(input.into())), Language::Smart);
            let choices = panel.choices(&config, vec![]);
            assert!(matches!(choices[0].event, Event::Tool(tool) if tool == id));
        }
        panel.replace(
            Ok(Selection::Text("https://example.com".into())),
            Language::Smart,
        );
        assert!(matches!(
            panel.choices(&config, vec![])[0].event,
            Event::Web
        ));
        panel.replace(
            Ok(Selection::Files(vec!["image.PNG".into()])),
            Language::Smart,
        );
        let choices = panel.choices(&config, vec![]);
        assert!(matches!(choices[0].event, Event::Tool("image")));
        assert!(
            !choices
                .iter()
                .any(|a| matches!(a.event, Event::Translate | Event::QuickTranslate))
        );
        panel.clear();
        assert!(matches!(
            panel.choices(&config, vec![])[0].event,
            Event::Paste
        ));
    }

    #[test]
    fn quick_translation_is_an_explicit_choice_for_short_text_only() {
        let mut config = Translator::default();
        let mut panel = Panel::new(&config);
        let has_quick = |panel: &Panel, config: &Translator| {
            panel
                .choices(config, vec![])
                .iter()
                .any(|a| matches!(a.event, Event::QuickTranslate))
        };
        panel.replace(Ok(Selection::Text("Hello".into())), Language::Smart);
        assert!(has_quick(&panel, &config));
        assert!(!config.automatic && panel.session.output.is_none());
        panel.change_language(Language::from_code("en"));
        assert!(!has_quick(&panel, &config));
        panel.replace(Ok(Selection::Text("a".repeat(501))), Language::Smart);
        assert!(!has_quick(&panel, &config));
        config.service = "custom".into();
        panel.replace(Ok(Selection::Text("Hello".into())), Language::Smart);
        assert!(!has_quick(&panel, &config));
    }

    #[test]
    fn navigation_wraps_and_never_activates_an_editor_selection() {
        let mut session = Session::default();
        assert!(!session.can_navigate());
        session.move_highlight(3, false);
        assert_eq!(session.highlighted, Some(2));
        session.move_highlight(3, true);
        assert_eq!(session.highlighted, Some(0));
        session.move_highlight(0, true);
        assert!(session.highlighted.is_none());
    }

    #[test]
    fn file_plugins_are_direct_menu_rows_bound_to_the_current_selection() {
        let config = Translator::default();
        let mut panel = Panel::new(&config);
        let plugin = Item {
            name: "查看图像尺寸".into(),
            target: "plugin:dimensions".into(),
        };
        panel.replace(
            Ok(Selection::Files(vec!["a.PNG".into(), "b.jpg".into()])),
            Language::Smart,
        );
        let choices = panel.choices(&config, vec![plugin.clone()]);
        let index = choices.iter().position(|a| a.hint == "插件").unwrap();
        assert_eq!(choices[index].label, plugin.name);
        assert!(matches!(choices[index + 1].event, Event::Copy(false)));
        let Event::Plugin(item, revision) = &choices[index].event else {
            panic!("插件必须能够直接启动");
        };
        assert_eq!(item, &plugin);
        assert_eq!(*revision, panel.revision);
        assert!(panel.session.can_navigate());
        for _ in 0..=index {
            panel.session.move_highlight(choices.len(), true);
        }
        assert_eq!(panel.session.highlighted, Some(index));
        for selected in [
            Selection::WithFolder(vec!["folder.png".into()]),
            Selection::Text("a.PNG".into()),
            Selection::Empty,
        ] {
            panel.replace(Ok(selected), Language::Smart);
            assert_ne!(*revision, panel.revision);
            assert!(panel.session.highlighted.is_none());
            assert!(
                !panel
                    .choices(&config, vec![plugin.clone()])
                    .iter()
                    .any(|c| matches!(c.event, Event::Plugin(..)))
            );
        }
    }

    #[test]
    fn long_file_menus_keep_all_plugins_with_a_bounded_window_height() {
        let config = Translator::default();
        let mut panel = Panel::new(&config);
        panel.replace(Ok(Selection::Files(vec!["a.png".into()])), Language::Smart);
        let plugins = (0..60)
            .map(|i| Item {
                name: format!("图片插件 {i}"),
                target: format!("plugin:image-{i}"),
            })
            .collect();
        let choices = panel.choices(&config, plugins);
        assert_eq!(
            choices
                .iter()
                .filter(|c| matches!(c.event, Event::Plugin(..)))
                .count(),
            60
        );
        assert_eq!(panel.body_height(8), panel.body_height(choices.len()));
        for index in 0..choices.len() {
            panel.session.move_highlight(choices.len(), true);
            assert_eq!(panel.session.highlighted, Some(index));
        }
        panel.session.move_highlight(choices.len(), true);
        assert_eq!(panel.session.highlighted, Some(0));
        for _ in 0..3 {
            panel.session.move_highlight(choices.len(), false);
        }
        let last = panel.session.highlighted.unwrap();
        assert!(
            matches!(&choices[last].event, Event::Plugin(item, _) if item.target == "plugin:image-59")
        );
        let _ = panel.scroll_to_action(choices.len());
    }
}
