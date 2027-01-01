//! 应用状态与消息。各工具持有自己的面板，窗口协调和消息分发由此处负责。

mod about;
mod actions;
mod auto_start;
mod background;
mod context_menu;
mod file_search;
mod hotkeys;
mod hub;
mod icons;
mod library;
mod links;
mod navigation;
mod pin_editor;
mod pointer;
mod screenshot;
mod smoke;
mod startup;
mod storage;
mod super_panel;
mod updates;
mod views;
mod webdav;

use crate::{
    archives, history, monitor, organizer, pictures, plugins, productivity, snippets, toolkit,
};
use hub::Section;
use iced::{
    Task,
    keyboard::{self, Key},
    widget::image::Handle,
    window,
};
use library::{COLUMNS, Entry, Library, Shelf};
use rtools_clipboard::History;
use rtools_desktop as desktop;
use rtools_search::FileIndex;
use rtools_store::{Item, State};
pub(crate) use startup::run;
use std::{path::PathBuf, sync::LazyLock, time::Duration};

const LOGO: &[u8] = include_bytes!("../assets/rtools.png");

// from_bytes 每次分配新 ID。复用同一个句柄，让每个窗口只缓存一份解码图像。
fn logo() -> Handle {
    static IMAGE: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(LOGO));
    IMAGE.clone()
}

// 原生浮窗的查找和 Iced 窗口标题必须始终使用同一份文案。
fn search_title() -> &'static str {
    rtools_i18n::tr("RTools · 快捷搜索")
}
const SEARCH: &str = "launcher-search";
const WIDTH: u32 = 760;
const TILE_HEIGHT: u32 = 79;
const ROW_GAP: u32 = 9;
const GRID_HEIGHT: u32 = 426;
const PANEL_HEIGHT: u32 = 522;

fn home_height(pins: usize) -> u32 {
    // 首页的固定区至少保留一行，超过一行时才增加窗高。
    match pins {
        0..=COLUMNS => GRID_HEIGHT,
        _ => GRID_HEIGHT + (TILE_HEIGHT + ROW_GAP),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Super,
    Shelf(Shelf),
    Tool(&'static str),
}

#[derive(Clone, Copy, Debug)]
enum OptionKey {
    Clipboard,
    Appearance(&'static str),
    Scheme(rtools_store::ColorScheme),
    Language(&'static str),
    Reindex,
}

// 键盘、链接、文件及插件消息可能含有选文或凭据，调试输出仅区分事件类型。
impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Msg")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

#[derive(Clone)]
enum Msg {
    Ready(window::Id),
    SystemTheme(iced::theme::Mode),
    Window(window::Id, iced::Event),
    Section(Section),
    QuickTool(&'static str),
    QuickSearch,
    #[cfg(windows)]
    CheckSearchFocus(desktop::SearchActivation),
    Focus(bool),
    Hide,
    Back,
    Quit,
    Drag,
    Native(desktop::Event),
    Super(super_panel::Event),
    Key(Key, keyboard::Modifiers),
    Apps(Vec<Entry>),
    Icon(String, Option<Handle>),
    Query(String),
    FileSearch(file_search::Event),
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
    Hotkey(hotkeys::Event),
    AutoStart(auto_start::Event),
    Background(background::Event),
    AppUpdate(updates::Event),
    Storage(storage::Event),
    About(about::Event),
    WebDav(webdav::Event),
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
    Screen(screenshot::Event),
    Picked(Result<String, String>),
    Smoke(smoke::Step),
}

struct Launcher {
    background_ui: background::Panel,
    system_mode: iced::theme::Mode,
    auto_start: auto_start::AutoStart,
    editing_key: Option<hotkeys::Editor>,
    updates: updates::Updates,
    storage: storage::Panel,
    about: about::Dialog,
    webdav: webdav::Sync,
    panel: super_panel::Panel,
    pictures: pictures::Panel,
    productivity: productivity::Panel,
    archives: archives::Panel,
    monitor: monitor::Panel,
    snippets: snippets::Panel,
    state: State,
    library: Library,
    apps_loading: bool,
    icons: icons::Cache,
    page: Page,
    query: String,
    items: Vec<Item>,
    selected: usize,
    offset: usize,
    revision: u64,
    saving: u64,
    dirty: bool,
    index: Option<FileIndex>,
    file_ui: file_search::Panel,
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
    #[cfg(windows)]
    pending_search: Option<desktop::SearchActivation>,
    background: bool,
    capturing: bool,
    shot: screenshot::Session,
    offscreen: bool,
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
