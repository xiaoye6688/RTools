#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod actions;
mod archives;
mod history;
mod library;
mod links;
mod monitor;
mod organizer;
mod pictures;
#[cfg_attr(not(feature = "legacy-js"), path = "native_plugins.rs")]
mod plugins;
mod pointer;
mod productivity;
mod smoke;
mod snippets;
mod style;
mod toolkit;
mod views;

use iced::{
    Element, Size, Subscription, Task, Theme, event,
    futures::channel::mpsc::unbounded,
    keyboard::{self, Key, key::Named},
    widget::{image::Handle, operation},
    window,
};
use library::{
    COLUMNS, Entry, LIST, Library, PAGE, Shelf, file_item, is_external, is_plugin, tool_item,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::Duration,
};
use ztools_clipboard::History;
use ztools_desktop as desktop;
use ztools_search::FileIndex;
use ztools_store::{Item, State};

const TITLE: &str = "ZTools Rust";
const SEARCH: &str = "launcher-search";
const WIDTH: u32 = 760;
const HOME_HEIGHT: u32 = 426;
const PANEL_HEIGHT: u32 = 522;

fn main() -> iced::Result {
    #[cfg(feature = "legacy-js")]
    if ztools_plugins::run_worker_if_requested() {
        return Ok(());
    }
    let state = ztools_store::load();
    let events = match desktop::start(TITLE, state.settings.double_alt) {
        Err(e) if e == "already-running" => return Ok(()),
        other => other,
    };
    let initial = Mutex::new(Some((state, events)));
    let icon = image::load_from_memory(include_bytes!("../assets/ztools.png"))
        .ok()
        .and_then(|image| {
            let icon = image.into_rgba8();
            let (w, h) = icon.dimensions();
            window::icon::from_rgba(icon.into_raw(), w, h).ok()
        });
    let result = iced::application(
        move || {
            let (state, events) = initial
                .lock()
                .unwrap()
                .take()
                .expect("one launcher per process");
            Launcher::new(state, events)
        },
        Launcher::update,
        Launcher::view,
    )
    .title(TITLE)
    .default_font(style::FONT)
    .theme(Launcher::theme)
    .style(|_, theme: &Theme| iced::theme::Style {
        background_color: iced::Color::TRANSPARENT,
        text_color: style::palette(theme).fg,
    })
    .window(window::Settings {
        size: Size::new(WIDTH as f32, HOME_HEIGHT as f32),
        position: window::Position::Centered,
        resizable: false,
        decorations: false,
        transparent: true,
        visible: false,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        icon,
        ..Default::default()
    })
    .subscription(Launcher::subscription)
    .run();
    desktop::stop();
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Shelf(Shelf),
    Tool(&'static str),
}
#[derive(Clone, Copy, Debug)]
enum OptionKey {
    Alt,
    AutoStart,
    Files,
    Clipboard,
    Appearance(&'static str),
    Reindex,
}
#[derive(Clone, Debug)]
enum Msg {
    Ready(window::Id),
    Focus(bool),
    Hide,
    Back,
    Quit,
    Drag,
    Native(desktop::Event),
    Key(Key, keyboard::Modifiers),
    Apps(Vec<Entry>),
    Icon(String, Option<Handle>),
    Query(String),
    Fetch(u64),
    Files(u64, Vec<PathBuf>),
    Drop(PathBuf),
    Browse(Shelf),
    Turn(i32),
    Launch(Item),
    Submit,
    Started(Item, Result<(), String>),
    Pin(Item),
    GrabPin(usize),
    HoverPin(usize, bool),
    DropPin(Option<usize>),
    Shift(usize, i32),
    Forget(Item),
    Reveal(Item),
    Dismiss,
    EditPins,
    Change(OptionKey),
    Save(u64),
    Tick,
    Organizer(organizer::Msg),
    Plugins(plugins::Msg),
    Toolkit(toolkit::Msg),
    History(history::Msg),
    Archives(archives::Msg),
    Monitor(monitor::Msg),
    Snippets(snippets::Msg),
    Productivity(productivity::Msg),
    Pictures(pictures::Msg),
    Captured(Result<Vec<u8>, String>),
    Picked(Result<String, String>),
    Smoke(smoke::Step),
}

struct Launcher {
    pictures: pictures::Panel,
    productivity: productivity::Panel,
    archives: archives::Panel,
    monitor: monitor::Panel,
    snippets: snippets::Panel,
    state: State,
    library: Library,
    apps_loading: bool,
    icons: HashMap<String, Handle>,
    requested: HashSet<String>,
    icon_queue: mpsc::Sender<String>,
    page: Page,
    query: String,
    items: Vec<Item>,
    selected: usize,
    offset: usize,
    revision: u64,
    saving: u64,
    dirty: bool,
    index: Option<FileIndex>,
    editing: bool,
    pin_drag: Option<(usize, bool)>,
    pin_hover: Option<usize>,
    awaiting_index: bool,
    notice: Option<String>,
    loading_files: bool,
    window: Option<window::Id>,
    visible: bool,
    focused: bool,
    background: bool,
    capturing: bool,
    history: Option<History>,
    clips: history::Panel,
    notes: organizer::Panel,
    plugin: plugins::Panel,
    tools: toolkit::Panel,
    smoke: Option<smoke::Run>,
}

fn after(ms: u64, msg: Msg) -> Task<Msg> {
    Task::perform(
        async move { tokio::time::sleep(Duration::from_millis(ms)).await },
        move |_| msg.clone(),
    )
}

fn scan() -> Task<Msg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| Entry::apps(ztools_catalog::scan_apps(), Shelf::Apps))
                .await
                .unwrap_or_default()
        },
        Msg::Apps,
    )
}
fn new_index() -> FileIndex {
    FileIndex::start(ztools_search::default_roots())
}
fn new_history() -> History {
    History::new(ztools_store::data_dir().join("clipboard"))
}

// Long-lived STA workers keep the Shell initialized. A burst of scroll events
// must not allocate an unbounded number of blocking COM threads.
fn icon_workers() -> (mpsc::Sender<String>, Task<Msg>) {
    let (requests, rx) = mpsc::channel::<String>();
    let rx = std::sync::Arc::new(Mutex::new(rx));
    let (output, completed) = unbounded();
    for _ in 0..2 {
        let queue = rx.clone();
        let tx = output.clone();
        std::thread::spawn(move || {
            ztools_catalog::with_icon_session(|| {
                loop {
                    let request = queue.lock().unwrap().recv();
                    let Ok(target) = request else { break };
                    let handle = ztools_catalog::icon_png(&target, 48).map(Handle::from_bytes);
                    if tx.unbounded_send(Msg::Icon(target, handle)).is_err() {
                        break;
                    }
                }
            })
        });
    }
    (requests, Task::run(completed, std::convert::identity))
}

impl Launcher {
    fn new(
        mut state: State,
        events: Result<mpsc::Receiver<desktop::Event>, String>,
    ) -> (Self, Task<Msg>) {
        let smoke = smoke::Run::from_env();
        let (native, notice) = match events {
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
            Err(e) => (Task::none(), Some(format!("托盘启动失败，{e}"))),
        };
        let plugin = plugins::Panel::default();
        let mut library = Library::default();
        library.update_plugins(plugin.entries());
        let background = notice.is_none() && std::env::args().any(|arg| arg == "--background");
        if smoke.is_some() {
            smoke::prepare(&mut state);
        }
        state.settings.launch_at_login = ztools_utilities::auto_start_enabled();
        let index = (state.settings.file_search && smoke.is_none()).then(new_index);
        let history = state.settings.clipboard.then(new_history);
        let (icon_queue, icons) = icon_workers();
        let mut app = Self {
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
            smoke,
            background,
            notice,
            icons: HashMap::new(),
            requested: HashSet::new(),
            window: None,
            visible: false,
            focused: false,
            page: Page::Home,
            query: String::new(),
            items: vec![],
            selected: 0,
            offset: 0,
            revision: 0,
            saving: 0,
            dirty: false,
            editing: false,
            pin_drag: None,
            pin_hover: None,
            awaiting_index: false,
            apps_loading: true,
            loading_files: false,
            capturing: false,
            notes: Default::default(),
            clips: Default::default(),
            tools: Default::default(),
        };
        let first = app.refresh();
        (app, Task::batch([native, scan(), first, icons]))
    }
    fn theme(&self) -> Option<Theme> {
        match self.state.settings.theme.as_str() {
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        }
    }
    fn subscription(&self) -> Subscription<Msg> {
        let events = event::listen_with(|event, _, id| match event {
            iced::Event::Window(w) => match w {
                window::Event::Opened { .. } => Some(Msg::Ready(id)),
                window::Event::Focused => Some(Msg::Focus(true)),
                window::Event::Unfocused => Some(Msg::Focus(false)),
                window::Event::CloseRequested => Some(Msg::Hide),
                window::Event::FileDropped(p) => Some(Msg::Drop(p)),
                _ => None,
            },
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                Some(Msg::Key(key, modifiers))
            }
            iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta }) => {
                let y = match delta {
                    iced::mouse::ScrollDelta::Lines { y, .. } => y,
                    iced::mouse::ScrollDelta::Pixels { y, .. } => y / 12.,
                };
                (y.abs() >= 0.5).then_some(Msg::Turn(if y < 0. { 1 } else { -1 }))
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
            self.productivity.subscription().map(Msg::Productivity),
        ]);
        if self.history.is_some()
            || (self.awaiting_index || self.index.as_ref().is_some_and(|i| i.is_scanning()))
                && self.visible
        {
            Subscription::batch([
                events,
                iced::time::every(Duration::from_millis(800)).map(|_| Msg::Tick),
            ])
        } else {
            events
        }
    }
    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }
    fn is_launcher(&self) -> bool {
        !matches!(self.page, Page::Tool(_))
    }
    fn height(&self) -> u32 {
        if !self.is_launcher() {
            PANEL_HEIGHT
        } else if self.searching() {
            472
        } else {
            HOME_HEIGHT
        }
    }
    fn focus(&self) -> Task<Msg> {
        if self.visible && self.is_launcher() {
            operation::focus(SEARCH)
        } else {
            Task::none()
        }
    }
    fn show(&mut self) -> Task<Msg> {
        if self.capturing {
            return Task::none();
        }
        self.visible = true;
        desktop::show(TITLE, WIDTH, self.height());
        self.focus()
    }
    fn hide(&mut self) {
        self.pin_drag = None;
        self.pin_hover = None;
        self.awaiting_index = false;
        self.pictures.reset(false);
        self.flush();
        self.tools.close();
        self.visible = false;
        self.focused = false;
        desktop::hide(TITLE);
        self.page = Page::Home;
        self.editing = false;
        self.query.clear();
        self.revision += 1;
        self.loading_files = false;
        self.selected = 0;
        self.offset = 0;
        self.library.update_plugins(self.plugin.entries());
        self.items = self.library.results(&self.state, "", None);
    }
    fn flush(&mut self) {
        if self.dirty {
            match ztools_store::save(&self.state) {
                Ok(()) => self.dirty = false,
                Err(e) => self.notice = Some(format!("无法保存，{e}")),
            }
        }
    }
    fn persist(&mut self) {
        self.dirty = true;
        self.flush();
    }
    fn refresh(&mut self) -> Task<Msg> {
        let section = match self.page {
            Page::Shelf(s) => Some(s),
            _ => None,
        };
        self.items = self.library.results(&self.state, &self.query, section);
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
        self.offset = self.selected / self.capacity() * self.capacity();
        self.revision += 1;
        let query = self.query.trim();
        self.loading_files =
            self.is_launcher() && self.index.is_some() && query.len() >= 2 && query.len() <= 512;
        self.awaiting_index =
            self.loading_files && self.index.as_ref().is_some_and(FileIndex::is_scanning);
        let lookup = if self.loading_files {
            after(130, Msg::Fetch(self.revision))
        } else {
            Task::none()
        };
        Task::batch([lookup, self.load_icons()])
    }
    fn capacity(&self) -> usize {
        if self.searching() { LIST } else { PAGE }
    }
    fn visible_items(&self) -> &[Item] {
        let start = self.offset.min(self.items.len());
        &self.items[start..(start + self.capacity()).min(self.items.len())]
    }
    fn load_icons(&mut self) -> Task<Msg> {
        if !self.is_launcher() {
            return Task::none();
        }
        // Visible entries only. Keep disk and shell calls off the event loop.
        let targets: Vec<_> = self
            .visible_items()
            .iter()
            .filter(|i| is_external(&i.target) && !i.target.starts_with(links::PREFIX))
            .map(|i| i.target.clone())
            .collect();
        if self.requested.len() > 480 {
            self.requested.retain(|s| targets.contains(s));
            self.icons.retain(|s, _| targets.contains(s));
        }
        for target in targets {
            if self.requested.insert(target.clone()) {
                let _ = self.icon_queue.send(target);
            }
        }
        Task::none()
    }
    fn navigate(&mut self, page: Page) -> Task<Msg> {
        self.pin_hover = None;
        self.pin_drag = None;
        self.pictures.reset(false);
        self.flush();
        self.tools.close();
        self.page = page;
        self.selected = 0;
        self.offset = 0;
        self.editing = false;
        self.query.clear();
        if self.visible {
            self.notice = None;
        }
        self.library.update_plugins(self.plugin.entries());
        Task::batch([self.refresh(), self.focus()])
    }
    fn open_tool(&mut self, id: &'static str, target: Option<&str>) -> Task<Msg> {
        self.pin_drag = None;
        self.pin_hover = None;
        self.awaiting_index = false;
        self.pictures.reset(id == "ocr");
        self.page = Page::Tool(id);
        self.editing = false;
        self.notice = None;
        self.revision += 1;
        let work = match id {
            "memo" | "todo" => self.notes.open(id, &self.state).map(Msg::Organizer),
            "plugins" => self.plugin.open(target).map(Msg::Plugins),
            "settings" | "ocr" | "image" => Task::none(),
            "calendar" | "focus" => self.productivity.open(id).map(Msg::Productivity),
            "clipboard" => self.clips.open().map(Msg::History),
            "archive" => self.archives.open().map(Msg::Archives),
            "snippets" | "emoji" => self.snippets.open(id).map(Msg::Snippets),
            "monitor" => self.monitor.open().map(Msg::Monitor),
            _ => self
                .tools
                .open(
                    id,
                    if id == "calculator" && ztools_tools::calculate(&self.query).is_some() {
                        &self.query
                    } else {
                        ""
                    },
                )
                .map(Msg::Toolkit),
        };
        self.query.clear();
        work
    }
    fn launch(&mut self, item: Item) -> Task<Msg> {
        if let Some(value) = item.target.strip_prefix("copy:") {
            match ztools_clipboard::copy_text(value) {
                Ok(()) => self.hide(),
                Err(e) => self.notice = Some(e),
            }
            return Task::none();
        }
        if let Some(id) = item.target.strip_prefix("tool:") {
            if let Some(t) = ztools_builtin::get(id) {
                self.state.record(item);
                let action = self.open_tool(t.id, None);
                self.persist();
                return action;
            }
            self.notice = Some("此工具暂不可用".into());
            return Task::none();
        }
        if is_plugin(&item.target) {
            self.state.record(item.clone());
            let action = self.open_tool("plugins", Some(&item.target));
            self.persist();
            return action;
        }
        self.notice = None;
        self.hide();
        let target = item.target.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || match target.strip_prefix(links::PREFIX) {
                    Some(link) => links::open(link),
                    None => ztools_catalog::open(&target),
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |result| Msg::Started(item.clone(), result),
        )
    }
}
