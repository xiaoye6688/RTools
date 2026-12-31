//! 搜索专项检查只显示合成的应用，不扫描本机程序，不启动任何目标。
use super::{Launcher, Msg, Page, Run, Shelf, Step, context_menu, tool_item};
use crate::launcher::{Section, library::Entry};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::image::Handle;
use iced::{Point, Task};
use rtools_catalog::App;

pub(super) const PAGES: &[&str] = &[
    "search-grid",
    "search-grid-dark",
    "search-grid-next",
    "search-grid-menu",
    "search-grid-files",
    "search-grid-page",
    "search-recent-menu",
    "search-recent-dark",
];

impl Run {
    pub(super) fn is_search_sample(&self) -> bool {
        self.pages == PAGES
    }
}

impl Launcher {
    pub(super) fn smoke_plugin_center(&mut self) -> Task<Msg> {
        assert!(!self.visible && self.page == Page::Home);
        self.state.recent = ["image", "calculator", "screenshot"].map(tool_item).into();
        self.state.pins.clear();
        let refresh = self.refresh();
        let open = self.update(Msg::Section(Section::Plugins));
        assert_eq!(self.section, Section::Plugins);
        assert_eq!(self.state.recent.len(), 3);
        let _ = self.view(self.window);
        // 从工具入口打开仍需记录最近使用，覆盖原来的 3 → 4 条场景。
        let launch = self.update(Msg::Launch(tool_item("plugins")));
        assert_eq!(self.state.recent.len(), 4);
        // 隐藏窗口也会重绘。新分组与旧列表长度不同时，旧版本在这里越界。
        let _ = self.view(self.window);
        assert_eq!(self.items, self.library.results(&self.state, "", None));
        Task::batch([refresh, open, launch])
    }

    pub(in crate::launcher) fn prepare_search_sample(&mut self) -> bool {
        if !self.smoke.as_ref().is_some_and(Run::is_search_sample) {
            return false;
        }
        let apps = [("QQ", "Chat"), ("QQ影音", "Player")].map(|(name, id)| {
            let target = if cfg!(windows) {
                format!("C:/RTools-Fixtures/{id}.exe")
            } else {
                format!("/RTools-Fixtures/{id}.app")
            };
            self.requested.insert(target.clone());
            self.icons.insert(target.clone(), sample_icon(id == "Chat"));
            App {
                name: name.to_owned(),
                target,
            }
        });
        self.apps_loading = false;
        self.library.apps = Entry::apps(apps.into(), Shelf::Apps);
        self.state.recent.clear();
        // 展示标准配置的文件搜索入口，使用下方合成文件替代真实索引。
        assert!(self.index.is_none());
        self.state.settings.file_search = true;
        self.query = "QQ".to_owned();
        true
    }

    pub(super) fn smoke_search(&mut self, page: &str) -> Task<Msg> {
        let action = match page {
            "search-grid" => {
                let query = self.update(Msg::Query("QQ".to_owned()));
                assert_eq!(self.items[0].name, "QQ");
                assert_eq!(self.items[1].name, "QQ影音");
                assert!(self.items.len() > 2, "还应列出可处理文字的匹配操作");
                query
            }
            "search-grid-dark" => {
                self.state.settings.theme = "dark".into();
                Task::none()
            }
            "search-grid-next" => {
                self.check_grid_navigation();
                self.state.settings.theme = "light".into();
                Task::none()
            }
            "search-grid-menu" => return self.open_search_menu(2),
            "search-recent-menu" => {
                // 复现最近使用第三项右键。保留文件位置、路径和移除操作，验证五项菜单。
                self.state.pins.clear();
                self.state.recent = vec![
                    tool_item("image"),
                    self.library.apps[0].item.clone(),
                    self.library.apps[1].item.clone(),
                ];
                let open = self.navigate(Page::Home);
                let _ = self.handle(Msg::MenuAt(
                    context_menu::Target::Entry(2),
                    Point::new(206., 94.),
                ));
                let menu = self.menu_for(self.window).expect("最近使用右键菜单");
                assert!(menu.actions.contains(&context_menu::Action::Forget));
                assert_eq!(menu.actions.len(), 5);
                open
            }
            "search-recent-dark" => {
                self.state.settings.theme = "dark".into();
                self.handle(Msg::MenuHover(context_menu::Action::Reveal))
            }
            "search-grid-files" => self.check_file_grid(),
            "search-grid-page" => {
                let next = self.update(Msg::Turn(1));
                assert_eq!(self.offset, 24);
                assert_eq!(self.selected, self.offset);
                assert_eq!(self.visible_items().len(), 2);
                next
            }
            _ => unreachable!(),
        };
        Task::batch([action, self.smoke_after(400, Step::Capture)])
    }

    fn open_search_menu(&mut self, retries: u8) -> Task<Msg> {
        let _ = self.handle(Msg::MenuAt(
            context_menu::Target::Entry(1),
            Point::new(156., 125.),
        ));
        assert_eq!(self.items[self.selected].name, "QQ影音");
        assert!(self.menu_for(self.window).is_some());
        let _ = self.handle(Msg::MenuHover(context_menu::Action::Pin));
        self.smoke_after(400, Step::SearchMenu(retries))
    }

    pub(super) fn capture_search_menu(&mut self, retries: u8) -> Task<Msg> {
        // 桌面失焦会关闭菜单。仅在自检中重新模拟右键，不抢回系统焦点。
        if self.menu.is_none() && !self.focused && retries > 0 {
            eprintln!("搜索自检窗口失焦，重新打开右键菜单");
            return self.open_search_menu(retries - 1);
        }
        let menu = self.menu_for(self.window).expect("截图前右键菜单已关闭");
        assert!(menu.actions.contains(&context_menu::Action::Pin));
        iced::window::screenshot(self.window).map(|frame| Msg::Smoke(Step::Frame(frame)))
    }

    fn check_file_grid(&mut self) -> Task<Msg> {
        let _ = self.handle(Msg::CloseMenu);
        let action = self
            .items
            .iter()
            .find(|i| i.target == "match:files")
            .expect("文件搜索操作")
            .clone();
        assert!(self.index.is_none());
        let files: Vec<_> = (1..=26)
            .map(|n| {
                let root = if cfg!(windows) {
                    "C:/RTools-Fixtures"
                } else {
                    "/RTools-Fixtures"
                };
                let path = std::path::Path::new(root).join(format!("QQ 文档 {n:02}.txt"));
                self.requested.insert(path.to_string_lossy().into_owned());
                path
            })
            .collect();
        // 延迟的文件结果不能把当前选择挪到另一项，反向刷新也不能把文件变成网页操作。
        let _ = self.select(self.items.len() - 1);
        let _ = self.update(Msg::Files(self.revision, vec![files[0].clone()]));
        assert_eq!(self.items[self.selected].target, "match:bing");
        let _ = self.select(2);
        assert_eq!(self.items[self.selected].name, "QQ 文档 01.txt");
        let _ = self.refresh();
        assert_eq!(self.selected, 0);
        let search = self.update(Msg::Launch(action));
        assert_eq!(self.query, "file: QQ");
        let loaded = self.update(Msg::Files(self.revision, files));
        assert_eq!(self.visible_items().len(), 24);
        Task::batch([search, loaded])
    }

    fn check_grid_navigation(&mut self) {
        let mut press = |key, index| {
            let _ = self.handle(Msg::Key(Key::Named(key), Modifiers::empty()));
            assert_eq!(self.selected, index);
        };
        press(Named::ArrowRight, 1);
        press(Named::ArrowLeft, 0);
        press(Named::ArrowDown, 2);
        press(Named::ArrowUp, 0);
        let toggle = Msg::Key(Key::Character("p".into()), Modifiers::COMMAND);
        let target = self.items[0].target.clone();
        let _ = self.handle(toggle.clone());
        assert!(self.state.is_pinned(&target));
        let _ = self.handle(toggle);
        assert!(!self.state.is_pinned(&target));
        let _ = self.handle(Msg::Key(Key::Named(Named::ArrowDown), Modifiers::empty()));
        assert_eq!(self.selected, 2);
    }
}

// 双色聊天气泡和播放键，用来检查网格中的透明边缘和缩放。
fn sample_icon(chat: bool) -> Handle {
    let mut pixels = Vec::with_capacity(96 * 96 * 4);
    for y in -48_i32..48 {
        for x in -48_i32..48 {
            let dx = (x.abs() - 24).max(0);
            let dy = (y.abs() - 24).max(0);
            let symbol = if chat {
                let bubble = x * x * 3 + (y + 3).pow(2) * 5 < 2550;
                let tail = (11..=23).contains(&y) && (-19..=12 - y).contains(&x);
                let dot = [-13, 0, 13]
                    .iter()
                    .any(|cx| (x - cx).pow(2) + (y + 3).pow(2) < 16);
                (bubble || tail) && !dot
            } else {
                x >= -15 && 3 * y.abs() < (25 - x) * 2
            };
            let ramp = (y + 48) as u8;
            let rgba = if dx * dx + dy * dy >= 22 * 22 {
                [0; 4]
            } else if symbol {
                [255; 4]
            } else if chat {
                [20, 190 - ramp, 255, 255]
            } else {
                [156 - ramp, 110 - ramp / 2, 245, 255]
            };
            pixels.extend_from_slice(&rgba);
        }
    }
    Handle::from_rgba(96, 96, pixels)
}
