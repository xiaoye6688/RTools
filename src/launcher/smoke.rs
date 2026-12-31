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

mod auto_start;
mod capture;
mod gallery;
mod hotkeys;
mod offscreen;
pub(super) use offscreen::{load_icon, render};
mod language;
#[cfg(feature = "legacy-js")]
mod market;
mod monitor;
mod pins;
mod run;
mod search;
mod themes;
mod tools;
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
    WaitQr(u8),
    SelectArea(iced::Size),
    WaitMonitor(u8),
    SearchMenu(u8),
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

mod pages;

impl Run {
    pub(super) fn offscreen(&self) -> bool {
        !std::env::args_os().any(|a| a == "--smoke-visible")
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
    // 真实窗口需等系统合成绘制。后台的 drive 会在本页任务全部完成后推进。
    pub(super) fn smoke_after(&self, ms: u64, step: Step) -> Task<Msg> {
        if self.offscreen {
            Task::done(Msg::Smoke(step))
        } else {
            after(ms, Msg::Smoke(step))
        }
    }

    pub fn test_step(&mut self, step: Step) -> Task<Msg> {
        let Some(run) = &mut self.smoke else {
            return Task::none();
        };
        let id = self
            .shot
            .editor
            .as_ref()
            .map_or_else(|| self.main_window.unwrap_or(self.window), |e| e.id);
        match step {
            Step::Inspect if run.pages[0] == "capture-select" => {
                self.smoke_capture(Some("capture-select"))
            }
            Step::SelectArea(size) => self.smoke_select_area(size),
            Step::Inspect if run.is_theme_sample() => self.smoke_theme(0),
            Step::Inspect if run.is_search_sample() => self.smoke_search(search::PAGES[0]),
            Step::Inspect if run.pages[0] == "super-text" => self.panel_sample("super-text"),
            Step::Inspect => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Focused(yes)))
            }
            Step::Focused(yes) => {
                run.focus.extend([self.focused, yes]);
                self.smoke_after(60, Step::Capture)
            }
            #[cfg(feature = "legacy-js")]
            Step::WaitInstall => self.wait_for_sample(),
            #[cfg(feature = "legacy-js")]
            Step::WaitUtools(page, remaining) => self.wait_utools(page, remaining),
            Step::WaitQr(remaining) => self.wait_qr(remaining),
            Step::WaitOcr => {
                let Some(text) = self.pictures.recognition_result() else {
                    return after(100, Msg::Smoke(Step::WaitOcr));
                };
                assert_eq!(text, "专注计时", "小尺寸中文截图识别结果不符");
                self.smoke_after(300, Step::Capture)
            }
            Step::WaitMonitor(remaining) => self.wait_monitor(remaining),
            Step::SearchMenu(remaining) => self.capture_search_menu(remaining),
            Step::Capture => window::screenshot(id).map(|frame| Msg::Smoke(Step::Frame(frame))),
            Step::Frame(frame) => {
                run.save_frame(&frame).expect("保存自检截图");
                if run.pages[run.frame] == "clipboard-image" {
                    if self.offscreen {
                        assert!(self.clips.image_preview_ready(), "剪贴板样本图片应已加载");
                    }
                    self.history = None;
                    self.clips = Default::default();
                    rtools_i18n::select(&self.state.settings.language);
                }
                if run.pages[run.frame] == "monitor-filtered" {
                    self.monitor = Default::default();
                    self.state.settings.theme = "light".into();
                }
                run.frame += 1;
                run.write_gallery().expect("写入自检截图索引");
                let next = run.pages.get(run.frame).copied();
                if run.is_theme_sample() {
                    let frame = run.frame;
                    return self.smoke_theme(frame);
                }
                if run.pages[0] == "capture-select" {
                    return self.smoke_capture(next);
                }
                if run.pages[0] == "language-home" {
                    return self.smoke_language(next);
                }
                if run.pages[0] == "super-text" || run.is_search_sample() {
                    let search = run.is_search_sample();
                    if let Some(page) = next {
                        return if search {
                            self.smoke_search(page)
                        } else {
                            self.panel_sample(page)
                        };
                    }
                    let suite = if search { "search" } else { "panel" };
                    fs::write(
                        run.dir.join("smoke.txt"),
                        format!(
                            "frames={} {suite}={} (fixtures)\n",
                            run.frame,
                            run.pages.join(",")
                        ),
                    )
                    .expect("write diagnostics");
                    return iced::exit();
                }
                self.next_frame(next)
            }
            Step::Reopen => {
                let show = self.update(Msg::Native(rtools_desktop::Event::Toggle));
                assert!(self.visible && self.is_launcher());
                Task::batch([show, self.smoke_after(420, Step::InspectReopened)])
            }
            Step::InspectReopened => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Finish(yes)))
            }
            Step::Finish(yes) => self.finish_smoke(yes),
        }
    }

    fn finish_smoke(&mut self, yes: bool) -> Task<Msg> {
        let mut run = self.smoke.take().expect("正在运行的自检");
        run.focus.extend([self.focused, yes]);
        assert!(
            run.focus[1] && yes,
            "首次显示或快捷键再次唤起后搜索框未聚焦"
        );
        let focus = if self.offscreen {
            format!("offscreen input_focus={:?}", [run.focus[1], run.focus[3]])
        } else {
            format!("window_input_focus={:?}", run.focus)
        };
        let report = format!("frames={} {focus} icons={}", run.frame, self.icons.len());
        let dir = run.dir;
        // 窗口实际焦点已经记录。独立模拟一次完整的获得和失去焦点事件。
        let _ = self.update(Msg::Focus(true));
        let _ = self.update(Msg::Focus(false));
        assert!(!self.visible);
        fs::write(
            dir.join("smoke.txt"),
            format!("{report} handler_checks=context-menu,pin-rows,pin-limit,pin-reorder,pin-edit,cancel,save,reload,escape,blur,monitor-popup,monitor-scroll,main,settings,plugins,hidden-recent,close-main"),
        )
        .expect("write diagnostics");
        iced::exit()
    }

    fn next_frame(&mut self, next: Option<&'static str>) -> Task<Msg> {
        let action = match next {
            Some(page) if page.ends_with("-menu") => self.show_smoke_menu(page),
            Some("image-reuse") => self.smoke_image_reuse(),
            Some("ocr-result") => return self.smoke_ocr(),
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
            Some(page) if tools::CONVERSIONS.contains(&page) => {
                return self.smoke_conversion(page);
            }
            Some(page) if page.starts_with("clipboard") => self.smoke_clipboard(page),
            Some("system-info") => {
                // 不调度读取系统信息的异步任务，直接送入固定样本。
                let _ = self.open_tool("system-info", None);
                let task = self.tools.smoke_system_info();
                assert!(self.result_copy("system-info").is_some());
                task.map(Msg::Toolkit)
            }
            Some(page) if page.starts_with("monitor") => return self.smoke_monitor(page),
            Some("archive-unpack") => self.update(Msg::Archives(crate::archives::Msg::Mode(true))),
            Some("workspace") => self.update(Msg::Native(desktop::Event::Main)),
            Some("settings") => self.smoke_open_settings(),
            Some("about") => {
                let task = self.update(super::about::open());
                assert!(self.about.visible() && self.section == Section::Settings);
                task
            }
            Some(page) if page.starts_with("hotkey-") => self.smoke_hotkeys(page),
            Some(page) if page.starts_with("startup-") => self.smoke_auto_start(page),
            Some(page) if page.starts_with("update-") => self.show_update_sample(page),
            Some("plugins") => {
                self.updates = Default::default();
                self.state.settings.skipped_app_version = None;
                self.persist();
                self.state.settings.theme = "light".into();
                assert_eq!(self.section, Section::Settings);
                self.smoke_plugin_center()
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
                return self.smoke_after(180, Step::Reopen);
            }
        };
        Task::batch([action, self.smoke_after(360, Step::Capture)])
    }

    fn smoke_clipboard(&mut self, page: &str) -> Task<Msg> {
        use crate::history::{Filter, Msg as Clip};
        use rtools_clipboard::{History, Kind};

        let msg = match page {
            "clipboard" => {
                if let Ok(code) = std::env::var("RTOOLS_SMOKE_LANGUAGE") {
                    rtools_i18n::select(rtools_i18n::preference_code(&code));
                }
                self.history = Some(History::sample());
                let work = self.open_tool("clipboard", None);
                assert!(self.tools.screenshot_bytes().is_none());
                return work;
            }
            "clipboard-dark" => {
                self.state.settings.theme = "dark".into();
                return Task::none();
            }
            "clipboard-starred" => {
                self.state.settings.theme = "light".into();
                Clip::Filter(Filter::Pinned)
            }
            _ => {
                let _ = self.update(Msg::History(Clip::Filter(Filter::Type(Kind::Image))));
                let image = self
                    .history
                    .as_ref()
                    .unwrap()
                    .entries()
                    .iter()
                    .find(|entry| entry.kind() == Kind::Image)
                    .expect("自检样本含图片");
                Clip::Preview(image.id)
            }
        };
        self.update(Msg::History(msg))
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
