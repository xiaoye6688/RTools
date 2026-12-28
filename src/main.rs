#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod actions;
mod archives;
mod context_menu;
mod history;
mod hub;
mod library;
mod links;
mod monitor;
mod organizer;
mod pictures;
mod pin_editor;
#[cfg_attr(not(feature = "legacy-js"), path = "native_plugins.rs")]
mod plugins;
mod pointer;
mod productivity;
mod smoke;
mod snippets;
mod style;
mod toolkit;
mod views;

use hub::Section;
use iced::{
    Element, Size, Subscription, Task, Theme, event,
    futures::channel::mpsc::unbounded,
    keyboard::{self, Key, key::Named},
    widget::{image::Handle, operation},
    window,
};
use library::{
    COLUMNS, Entry, HOME_CAPACITY, LIST, Library, MAX_PINS, PAGE, Shelf, file_item, is_external,
    is_plugin, tool_item,
};
use rtools_clipboard::History;
use rtools_desktop as desktop;
use rtools_search::FileIndex;
use rtools_store::{Item, State};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::Duration,
};

const TITLE: &str = "RTools · 快捷搜索";
const SEARCH: &str = "launcher-search";
const WIDTH: u32 = 760;
const TILE_HEIGHT: u32 = 79;
const ROW_GAP: u32 = 9;
const GRID_HEIGHT: u32 = 426;
const PANEL_HEIGHT: u32 = 522;

fn home_height(pins: usize) -> u32 {
    // 空组只保留添加入口，行间距只算在实际存在的两行之间。
    match pins {
        0 => GRID_HEIGHT - TILE_HEIGHT,
        1..=COLUMNS => GRID_HEIGHT,
        _ => GRID_HEIGHT + (TILE_HEIGHT + ROW_GAP),
    }
}

fn main() -> iced::Result {
    #[cfg(feature = "legacy-js")]
    if rtools_plugins::run_worker_if_requested() {
        return Ok(());
    }
    let state = rtools_store::load();
    let smoke = smoke::Run::from_env();
    // 自检使用独立数据目录，不接管正常实例的托盘、快捷键或单实例锁。
    let events = if smoke.is_some() {
        Ok(mpsc::channel().1)
    } else {
        match desktop::start("RTools", state.settings.double_alt) {
            Err(e) if e == "already-running" => return Ok(()),
            other => other,
        }
    };
    let initial = Mutex::new(Some((state, events, smoke)));
    let result = iced::daemon(
        move || {
            let (state, events, smoke) = initial
                .lock()
                .unwrap()
                .take()
                .expect("one launcher per process");
            Launcher::new(state, events, smoke)
        },
        Launcher::update,
        Launcher::view,
    )
    .title(|app: &Launcher, id| {
        if id == app.window {
            TITLE.to_owned()
        } else {
            "RTools".to_owned()
        }
    })
    .default_font(style::FONT)
    .theme(|app: &Launcher, _| app.theme())
    .style(|_, theme: &Theme| iced::theme::Style {
        // macOS 在原生图层裁剪圆角，先铺同色底，避免半透明边缘混入黑色。
        background_color: if cfg!(target_os = "macos") {
            style::palette(theme).bg
        } else {
            iced::Color::TRANSPARENT
        },
        text_color: style::palette(theme).fg,
    })
    .subscription(Launcher::subscription)
    .run();
    desktop::stop();
    result
}

fn app_icon() -> Option<window::Icon> {
    image::load_from_memory(include_bytes!("../assets/rtools.png"))
        .ok()
        .and_then(|image| {
            let icon = image.into_rgba8();
            let (w, h) = icon.dimensions();
            window::icon::from_rgba(icon.into_raw(), w, h).ok()
        })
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
    Window(window::Id, iced::Event),
    Section(Section),
    QuickTool(&'static str),
    QuickSearch,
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
    MenuAt(context_menu::Target, iced::Point),
    MenuHover(context_menu::Action),
    MenuPick(context_menu::Action),
    CloseMenu,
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
    FinishPins(bool),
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
    menu: Option<context_menu::Menu>,
    pin_editor: Option<pin_editor::Editor>,
    pin_drag: Option<(usize, bool)>,
    pin_hover: Option<usize>,
    awaiting_index: bool,
    notice: Option<String>,
    loading_files: bool,
    window: window::Id,
    main_window: Option<window::Id>,
    section: Section,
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
            tokio::task::spawn_blocking(|| Entry::apps(rtools_catalog::scan_apps(), Shelf::Apps))
                .await
                .unwrap_or_default()
        },
        Msg::Apps,
    )
}
fn new_index() -> FileIndex {
    FileIndex::start(rtools_search::default_roots())
}
fn new_history() -> History {
    History::new(rtools_store::data_dir().join("clipboard"))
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
    (requests, Task::run(completed, std::convert::identity))
}

impl Launcher {
    fn new(
        mut state: State,
        events: Result<mpsc::Receiver<desktop::Event>, String>,
        smoke: Option<smoke::Run>,
    ) -> (Self, Task<Msg>) {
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
        state.settings.launch_at_login = rtools_utilities::auto_start_enabled();
        let index = (state.settings.file_search && smoke.is_none()).then(new_index);
        let history = state.settings.clipboard.then(new_history);
        let (icon_queue, icons) = icon_workers();
        let (window, open) = window::open(window::Settings {
            size: Size::new(WIDTH as f32, home_height(state.pins.len()) as f32),
            position: window::Position::Centered,
            resizable: false,
            decorations: false,
            transparent: true,
            visible: false,
            level: window::Level::AlwaysOnTop,
            exit_on_close_request: false,
            icon: app_icon(),
            ..Default::default()
        });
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
            window,
            main_window: None,
            section: Section::Home,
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
            menu: None,
            pin_editor: None,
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
        (
            app,
            Task::batch([open.map(Msg::Ready), native, scan(), first, icons]),
        )
    }
    fn theme(&self) -> Option<Theme> {
        match self.state.settings.theme.as_str() {
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        }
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
            self.productivity.subscription().map(Msg::Productivity),
        ]);
        if self.history.is_some()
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
    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }
    fn is_launcher(&self) -> bool {
        !matches!(self.page, Page::Tool(_))
    }
    fn window_size(&self) -> (u32, u32) {
        if self.pin_editor.is_some() {
            return pin_editor::size(self.visible_items().len());
        }
        let height = match self.page {
            Page::Tool(_) => PANEL_HEIGHT,
            _ if self.searching() => 472,
            Page::Home => home_height(self.state.pins.len()),
            Page::Shelf(Shelf::Pinned) => {
                let rows = self.visible_items().len().div_ceil(COLUMNS).max(1);
                GRID_HEIGHT - (PAGE / COLUMNS - rows) as u32 * (TILE_HEIGHT + ROW_GAP)
            }
            Page::Shelf(_) => GRID_HEIGHT,
        };
        (WIDTH, height)
    }
    fn focus(&self) -> Task<Msg> {
        if self.visible && self.is_launcher() && self.pin_editor.is_none() {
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
        let (width, height) = self.window_size();
        desktop::show(TITLE, width, height);
        self.focus()
    }
    fn hide(&mut self) {
        self.menu = None;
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
        self.pin_editor = None;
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
            match rtools_store::save(&self.state) {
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
        self.items = if let Some(editor) = &self.pin_editor {
            self.library.shelf(&editor.draft, Shelf::Pinned)
        } else {
            self.library.results(&self.state, &self.query, section)
        };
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
        if self.searching() {
            LIST
        } else if self.pin_editor.is_some() || self.page == Page::Shelf(Shelf::Pinned) {
            MAX_PINS
        } else if self.page == Page::Home {
            HOME_CAPACITY
        } else {
            PAGE
        }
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
        self.menu = None;
        self.pin_hover = None;
        self.pin_drag = None;
        self.pictures.reset(false);
        self.flush();
        self.tools.close();
        self.page = page;
        self.selected = 0;
        self.offset = 0;
        self.pin_editor = None;
        self.query.clear();
        if self.visible {
            self.notice = None;
        }
        self.library.update_plugins(self.plugin.entries());
        Task::batch([self.refresh(), self.focus()])
    }
    fn open_tool(&mut self, id: &'static str, target: Option<&str>) -> Task<Msg> {
        self.menu = None;
        match id {
            "settings" => return self.open_section(Section::Settings, None),
            "plugins" => return self.open_section(Section::Plugins, target),
            _ => {}
        }
        self.pin_drag = None;
        self.pin_hover = None;
        self.awaiting_index = false;
        self.pictures.reset(id == "ocr");
        self.page = Page::Tool(id);
        self.pin_editor = None;
        self.notice = None;
        self.revision += 1;
        let work = match id {
            "memo" | "todo" => self.notes.open(id, &self.state).map(Msg::Organizer),
            "ocr" | "image" => Task::none(),
            "calendar" | "focus" => self.productivity.open(id).map(Msg::Productivity),
            "clipboard" => self.clips.open().map(Msg::History),
            "archive" => self.archives.open().map(Msg::Archives),
            "snippets" | "emoji" => self.snippets.open(id).map(Msg::Snippets),
            "monitor" => self.monitor.open().map(Msg::Monitor),
            _ => self
                .tools
                .open(
                    id,
                    if id == "calculator" && rtools_tools::calculate(&self.query).is_some() {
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
            match rtools_clipboard::copy_text(value) {
                Ok(()) => self.hide(),
                Err(e) => self.notice = Some(e),
            }
            return Task::none();
        }
        if let Some(id) = item.target.strip_prefix("tool:") {
            if let Some(t) = rtools_builtin::get(id) {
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
                    None => rtools_catalog::open(&target),
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |result| Msg::Started(item.clone(), result),
        )
    }
}
