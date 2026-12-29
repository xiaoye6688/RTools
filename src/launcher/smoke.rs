//! Opt-in rendering checks. Capture only this process's Iced surface, never the desktop.
//! Require a separate, empty profile with hotkeys disabled.

use super::library::{Shelf, tool_item};
use super::{Launcher, Msg, Page, SEARCH, Section, after, context_menu};
use iced::keyboard::{Key, key::Named};
use iced::widget::operation;
use iced::{Task, keyboard, window};
use rtools_desktop as desktop;
use rtools_store::{Item, State};
use std::fs;
use std::path::PathBuf;

#[cfg(feature = "legacy-js")]
mod market;
mod pins;
#[cfg(feature = "legacy-js")]
mod utools;

#[derive(Debug, Clone)]
pub enum Step {
    Inspect,
    Focused(bool),
    #[cfg(feature = "legacy-js")]
    WaitInstall,
    #[cfg(feature = "legacy-js")]
    WaitUtools(&'static str, u8),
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
    "tools",
    "tools-dark",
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
    "update-available",
    "update-dark",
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
        if std::env::args().any(|a| a == "--smoke-panel") {
            assert!(
                fs::read_dir(&dir).ok()?.next().is_none(),
                "超级面板自检需要全新的空目录"
            );
            return Some(Self {
                dir,
                pages: vec![
                    "super-text",
                    "super-result",
                    "super-files",
                    "super-settings",
                    "super-models",
                    "super-ai",
                ],
                frame: 0,
                focus: vec![],
            });
        }
        let mut pages = PAGES.to_vec();
        if std::env::args().any(|a| a == "--smoke-ocr") {
            let pos = pages.iter().position(|&x| x == "ocr").unwrap();
            pages.insert(pos + 1, "ocr-result");
        }
        if std::env::var("RTOOLS_SMOKE_QUERY").is_ok_and(|q| !q.trim().is_empty()) {
            let pos = pages.iter().position(|&x| x == "query").unwrap();
            pages.splice(pos..pos, ["app-search", "search-menu"]);
        }
        #[cfg(feature = "legacy-js")]
        if std::env::args().any(|a| matches!(a.as_str(), "--smoke-market" | "--smoke-utools")) {
            // 市场自检会在临时配置中安装随附插件，禁止复用已有目录。
            assert!(
                fs::read_dir(&dir).ok()?.next().is_none(),
                "市场自检需要全新的空目录"
            );
            let pos = pages.iter().position(|&x| x == "workspace-dark").unwrap();
            if std::env::args().any(|a| a == "--smoke-utools") {
                pages.splice(pos..pos, utools::PAGES.iter().copied());
            }
            if std::env::args().any(|a| a == "--smoke-market") {
                pages.splice(pos..pos, market::PAGES.iter().copied());
            }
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
            Step::Inspect if run.pages[0] == "super-text" => self.panel_sample("super-text"),
            Step::Inspect => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Focused(yes)))
            }
            Step::Focused(yes) => {
                run.focus.extend([self.focused, yes]);
                after(60, Msg::Smoke(Step::Capture))
            }
            #[cfg(feature = "legacy-js")]
            Step::WaitInstall => self.wait_for_sample(),
            #[cfg(feature = "legacy-js")]
            Step::WaitUtools(page, remaining) => self.wait_utools(page, remaining),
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
                if run.pages[0] == "super-text" {
                    if let Some(page) = next {
                        return self.panel_sample(page);
                    }
                    fs::write(
                        run.dir.join("smoke.txt"),
                        format!("frames={} panel=selection,translation,files,settings,models,ai (fixtures)\n",run.frame),
                    )
                    .expect("write diagnostics");
                    return iced::exit();
                }
                self.next_frame(next)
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

    fn next_frame(&mut self, next: Option<&'static str>) -> Task<Msg> {
        let action = match next {
            Some(page) if page.ends_with("-menu") => self.show_smoke_menu(page),
            Some("ocr-result") => {
                // 从截图回调开始走真实识别流程，不读取桌面或剪贴板。
                let image = include_bytes!("../../crates/ocr/tests/data/focus-timer.png");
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
            Some("edit-pins") => self.exercise_pin_drag(),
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
            Some("home-short") => self.show_home_with_pins(5),
            Some("home-empty") => self.show_home_with_pins(0),
            Some("tools") => self.navigate(Page::Shelf(Shelf::Tools)),
            Some("tools-dark") => {
                self.state.settings.theme = "dark".into();
                Task::none()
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
            Some("update-available") => self.show_update_sample("light"),
            Some("update-dark") => self.show_update_sample("dark"),
            Some("plugins") => {
                self.updates = Default::default();
                self.state.settings.theme = "light".into();
                assert_eq!(self.section, Section::Settings);
                self.update(Msg::Launch(tool_item("plugins")))
            }
            #[cfg(feature = "legacy-js")]
            Some(page) if market::PAGES.contains(&page) => return self.smoke_market(page),
            #[cfg(feature = "legacy-js")]
            Some(page) if utools::PAGES.contains(&page) => return self.smoke_utools(page),
            Some("workspace-dark") => {
                #[cfg(feature = "legacy-js")]
                let _ = self.update(Msg::Plugins(crate::plugins::Msg::CancelRemove));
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

    fn show_update_sample(&mut self, theme: &str) -> Task<Msg> {
        // 只模拟比当前应用高一个补丁版本的界面，自检不会联网或打开下载链接。
        let mut next = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("应用版本");
        next.patch += 1;
        self.state.settings.theme = theme.into();
        self.updates.available = Some(crate::app_update::Release {
            version: next.to_string(),
            page: String::new(),
            download: Some(String::new()),
            portable: cfg!(windows).then(String::new),
        });
        Task::none()
    }

    fn show_smoke_menu(&mut self, page: &str) -> Task<Msg> {
        match page {
            "home-menu" => {
                self.check_context_menu();
                self.handle(Msg::MenuAt(
                    context_menu::Target::Entry(1),
                    iced::Point::new(152., 119.),
                ))
            }
            "search-menu" if !self.items.is_empty() => {
                let _ = self.handle(Msg::MenuAt(
                    context_menu::Target::Entry(0),
                    iced::Point::new(130., 97.),
                ));
                self.handle(Msg::MenuHover(context_menu::Action::Pin))
            }
            "search-menu" => Task::none(),
            "pinned-menu" => self.handle(Msg::MenuAt(
                context_menu::Target::Entry(8),
                iced::Point::new(705., 147.),
            )),
            "edit-menu" => self.handle(Msg::MenuAt(
                context_menu::Target::Entry(10),
                iced::Point::new(288., 301.),
            )),
            "workspace-menu" => self.handle(Msg::MenuAt(
                context_menu::Target::Workspace("calendar"),
                iced::Point::new(610., 184.),
            )),
            "dark-menu" => {
                let index = self.library.home(&self.state)[1].range.start + 4;
                self.handle(Msg::MenuAt(
                    context_menu::Target::Entry(index),
                    iced::Point::new(400., 235.),
                ))
            }
            _ => unreachable!("unknown smoke menu: {page}"),
        }
    }
}
