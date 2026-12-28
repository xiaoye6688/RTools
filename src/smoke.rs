//! Opt-in rendering checks. Capture only this process's Iced surface, never the desktop.
//! Require a separate, empty profile with hotkeys disabled.
use super::*;
use std::fs;

#[derive(Debug, Clone)]
pub enum Step {
    Inspect,
    Focused(bool),
    #[cfg(feature = "legacy-js")]
    WaitMarket,
    WaitOcr,
    Capture,
    Frame(window::Screenshot),
    Reopen,
    InspectReopened,
    Finish(bool),
}
pub struct Run {
    pub dir: PathBuf,
    pages: Vec<&'static str>,
    frame: usize,
    focus: Vec<bool>,
}
const PAGES: &[&str] = &[
    "home",
    "home-menu",
    "query",
    "pinned",
    "pinned-menu",
    "edit-pins",
    "edit-pins-dark",
    "home-ten",
    "home-full",
    "edit-pins-full",
    "edit-menu",
    "home-short",
    "home-empty",
    "calculator",
    "memo",
    "todo",
    "json-format",
    "clipboard",
    "qr-code",
    "snippets",
    "emoji",
    "archive",
    "calendar",
    "focus",
    "ocr",
    "image",
    "workspace",
    "workspace-menu",
    "settings",
    "plugins",
    "workspace-dark",
    "dark",
    "dark-menu",
];
impl Run {
    pub fn from_env() -> Option<Self> {
        if !std::env::args().any(|a| a == "--smoke-test")
            || std::env::var("RTOOLS_NO_HOTKEYS").as_deref() != Ok("1")
        {
            return None;
        }
        let dir = PathBuf::from(std::env::var_os("RTOOLS_DATA_DIR")?);
        if !dir.is_absolute() || dir.join("state.json").exists() {
            return None;
        }
        fs::create_dir_all(&dir).ok()?;
        let mut pages = PAGES.to_vec();
        if std::env::args().any(|a| a == "--smoke-ocr") {
            let pos = pages.iter().position(|&x| x == "ocr").unwrap();
            pages.insert(pos + 1, "ocr-result");
        }
        if std::env::var("RTOOLS_SMOKE_QUERY").is_ok_and(|q| !q.trim().is_empty()) {
            let pos = pages.iter().position(|&x| x == "query").unwrap();
            pages.splice(pos..pos, ["app-search", "search-menu"]);
        }
        if cfg!(feature = "legacy-js") && std::env::args().any(|a| a == "--smoke-market") {
            let pos = pages.iter().position(|&x| x == "workspace-dark").unwrap();
            pages.insert(pos, "market");
        }
        Some(Self {
            dir,
            pages,
            frame: 0,
            focus: vec![],
        })
    }
}
pub fn prepare(state: &mut State) {
    *state = State::default();
    state.settings.file_search = false;
    state.settings.theme = "light".into();
    state.pins = [
        "calculator",
        "memo",
        "todo",
        "screenshot",
        "qr-code",
        "timestamp",
        "json-format",
        "file-compare",
        "color-picker",
    ]
    .map(tool_item)
    .into();
    state.recent = rtools_catalog::system_apps()
        .into_iter()
        .take(9)
        .map(|app| Item {
            name: app.name,
            target: app.target,
        })
        .collect();
}
impl Launcher {
    // 使用测试配置验证右键只选中，只有确认菜单命令后才能改动固定项。
    fn check_context_menu(&mut self) {
        use context_menu::{Action::*, Target::Entry};
        let old = self.state.pins.clone();
        let index = self.library.home(&self.state)[2].range.end - 1;
        let open = Msg::MenuAt(Entry(index), iced::Point::new(705., 329.));
        let _ = self.handle(open.clone());
        assert_eq!(self.state.pins, old);
        let _ = self.menu_key(&Key::Named(Named::Escape), keyboard::Modifiers::empty());
        assert!(self.visible && self.menu.is_none());
        let _ = self.handle(open);
        for key in [Named::ArrowDown, Named::ArrowDown, Named::Enter] {
            let _ = self.menu_key(&Key::Named(key), keyboard::Modifiers::empty());
        }
        assert_eq!(self.state.pins.len(), old.len() + 1);
        assert_eq!(self.items[self.selected], *self.state.pins.last().unwrap());
        let _ = self.handle(Msg::MenuAt(Entry(self.selected), iced::Point::ORIGIN));
        let _ = self.handle(Msg::MenuPick(Unpin));
        assert_eq!(rtools_store::load().pins, old);
    }

    fn check_home_pins(&mut self) {
        let original = self.state.pins.clone();
        let first = self.library.home(&self.state)[1].range.start;
        let _ = self.select(first + 8);
        let _ = self.handle(Msg::Key(
            Key::Named(Named::ArrowDown),
            keyboard::Modifiers::empty(),
        ));
        assert_eq!(self.items[self.selected], original[9]);
        for (from, to) in [(9, 0), (0, 9)] {
            let _ = self.handle(Msg::GrabPin(from));
            let _ = self.handle(Msg::HoverPin(to, true));
            let _ = self.handle(Msg::DropPin(Some(to)));
            assert_eq!(self.selected, first + to);
            assert_eq!(self.items[self.selected], original[9]);
        }
        let _ = self.handle(Msg::Pin(original[9].clone()));
        assert_eq!(self.window_size(), (WIDTH, home_height(9)));
        let _ = self.handle(Msg::Pin(original[9].clone()));
        assert_eq!(self.state.pins, original);
        for id in [
            "focus",
            "ocr",
            "image",
            "clipboard",
            "archive",
            "snippets",
            "emoji",
            "monitor",
        ] {
            let _ = self.handle(Msg::Pin(tool_item(id)));
        }
        let _ = self.handle(Msg::Pin(tool_item("system-info")));
        assert_eq!(self.state.pins.len(), 18);
        assert_eq!(rtools_store::load().pins, self.state.pins);
        assert!(self.notice.is_some());
        let _ = self.handle(Msg::Dismiss);
        let _ = self.select(self.items.len() - 1);
        assert_eq!(self.offset, 0);
        assert_eq!(self.visible_items(), self.items);
    }

    fn check_pin_editor(&mut self) {
        use keyboard::Modifiers;
        let original = self.state.pins.clone();
        let send = |app: &mut Self, msg| {
            let _ = app.update(msg);
        };
        // 单击选择不会启动工具。调整顺序、取消固定都要等到完成后才写盘。
        send(self, Msg::GrabPin(2));
        send(self, Msg::DropPin(Some(2)));
        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
        assert_eq!(self.selected, 2);
        send(self, Msg::GrabPin(2));
        send(self, Msg::HoverPin(4, true));
        send(self, Msg::DropPin(Some(4)));
        assert_eq!(self.items[4], original[2]);
        send(
            self,
            Msg::Key(Key::Named(Named::Delete), Modifiers::empty()),
        );
        assert!(!self.items.contains(&original[2]));
        assert_eq!(rtools_store::load().pins, original);
        send(
            self,
            Msg::Key(Key::Named(Named::Escape), Modifiers::empty()),
        );
        assert_eq!(self.items, original);

        send(self, Msg::EditPins);
        send(self, Msg::Pin(tool_item("calendar")));
        send(self, Msg::GrabPin(8));
        send(self, Msg::DropPin(Some(8)));
        send(
            self,
            Msg::Key(Key::Named(Named::ArrowRight), Modifiers::SHIFT),
        );
        assert_eq!(self.offset, 0);
        assert_eq!(self.selected, 9);
        assert_eq!(self.visible_items()[9], original[8]);
        send(self, Msg::Key(Key::Named(Named::Enter), Modifiers::empty()));
        assert!(self.pin_editor.is_none());
        assert_eq!(rtools_store::load().pins[9], original[8]);
        send(self, Msg::Pin(tool_item("calendar")));
        assert_eq!(rtools_store::load().pins, original);
    }

    pub fn test_step(&mut self, step: Step) -> Task<Msg> {
        let Some(run) = &mut self.smoke else {
            return Task::none();
        };
        let id = self.main_window.unwrap_or(self.window);
        match step {
            Step::Inspect => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Focused(yes)))
            }
            Step::Focused(yes) => {
                run.focus.extend([self.focused, yes]);
                after(60, Msg::Smoke(Step::Capture))
            }
            #[cfg(feature = "legacy-js")]
            Step::WaitMarket => {
                if self.plugin.loading_market() {
                    return after(150, Msg::Smoke(Step::WaitMarket));
                }
                let (total, available) = self.plugin.market_counts().expect("未获取到在线目录");
                assert!(available > 0, "插件市场未返回通过预检的条目");
                println!("market={total} compatible={available}");
                // 请求完成和 Iced 提交列表画面是两个事件，避免截到加载占位。
                after(360, Msg::Smoke(Step::Capture))
            }
            Step::WaitOcr => {
                let Some(text) = self.pictures.recognition_result() else {
                    return after(100, Msg::Smoke(Step::WaitOcr));
                };
                assert_eq!(text, "专注计时", "小尺寸中文截图识别结果不符");
                after(300, Msg::Smoke(Step::Capture))
            }
            Step::Capture => window::screenshot(id).map(|frame| Msg::Smoke(Step::Frame(frame))),
            Step::Frame(frame) => {
                let filename = run.dir.join(format!("{}.png", run.pages[run.frame]));
                image::save_buffer(
                    filename,
                    &frame.rgba,
                    frame.size.width,
                    frame.size.height,
                    image::ColorType::Rgba8,
                )
                .expect("write Iced frame");
                run.frame += 1;
                let next = run.pages.get(run.frame).copied();
                let action = match next {
                    Some("home-menu") => {
                        self.check_context_menu();
                        self.handle(Msg::MenuAt(
                            context_menu::Target::Entry(1),
                            iced::Point::new(152., 119.),
                        ))
                    }
                    Some("search-menu") if !self.items.is_empty() => {
                        let _ = self.handle(Msg::MenuAt(
                            context_menu::Target::Entry(0),
                            iced::Point::new(130., 97.),
                        ));
                        self.handle(Msg::MenuHover(context_menu::Action::Pin))
                    }
                    Some("search-menu") => Task::none(),
                    Some("pinned-menu") => self.handle(Msg::MenuAt(
                        context_menu::Target::Entry(8),
                        iced::Point::new(705., 147.),
                    )),
                    Some("edit-menu") => self.handle(Msg::MenuAt(
                        context_menu::Target::Entry(10),
                        iced::Point::new(288., 301.),
                    )),
                    Some("workspace-menu") => self.handle(Msg::MenuAt(
                        context_menu::Target::Workspace("calendar"),
                        iced::Point::new(610., 184.),
                    )),
                    Some("dark-menu") => {
                        let index = self.library.home(&self.state)[1].range.start + 4;
                        self.handle(Msg::MenuAt(
                            context_menu::Target::Entry(index),
                            iced::Point::new(400., 235.),
                        ))
                    }
                    Some("ocr-result") => {
                        // 从截图回调开始走真实识别流程，不读取桌面或剪贴板。
                        let image = include_bytes!("../crates/ocr/tests/data/focus-timer.png");
                        return Task::batch([
                            self.update(Msg::Captured(Ok(image.to_vec()))),
                            after(100, Msg::Smoke(Step::WaitOcr)),
                        ]);
                    }
                    // 只检查搜索结果，不启动查到的本地程序。
                    Some("app-search") => {
                        let query = std::env::var("RTOOLS_SMOKE_QUERY").unwrap_or_default();
                        self.update(Msg::Query(query))
                    }
                    Some("query") => self.update(Msg::Query("jsq".into())),
                    Some("pinned") => {
                        assert!(
                            self.items
                                .iter()
                                .any(|item| item.target == "tool:calculator")
                        );
                        self.navigate(Page::Shelf(Shelf::Pinned))
                    }
                    Some("edit-pins") => {
                        let _ = self.handle(Msg::CloseMenu);
                        let original = self.state.pins.clone();
                        let _ = self.update(Msg::GrabPin(0));
                        let _ = self.update(Msg::HoverPin(1, true));
                        let _ = self.update(Msg::DropPin(Some(1)));
                        assert_eq!(self.state.pins[1], original[0]);
                        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
                        let _ = self.update(Msg::Shift(1, -1));
                        assert_eq!(self.state.pins, original);
                        assert_eq!(rtools_store::load().pins, original);
                        let _ = self.update(Msg::GrabPin(0));
                        let _ = self.update(Msg::HoverPin(0, false));
                        let _ = self.update(Msg::DropPin(Some(0)));
                        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
                        self.update(Msg::EditPins)
                    }
                    Some("edit-pins-dark") => {
                        self.check_pin_editor();
                        self.state.settings.theme = "dark".into();
                        let _ = self.update(Msg::EditPins);
                        self.select(4)
                    }
                    Some("home-ten") => {
                        let _ = self.finish_pins(false);
                        self.state.settings.theme = "light".into();
                        let _ = self.navigate(Page::Home);
                        self.handle(Msg::Pin(tool_item("calendar")))
                    }
                    Some("home-full") => {
                        self.check_home_pins();
                        Task::none()
                    }
                    Some("edit-pins-full") => {
                        let _ = self.start_pins();
                        assert_eq!(self.visible_items().len(), 18);
                        let _ = self.handle(Msg::Drop(std::env::temp_dir().join("extra-pin")));
                        assert_eq!(self.items.len(), 18);
                        assert!(self.notice.is_some());
                        let _ = self.handle(Msg::Dismiss);
                        self.select(10)
                    }
                    Some("home-short" | "home-empty") => {
                        let keep = if next == Some("home-short") { 5 } else { 0 };
                        if self.menu.is_some() {
                            let original = self.state.pins.clone();
                            let _ = self.handle(Msg::MenuPick(context_menu::Action::Unpin));
                            assert_eq!(self.items.len(), original.len() - 1);
                            assert_eq!(rtools_store::load().pins, original);
                        }
                        if self.pin_editor.is_none() {
                            let _ = self.start_pins();
                        }
                        for index in (keep..self.items.len()).rev() {
                            let _ = self.handle(Msg::Pin(self.items[index].clone()));
                        }
                        let action = self.finish_pins(true);
                        assert_eq!(self.page, Page::Home);
                        assert_eq!(self.state.pins.len(), keep);
                        assert_eq!(self.window_size(), (WIDTH, home_height(keep)));
                        action
                    }
                    Some("calculator") => {
                        prepare(&mut self.state);
                        self.persist();
                        self.open_tool("calculator", None)
                    }
                    Some("workspace") => self.update(Msg::Native(desktop::Event::Main)),
                    Some("settings") => {
                        let main = self.main_window.expect("主窗口已打开");
                        assert!(!self.visible && main != self.window);
                        let _ = self.update(Msg::Window(
                            main,
                            iced::Event::Window(window::Event::Unfocused),
                        ));
                        assert!(self.menu.is_none());
                        assert_eq!(self.main_window, Some(main));
                        self.update(Msg::Native(desktop::Event::Settings))
                    }
                    Some("plugins") => {
                        assert_eq!(self.section, Section::Settings);
                        self.update(Msg::Launch(tool_item("plugins")))
                    }
                    #[cfg(feature = "legacy-js")]
                    Some("market") => {
                        assert_eq!(self.section, Section::Plugins);
                        return Task::batch([
                            self.update(Msg::Section(Section::Market)),
                            after(150, Msg::Smoke(Step::WaitMarket)),
                        ]);
                    }
                    Some("workspace-dark") => {
                        #[cfg(feature = "legacy-js")]
                        if self.section == Section::Market {
                            assert!(self.plugin.market_open());
                        }
                        self.state.settings.theme = "dark".into();
                        self.update(Msg::Section(Section::Home))
                    }
                    Some("dark") => {
                        let main = self.main_window.expect("主窗口已打开");
                        let search = self.update(Msg::QuickSearch);
                        assert_eq!(self.main_window, Some(main));
                        assert!(self.visible);
                        let close = self.update(Msg::Window(
                            main,
                            iced::Event::Window(window::Event::CloseRequested),
                        ));
                        assert!(self.visible && self.main_window.is_none());
                        Task::batch([search, close])
                    }
                    Some(tool) => self.open_tool(tool, None),
                    None => {
                        // Exercise the same message handlers as the OS events,
                        // without generating global keystrokes or focus theft.
                        let _ = self.update(Msg::Query("jsq".into()));
                        let _ = self.update(Msg::Key(
                            Key::Named(Named::Escape),
                            keyboard::Modifiers::default(),
                        ));
                        assert!(!self.visible && self.query.is_empty());
                        return after(180, Msg::Smoke(Step::Reopen));
                    }
                };
                Task::batch([action, after(360, Msg::Smoke(Step::Capture))])
            }
            Step::Reopen => {
                Task::batch([self.show(), after(420, Msg::Smoke(Step::InspectReopened))])
            }
            Step::InspectReopened => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Finish(yes)))
            }
            Step::Finish(yes) => {
                run.focus.extend([self.focused, yes]);
                let report = format!(
                    "frames={} window_input_focus={:?} icons={}",
                    run.frame,
                    run.focus,
                    self.icons.len()
                );
                let dir = run.dir.clone();
                self.smoke = None;
                // 窗口实际焦点已经记录。独立模拟一次完整的获得和失去焦点事件。
                let _ = self.update(Msg::Focus(true));
                let _ = self.update(Msg::Focus(false));
                assert!(!self.visible);
                fs::write(
                    dir.join("smoke.txt"),
                    format!("{report} handler_checks=context-menu,pin-rows,pin-limit,pin-reorder,pin-edit,cancel,save,reload,escape,blur,main,settings,plugins,close-main"),
                )
                .expect("write diagnostics");
                iced::exit()
            }
        }
    }
}
