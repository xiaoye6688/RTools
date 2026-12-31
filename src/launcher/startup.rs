//! 启动和退出、系统事件订阅、应用扫描及图标工作线程。

use super::library::{Entry, Library, Shelf};
use super::{LOGO, Launcher, Msg, Page, Section, WIDTH, home_height, search_title, smoke};
use crate::{plugins, style};
use iced::futures::channel::mpsc::unbounded;
use iced::widget::image::Handle;
use iced::{Size, Subscription, Task, Theme, event, keyboard, window};
use rtools_clipboard::History;
use rtools_desktop as desktop;
use rtools_store::State;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

fn launch_mode(args: impl Iterator<Item = std::ffi::OsString>) -> desktop::LaunchMode {
    if args.skip(1).any(|arg| arg == "--background") {
        desktop::LaunchMode::Background
    } else {
        desktop::LaunchMode::Interactive
    }
}

pub(crate) fn run() -> iced::Result {
    let smoke = smoke::Run::from_env();
    let state = rtools_store::load();
    rtools_i18n::initialize(
        &rtools_store::data_dir().join("locales"),
        &state.settings.language,
    );
    let mode = launch_mode(std::env::args_os());
    if smoke.as_ref().is_some_and(smoke::Run::offscreen) {
        smoke::render(state, smoke.expect("已校验的隔离自检"));
        return Ok(());
    }
    // 自检使用独立数据目录，不接管正常实例的托盘、快捷键或单实例锁。
    let events = if smoke.is_some() {
        Ok(mpsc::channel().1)
    } else {
        match desktop::start("RTools", super::hotkeys::configured(&state.settings), mode) {
            Err(e) if e == "already-running" => return Ok(()),
            other => other,
        }
    };
    let trigger_error = if smoke.is_none() && events.is_ok() {
        desktop::set_panel_trigger(super::super_panel::trigger(
            &state.settings.super_panel.gesture,
        ))
        .err()
    } else {
        None
    };
    let initial = Mutex::new(Some((state, events, smoke)));
    let result = iced::daemon(
        move || {
            let (state, events, smoke) = initial
                .lock()
                .unwrap()
                .take()
                .expect("one launcher per process");
            let (mut app, task) = Launcher::new(state, events, smoke, mode);
            if let Some(reason) = &trigger_error {
                app.notice = Some(reason.clone());
            }
            (
                app,
                Task::batch([task, iced::system::theme().map(Msg::SystemTheme)]),
            )
        },
        Launcher::update,
        Launcher::view,
    )
    .title(|app: &Launcher, id| {
        if id == app.window {
            search_title().to_owned()
        } else if app
            .shot
            .editor
            .as_ref()
            .is_some_and(|editor| editor.id == id)
        {
            super::screenshot::TITLE.to_owned()
        } else {
            "RTools".to_owned()
        }
    })
    .default_font(style::FONT)
    .theme(|app: &Launcher, _| app.theme())
    .style(|app: &Launcher, _: &Theme| style::window(&app.content_theme()))
    .subscription(Launcher::subscription)
    .run();
    desktop::stop();
    result
}

pub(super) fn app_icon() -> Option<window::Icon> {
    image::load_from_memory(LOGO).ok().and_then(|image| {
        let icon = image.into_rgba8();
        let (w, h) = icon.dimensions();
        window::icon::from_rgba(icon.into_raw(), w, h).ok()
    })
}

pub(super) fn scan() -> Task<Msg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| Entry::apps(rtools_catalog::scan_apps(), Shelf::Apps))
                .await
                .unwrap_or_default()
        },
        Msg::Apps,
    )
}

pub(super) fn new_history() -> History {
    History::new(rtools_store::data_dir().join("clipboard"))
}

// Long-lived STA workers keep the Shell initialized. A burst of scroll events
// must not allocate an unbounded number of blocking COM threads.
fn icon_workers(offscreen: bool) -> (Option<mpsc::Sender<String>>, Task<Msg>) {
    if offscreen {
        return (None, Task::none());
    }
    let (requests, rx) = mpsc::channel::<String>();
    let rx = std::sync::Arc::new(Mutex::new(rx));
    let (output, completed) = unbounded();
    for _ in 0..2 {
        let queue = rx.clone();
        let tx = output.clone();
        std::thread::spawn(move || {
            rtools_catalog::with_icon_session(|| {
                loop {
                    let request = queue.lock().unwrap().recv();
                    let Ok(target) = request else { break };
                    let handle = rtools_catalog::icon_png(&target, 48).map(Handle::from_bytes);
                    if tx.unbounded_send(Msg::Icon(target, handle)).is_err() {
                        break;
                    }
                }
            })
        });
    }
    (Some(requests), Task::run(completed, std::convert::identity))
}

fn native_events(
    events: Result<mpsc::Receiver<desktop::Event>, String>,
) -> (Task<Msg>, Option<String>) {
    match events {
        Ok(receiver) => {
            let (tx, rx) = unbounded();
            std::thread::spawn(move || {
                for event in receiver {
                    if tx.unbounded_send(event).is_err() {
                        break;
                    }
                }
            });
            (Task::run(rx, Msg::Native), None)
        }
        Err(e) => (Task::none(), Some(rtools_i18n::trf!("托盘启动失败，{}", e))),
    }
}

impl Launcher {
    pub(super) fn new(
        mut state: State,
        events: Result<mpsc::Receiver<desktop::Event>, String>,
        smoke: Option<smoke::Run>,
        mode: desktop::LaunchMode,
    ) -> (Self, Task<Msg>) {
        let (native, notice) = if smoke.is_some() {
            (Task::none(), None)
        } else {
            native_events(events)
        };
        let plugin = plugins::Panel::default();
        let mut library = Library::default();
        library.update_plugins(&plugin);
        // 桌面服务失败时保留主窗口，让用户看得到错误并能退出。
        let background = notice.is_none() && mode == desktop::LaunchMode::Background;
        if smoke.is_some() {
            smoke::prepare(&mut state);
        }
        let index = (state.settings.file_search && smoke.is_none())
            .then(|| super::file_search::new_index(&state.settings));
        let history = state.settings.clipboard.then(new_history);
        let offscreen = smoke.as_ref().is_some_and(smoke::Run::offscreen);
        let (icon_queue, icons) = icon_workers(offscreen);
        let (window, open) = window::open(window::Settings {
            size: Size::new(WIDTH as f32, home_height(state.pins.len()) as f32),
            position: window::Position::Centered,
            resizable: false,
            decorations: false,
            transparent: true,
            visible: false,
            level: window::Level::AlwaysOnTop,
            // 快捷搜索与超级面板共用这个浮窗，独立主窗口仍使用默认的任务栏设置。
            #[cfg(windows)]
            platform_specific: window::settings::PlatformSpecific {
                skip_taskbar: true,
                ..Default::default()
            },
            exit_on_close_request: false,
            icon: app_icon(),
            ..Default::default()
        });
        let mut app = Self {
            background_ui: Default::default(),
            system_mode: iced::theme::Mode::None,
            offscreen,
            auto_start: Default::default(),
            editing_key: None,
            updates: Default::default(),
            about: Default::default(),
            webdav: Default::default(),
            panel: super::super_panel::Panel::new(&state.settings.super_panel.translator),
            pictures: Default::default(),
            productivity: Default::default(),
            archives: Default::default(),
            monitor: Default::default(),
            snippets: Default::default(),
            icon_queue,
            state,
            library,
            plugin,
            history,
            index,
            file_ui: Default::default(),
            smoke,
            background,
            notice,
            icons: HashMap::new(),
            requested: HashSet::new(),
            window,
            main_window: None,
            section: Section::Home,
            visible: false,
            focused: false,
            #[cfg(windows)]
            pending_search: None,
            page: Page::Home,
            query: String::new(),
            items: vec![],
            selected: 0,
            offset: 0,
            revision: 0,
            saving: 0,
            dirty: false,
            menu: None,
            pin_editor: None,
            pin_drag: None,
            pin_hover: None,
            awaiting_index: false,
            apps_loading: true,
            loading_files: false,
            capturing: false,
            shot: Default::default(),
            notes: Default::default(),
            clips: Default::default(),
            tools: Default::default(),
        };
        let applications = if app.prepare_theme_sample() || app.prepare_search_sample() {
            Task::none()
        } else {
            scan()
        };
        let first = app.refresh();
        #[cfg(feature = "legacy-js")]
        let first = {
            app.plugin.auto_update = app.state.settings.plugin_auto_update && app.smoke.is_none();
            app.plugin
                .file_menu
                .clone_from(&app.state.settings.file_plugins);
            let updates = app.plugin.update(plugins::Msg::Scheduled).map(Msg::Plugins);
            Task::batch([first, updates])
        };
        let check = app.initial_update_check();
        let login = app.refresh_auto_start();
        (
            app,
            Task::batch([
                open.map(Msg::Ready),
                native,
                applications,
                first,
                icons,
                check,
                login,
            ]),
        )
    }

    pub(super) fn theme(&self) -> Option<Theme> {
        // 跟随系统时窗口保持自动模式，否则原生窗口会锁定当前明暗。
        matches!(self.state.settings.theme.as_str(), "dark" | "light").then(|| self.content_theme())
    }

    pub(super) fn content_theme(&self) -> Theme {
        let settings = &self.state.settings;
        let dark = match settings.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => self.system_mode == iced::theme::Mode::Dark,
        };
        style::theme(settings.color_scheme, dark)
    }

    fn subscription(&self) -> Subscription<Msg> {
        // 只把相关事件交给对应窗口，避免在插件市场滚动时给搜索结果翻页。
        let events = event::listen_with(|event, status, id| match event {
            iced::Event::Mouse(iced::mouse::Event::WheelScrolled { .. })
                if status == event::Status::Captured =>
            {
                None
            }
            iced::Event::Window(
                window::Event::CloseRequested
                | window::Event::Focused
                | window::Event::Unfocused
                | window::Event::FileDropped(_),
            )
            | iced::Event::Keyboard(keyboard::Event::KeyPressed { .. })
            | iced::Event::Mouse(iced::mouse::Event::WheelScrolled { .. }) => {
                Some(Msg::Window(id, event))
            }
            _ => None,
        });
        let events = if self.visible && self.page == Page::Tool("monitor") {
            Subscription::batch([events, self.monitor.subscription().map(Msg::Monitor)])
        } else {
            events
        };
        let events = Subscription::batch([
            events,
            iced::system::theme_changes().map(Msg::SystemTheme),
            self.update_subscription(),
            self.dependency_subscription(),
            self.productivity.subscription().map(Msg::Productivity),
        ]);
        // 不依赖剪贴板或文件扫描的短周期定时器，关闭开关后取消订阅。
        #[cfg(feature = "legacy-js")]
        let events = if self.plugin.auto_update && self.smoke.is_none() {
            Subscription::batch([
                events,
                iced::time::every(Duration::from_secs(6 * 3600))
                    .map(|_| Msg::Plugins(plugins::Msg::Scheduled)),
            ])
        } else {
            events
        };
        if self.history.is_some()
            || (cfg!(windows)
                && self.visible
                && self.is_launcher()
                && self.searching()
                && self.index.is_some())
            || (self.awaiting_index || self.index.as_ref().is_some_and(|i| i.is_scanning()))
                && (self.visible
                    || (self.main_window.is_some() && self.section == Section::Settings))
        {
            Subscription::batch([
                events,
                iced::time::every(Duration::from_millis(800)).map(|_| Msg::Tick),
            ])
        } else {
            events
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop::LaunchMode::{Background, Interactive};

    #[test]
    fn only_an_explicit_background_argument_suppresses_the_main_window() {
        let mode = |args: &[&str]| launch_mode(args.iter().map(Into::into));
        assert_eq!(mode(&["rtools"]), Interactive);
        assert_eq!(mode(&["--background"]), Interactive);
        assert_eq!(mode(&["rtools", "--background=true"]), Interactive);
        assert_eq!(mode(&["rtools", "--background"]), Background);
    }
}
