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
    "query",
    "pinned",
    "edit-pins",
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
    "settings",
    "plugins",
    "workspace-dark",
    "dark",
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
            pages.insert(1, "app-search");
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
                    Some("workspace") => self.update(Msg::Native(desktop::Event::Main)),
                    Some("settings") => {
                        let main = self.main_window.expect("主窗口已打开");
                        assert!(!self.visible && main != self.window);
                        let _ = self.update(Msg::Window(
                            main,
                            iced::Event::Window(window::Event::Unfocused),
                        ));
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
                    format!("{report} handler_checks=pin-reorder,reload,escape,blur,main,settings,plugins,close-main"),
                )
                .expect("write diagnostics");
                iced::exit()
            }
        }
    }
}
