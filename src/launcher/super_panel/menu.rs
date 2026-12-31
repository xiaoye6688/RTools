//! 鼠标、键盘共用同一组操作。生成菜单时只使用当前会话，不读取文件和剪贴板。
use super::files::{Action, Page};
use super::{
    COLUMNS, Event, Item, Language, Launcher, MAX_TOOLS, Msg, Named, Panel, Service, Session, Task,
    Translator, dispatch, tool_item, translation,
};
use crate::launcher::{library, views::shorten};
use rtools_i18n::{tr, trf};

pub(super) struct Choice {
    pub label: String,
    pub icon: &'static str,
    pub event: Event,
    pub hint: String,
}

impl Choice {
    pub(super) fn new(label: impl Into<String>, icon: &'static str, event: Event) -> Self {
        Self {
            label: label.into(),
            icon,
            event,
            hint: String::new(),
        }
    }

    pub(super) fn hint(mut self, hint: impl Into<String>) -> Self {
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
        if session.file_page.is_detail() {
            return self.detail_choices();
        }
        if session.files.is_empty() {
            return session.text_choices(config);
        }
        let mut actions = Vec::new();
        let mut archive = None;
        for (id, label) in session.file_tools() {
            if id == "archive" && (session.with_folder || !dispatch::single_zip(&session.files)) {
                archive = Some(Choice::tool(id, label));
            } else {
                actions.push(Choice::tool(id, label));
            }
        }
        actions.push(self.file_choice(tr("加入「本地启动」"), "pin", Action::Add));
        if !session.with_folder {
            actions.push(self.file_choice(tr("文件 Hash"), "hash", Action::Hash));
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
        actions.push(self.file_choice(tr("提取文件名称"), "file", Action::Names));
        actions.extend(archive);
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
        let input = self.input.as_str();
        if input.is_empty() {
            return Vec::new();
        }
        let mut actions = self.translation_choices(config, input);
        let tool = dispatch::suggested(input);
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
        if service == Service::Memory {
            choices.push(Choice::new(tr("Google 网页翻译"), "open", Event::GoogleWeb));
        }
        choices
    }

    fn move_highlight(&mut self, len: usize, key: Named, upwards: bool) {
        use Named::{ArrowLeft, ArrowRight, ArrowUp};
        self.highlighted = match (len, self.highlighted, key) {
            (0, _, _) => None,
            (_, None, ArrowLeft) => Some(len - 1),
            (_, None, ArrowUp) if !upwards => Some(len - 1),
            (_, None, _) => Some(0),
            (_, Some(i), ArrowLeft) => Some((i + len - 1) % len),
            (_, Some(i), ArrowRight) => Some((i + 1) % len),
            (_, Some(i), _) => {
                let direction = if (key == ArrowUp) != upwards { -1 } else { 1 };
                let lengths = (0..len)
                    .step_by(COLUMNS)
                    .map(|i| (len - i).min(COLUMNS))
                    .collect::<Vec<_>>();
                Some(library::step(&lengths, i, direction))
            }
        };
    }
}

impl Launcher {
    pub(super) fn panel_choices(&self) -> Vec<Choice> {
        #[cfg(feature = "legacy-js")]
        let plugins = self.panel_file_plugins();
        #[cfg(not(feature = "legacy-js"))]
        let plugins = Vec::new();
        let config = &self.state.settings.super_panel;
        let mut actions = self.panel.choices(&config.translator, plugins);
        if self.panel.uses_list() {
            if config.ffmpeg && matches!(self.panel.session.file_page, Page::List) {
                self.panel.media_choices(&mut actions);
            }
            return actions;
        }
        if config.yt_dlp && super::online::accepts(self.panel.input().trim()) {
            actions.insert(
                1.min(actions.len()),
                self.panel
                    .file_choice(tr("视频解析"), "video", Action::Inspect),
            );
        }
        // 选区操作优先，常用工具和首页固定项不再重复占格。
        for tool in config
            .tools
            .iter()
            .take(MAX_TOOLS)
            .filter_map(|id| rtools_builtin::get(id))
        {
            if tool.id != "super-panel"
                && !actions
                    .iter()
                    .any(|a| matches!(a.event, Event::Tool(id) if id == tool.id))
            {
                actions.push(Choice::new(
                    tool_item(tool.id).name,
                    "grid",
                    Event::Tool(tool.id),
                ));
            }
        }
        for pin in self.panel_pins() {
            let item = self.library.saved_item(pin);
            actions.push(Choice::new(item.name, "pin", Event::Pin(pin.clone())));
        }
        if self.panel.session.is_empty() {
            actions.push(Choice::new(tr("自定义"), "add", Event::Customize));
        }
        actions
    }

    pub(super) fn panel_menu_key(&mut self, key: Named) -> Task<Msg> {
        if !matches!(
            key,
            Named::ArrowUp | Named::ArrowDown | Named::ArrowLeft | Named::ArrowRight | Named::Enter
        ) {
            return Task::none();
        }
        let actions = self.panel_choices();
        let upwards = self.panel.reverse_rows();
        let session = &mut self.panel.session;
        if key == Named::Enter {
            if let Some(choice) = session.highlighted.and_then(|i| actions.into_iter().nth(i)) {
                return self.panel_action(choice.event);
            }
        } else {
            if self.panel.uses_list() {
                return self.panel.file_list_key(actions.len(), key);
            }
            self.panel
                .session
                .move_highlight(actions.len(), key, upwards);
            return self.panel.scroll_to_action(actions.len());
        }
        Task::none()
    }

    pub(in crate::launcher) fn panel_pins(&self) -> impl Iterator<Item = &Item> {
        let session = &self.panel.session;
        let empty = session.is_empty();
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
        assert!(panel.choices(&config, vec![]).is_empty());
        panel.replace(Ok(Selection::Text(" \n\t".into())), Language::Smart);
        assert!(panel.session.is_empty());
        assert!(panel.choices(&config, vec![]).is_empty());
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
    fn grid_keys_wrap_and_follow_the_visual_rows() {
        let mut s = Session::default();
        for (key, expected) in [
            (Named::ArrowRight, 0),
            (Named::ArrowLeft, 4),
            (Named::ArrowUp, 1),
            (Named::ArrowRight, 2),
            (Named::ArrowDown, 4),
            (Named::ArrowRight, 0),
        ] {
            s.move_highlight(5, key, false);
            assert_eq!(s.highlighted, Some(expected));
        }
        s.move_highlight(9, Named::ArrowUp, true);
        assert_eq!(s.highlighted, Some(3));
        s.move_highlight(0, Named::ArrowDown, false);
        assert!(s.highlighted.is_none());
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
        assert!(!panel.session.is_empty());
        for _ in 0..=index {
            let _ = panel.file_list_key(choices.len(), Named::ArrowDown);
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
        assert_eq!(panel.body_height(12), panel.body_height(choices.len()));
        for index in 0..choices.len() {
            let _ = panel.file_list_key(choices.len(), Named::ArrowDown);
            assert_eq!(panel.session.highlighted, Some(index));
        }
        let _ = panel.file_list_key(choices.len(), Named::ArrowDown);
        assert_eq!(panel.session.highlighted, Some(0));
        for _ in 0..5 {
            let _ = panel.file_list_key(choices.len(), Named::ArrowUp);
        }
        let last = panel.session.highlighted.unwrap();
        assert!(matches!(
            &choices[last].event,
            Event::Plugin(item, _) if item.target == "plugin:image-59"
        ));
    }
}
