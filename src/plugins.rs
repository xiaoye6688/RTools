//! 插件中心。加载目录、查看详情和编辑输入都不会执行插件。
use crate::style::{self, BOLD, action, card, glyph, line, pill, secondary, selectable};
use ::image::{ImageFormat, ImageReader, Limits};
use iced::{
    Center, Element, Fill, Task,
    widget::{
        button, column, container, image, operation, row, scrollable, space, text, text_editor,
        text_input,
    },
};
use rtools_market::Listing;
use rtools_plugins::View;
use rtools_store::{Item, data_dir};
use std::{
    fs,
    io::{Cursor, ErrorKind},
    path::{Path, PathBuf},
    sync::Arc,
};

const SEARCH: &str = "plugin-search";
const INPUT: &str = "plugin-input";
const FIELD: &str = "plugin-field";
const LIST: &str = "plugin-list";
const BATCH_SIZE: usize = 32;
// 市场解包器禁止以点开头的路径。此目录仅由本界面在新安装成功时创建。
const MANAGED: &str = ".ztools-market-v1";
const DISABLED: &str = "disabled";
const LIMITS: &str = "仅兼容部分声明式 JS 插件。插件可保存自身数据，不能读取其他文件、联网或读取剪贴板，复制需手动确认。";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Js,
    Wasm,
}

impl Runtime {
    fn root(self) -> PathBuf {
        data_dir().join(match self {
            Self::Js => "plugins",
            Self::Wasm => "wasm-plugins",
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Js => "JS",
            Self::Wasm => "WASM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Manual,
    Enabled,
    Disabled,
    Invalid,
}

impl State {
    fn available(self) -> bool {
        matches!(self, Self::Manual | Self::Enabled)
    }

    fn manageable(self) -> bool {
        matches!(self, Self::Enabled | Self::Disabled)
    }
}

fn plain_dir(path: &Path) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("无法检查插件状态 · {e}")),
        Ok(meta) => meta,
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("不能通过重解析点管理插件".into());
        }
    }
    if !meta.is_dir() || meta.is_symlink() {
        return Err("插件管理目录无效".into());
    }
    Ok(true)
}

fn check_dir(dir: &Path) -> Result<(), String> {
    if plain_dir(dir.parent().ok_or("插件路径无效")?)? && plain_dir(dir)? {
        Ok(())
    } else {
        Err("插件目录已变化，请刷新".into())
    }
}

fn register(dir: &Path) -> Result<(), String> {
    check_dir(dir)?;
    fs::create_dir(dir.join(MANAGED)).map_err(|e| format!("未能创建管理标记 · {e}"))
}

fn managed_state(dir: &Path) -> Result<State, String> {
    check_dir(dir)?;
    let marker = dir.join(MANAGED);
    if !plain_dir(&marker)? {
        Ok(State::Manual)
    } else if plain_dir(&marker.join(DISABLED))? {
        Ok(State::Disabled)
    } else {
        Ok(State::Enabled)
    }
}

#[derive(Debug, Clone)]
pub struct Plugin {
    item: Item,
    runtime: Runtime,
    dir: PathBuf,
    description: String,
    state: State,
}

impl Plugin {
    // 只增删我们自己的空标记目录。插件本体和独立数据目录一律保留。
    fn toggle(&self) -> Result<(), String> {
        if self.runtime != Runtime::Js
            || !self.state.manageable()
            || managed_state(&self.dir)? != self.state
        {
            return Err("插件状态已变化，请刷新".into());
        }
        let flag = self.dir.join(MANAGED).join(DISABLED);
        if self.state == State::Disabled {
            fs::remove_dir(flag)
        } else {
            fs::create_dir(flag)
        }
        .map_err(|e| format!("无法更改插件状态 · {e}"))
    }

    fn execute(&self, input: &str, action: Option<&str>) -> Result<Arc<Output>, String> {
        if !self.state.available()
            || (self.runtime == Runtime::Js && managed_state(&self.dir)? != self.state)
        {
            return Err("插件已停用或状态已变化，请刷新".into());
        }
        let view = match self.runtime {
            Runtime::Js => rtools_plugins::render(&self.dir, input, action)?,
            Runtime::Wasm => View {
                copy: Some(rtools_wasm::run(&self.dir, input)?),
                ..View::default()
            },
        };
        Output::new(view)
    }
}

fn discover() -> Vec<Plugin> {
    discover_in(&Runtime::Js.root(), &Runtime::Wasm.root())
}

fn discover_in(js_root: &Path, wasm_root: &Path) -> Vec<Plugin> {
    let js = rtools_plugins::discover(js_root)
        .into_iter()
        .map(|p| Plugin {
            item: Item {
                name: p.name,
                target: format!("plugin:{}", p.id),
            },
            runtime: Runtime::Js,
            state: managed_state(&p.dir).unwrap_or(State::Invalid),
            dir: p.dir,
            description: p.description,
        });
    let wasm = rtools_wasm::discover(wasm_root)
        .into_iter()
        .map(|p| Plugin {
            item: Item {
                name: p.name,
                target: format!("wasm:{}", p.id),
            },
            runtime: Runtime::Wasm,
            state: State::Manual,
            dir: p.dir,
            description: p.description,
        });
    let mut plugins: Vec<_> = js.chain(wasm).collect();
    plugins.sort_by(|a, b| {
        a.item
            .name
            .cmp(&b.item.name)
            .then(a.item.target.cmp(&b.item.target))
    });
    plugins
}

#[derive(Debug, Clone)]
pub enum Msg {
    Installed,
    Market,
    Refresh,
    Folder(Runtime),
    Filter(String),
    Compatible,
    More,
    Details(usize),
    Back,
    Install,
    Toggle(PathBuf),
    Open(String),
    Input(String),
    Run(Option<usize>),
    EditField(usize),
    Edit(text_editor::Action),
    CancelEdit,
    Copy,
    CopyImage,
    Copied(u64, Result<(), String>),
    Discovered(Result<Vec<Plugin>, String>),
    Listed(Result<Vec<Listing>, String>),
    InstalledResult(Result<(Vec<Plugin>, Option<String>), String>),
    FolderResult(Result<(), String>),
    Rendered(u64, Result<Arc<Output>, String>),
}

#[derive(Debug)]
pub struct Output {
    view: View,
    picture: Option<image::Handle>,
}

impl Output {
    // 只解码运行时生成的本地 PNG。尺寸和内存上限同时约束解码过程。
    fn new(view: View) -> Result<Arc<Self>, String> {
        let picture = if let Some(data) = &view.image {
            if data.len() > 128 * 1024 {
                return Err("插件图片超过 128 KiB".into());
            }
            let mut reader = ImageReader::with_format(Cursor::new(data), ImageFormat::Png);
            let mut limits = Limits::default();
            limits.max_image_width = Some(1024);
            limits.max_image_height = Some(1024);
            limits.max_alloc = Some(8 * 1024 * 1024);
            reader.limits(limits);
            let pixels = reader
                .decode()
                .map_err(|_| "插件图片无效或超过尺寸限制")?
                .into_rgba8();
            Some(image::Handle::from_rgba(
                pixels.width(),
                pixels.height(),
                pixels.into_raw(),
            ))
        } else {
            None
        };
        Ok(Arc::new(Self { view, picture }))
    }
}

#[derive(Default)]
enum Page {
    #[default]
    Local,
    Market,
    Details(usize),
    Runner(Plugin),
}

#[derive(Default)]
struct Runner {
    input: String,
    result: Option<Arc<Output>>,
    editing: Option<(usize, text_editor::Content)>,
    copying: bool,
    busy: bool,
    revision: u64,
}

impl Runner {
    // 用户编辑了输入或切换了插件时，不允许旧请求回填结果或复用旧的操作令牌。
    fn reset(&mut self, input: String) {
        self.input = input;
        self.result = None;
        self.editing = None;
        self.revision += 1;
    }

    fn row(&self, index: usize) -> Option<&rtools_plugins::Row> {
        self.result.as_ref()?.view.rows.get(index)
    }

    fn token(&self, index: usize) -> Result<String, String> {
        let row = self.row(index).ok_or("操作已失效")?;
        let action = row.action.as_ref().ok_or("该行没有操作")?;
        if !row.editable {
            return Ok(action.clone());
        }
        let (_, editor) = self
            .editing
            .as_ref()
            .filter(|(i, _)| *i == index)
            .ok_or("请先编辑此字段")?;
        rtools_plugins::with_input(action, &editor.text())
    }
}

impl Msg {
    pub fn changes_catalog(&self) -> bool {
        matches!(self, Self::Discovered(Ok(_)) | Self::InstalledResult(Ok(_)))
    }
}

pub struct Panel {
    local: Vec<Plugin>,
    market: Option<Vec<Listing>>,
    page: Page,
    filter: String,
    shown: usize,
    compatible: bool,
    listing: bool,
    refreshing: bool,
    toggling: Option<PathBuf>,
    installing: Option<String>,
    runner: Runner,
    message: Option<String>,
}

impl Default for Panel {
    fn default() -> Self {
        Self::with_plugins(discover())
    }
}

impl Panel {
    fn with_plugins(local: Vec<Plugin>) -> Self {
        Self {
            local,
            market: None,
            page: Page::Local,
            filter: String::new(),
            shown: BATCH_SIZE,
            compatible: true,
            listing: false,
            refreshing: false,
            toggling: None,
            installing: None,
            runner: Runner::default(),
            message: None,
        }
    }
}

/// 文件、网络和插件调用共用阻塞线程池，主窗口仍可随时响应输入和返回。
fn background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    next: impl Fn(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|_| "后台任务未完成，请重试".to_owned())?
        },
        next,
    )
}

impl Panel {
    pub fn loading_market(&self) -> bool {
        self.listing
    }

    pub fn market_counts(&self) -> Option<(usize, usize)> {
        let items = self.market.as_ref()?;
        let compatible = items.iter().filter(|p| p.download_url().is_some()).count();
        Some((items.len(), compatible))
    }

    pub fn market_open(&self) -> bool {
        matches!(self.page, Page::Market | Page::Details(_))
    }

    pub fn entries(&self) -> Vec<Item> {
        self.local
            .iter()
            .filter(|p| p.state.available())
            .map(|p| p.item.clone())
            .collect()
    }

    /// 标题栏固定当前插件，浏览列表和市场时则固定插件中心本身。
    pub fn active_item(&self) -> Option<&Item> {
        match &self.page {
            Page::Runner(plugin) => Some(&plugin.item),
            _ => None,
        }
    }

    pub fn open(&mut self, id: Option<&str>) -> Task<Msg> {
        self.filter.clear();
        self.shown = BATCH_SIZE;
        self.select(id)
    }

    fn select(&mut self, id: Option<&str>) -> Task<Msg> {
        self.runner.reset(String::new());
        self.message = None;
        if let Some(target) = id {
            let reason = match self.local.iter().find(|p| p.item.target == target) {
                Some(p) if self.toggling.as_ref() == Some(&p.dir) => "正在更改插件状态，请稍候。",
                Some(p) if p.state == State::Disabled => {
                    "这个插件已停用，可在「我的插件」中重新启用。"
                }
                Some(p) if p.state == State::Invalid => "插件管理标记异常，请检查目录后刷新。",
                Some(p) => {
                    self.page = Page::Runner(p.clone());
                    return operation::focus(INPUT);
                }
                None => "找不到这个插件，请检查插件目录后刷新。",
            };
            self.message = Some(reason.into());
        }
        self.page = Page::Local;
        operation::focus(SEARCH)
    }

    fn installed(&self, id: &str) -> bool {
        self.local_plugin(id).is_some()
    }

    fn local_plugin(&self, id: &str) -> Option<&Plugin> {
        self.local
            .iter()
            .find(|p| p.item.target.strip_prefix("plugin:") == Some(id))
    }

    fn listing(&self, index: usize) -> Option<&Listing> {
        self.market.as_ref()?.get(index)
    }

    fn can_install(&self, item: &Listing) -> bool {
        !self.listing
            && !self.refreshing
            && self.installing.is_none()
            && !self.installed(&item.id)
            && item.compatibility().is_ok()
            && item.download_url().is_some()
    }

    fn refresh(&mut self) -> Task<Msg> {
        self.message = None;
        match self.page {
            Page::Local if !self.refreshing && self.installing.is_none() => {
                self.refreshing = true;
                background(|| Ok(discover()), Msg::Discovered)
            }
            Page::Market if !self.listing => {
                self.listing = true;
                background(rtools_market::list, Msg::Listed)
            }
            _ => Task::none(),
        }
    }

    fn run(&mut self, row: Option<usize>) -> Task<Msg> {
        let Page::Runner(plugin) = &self.page else {
            return Task::none();
        };
        if self.runner.busy {
            return Task::none();
        }
        let token = if let Some(index) = row {
            match self.runner.token(index) {
                Ok(token) => Some(token),
                Err(error) => {
                    self.message = Some(error);
                    return Task::none();
                }
            }
        } else {
            None
        };

        let plugin = plugin.clone();
        let input = self.runner.input.clone();
        self.message = None;
        self.runner.busy = true;
        if row.is_none() {
            self.runner.result = None;
            self.runner.editing = None;
        }
        self.runner.revision += 1;
        let revision = self.runner.revision;
        background(
            move || plugin.execute(&input, token.as_deref()),
            move |result| Msg::Rendered(revision, result),
        )
    }

    fn copy(&mut self, picture: bool) -> Task<Msg> {
        let Some(result) = self.runner.result.clone() else {
            return Task::none();
        };
        if self.runner.copying || self.runner.busy || !matches!(self.page, Page::Runner(_)) {
            return Task::none();
        }
        if picture && (!result.view.image_copy_allowed || result.picture.is_none())
            || !picture && result.view.copy.is_none()
        {
            return Task::none();
        }
        self.runner.copying = true;
        let revision = self.runner.revision;
        background(
            move || {
                if picture {
                    rtools_clipboard::copy_png(
                        result.view.image.as_deref().ok_or("没有可复制的图片")?,
                    )
                } else {
                    rtools_clipboard::copy_text(
                        result.view.copy.as_deref().ok_or("没有可复制的内容")?,
                    )
                }
            },
            move |r| Msg::Copied(revision, r),
        )
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Installed => return self.open(None),
            Msg::Market => {
                self.page = Page::Market;
                self.filter.clear();
                self.shown = BATCH_SIZE;
                self.message = None;
                let focus = operation::focus(SEARCH);
                if self.market.is_none() && !self.listing {
                    return Task::batch([focus, self.refresh()]);
                }
                return focus;
            }
            Msg::Back => {
                if matches!(self.page, Page::Details(_)) {
                    self.page = Page::Market;
                    self.message = None;
                    return operation::focus(SEARCH);
                }
                return self.select(None);
            }
            Msg::Refresh => return self.refresh(),
            Msg::Folder(runtime) => {
                return background(
                    move || {
                        let root = runtime.root();
                        std::fs::create_dir_all(&root)
                            .map_err(|e| format!("无法创建插件目录 · {e}"))?;
                        rtools_catalog::open(&root.to_string_lossy())
                    },
                    Msg::FolderResult,
                );
            }
            Msg::FolderResult(result) => self.message = result.err(),
            Msg::Filter(value) => {
                self.filter = value;
                self.shown = BATCH_SIZE;
                return operation::snap_to(LIST, scrollable::RelativeOffset::START);
            }
            Msg::Compatible => {
                self.compatible = !self.compatible;
                self.shown = BATCH_SIZE;
                return operation::snap_to(LIST, scrollable::RelativeOffset::START);
            }
            Msg::More => self.shown += BATCH_SIZE,
            Msg::Details(index) if !self.listing && self.listing(index).is_some() => {
                self.page = Page::Details(index);
                self.message = None;
            }
            Msg::Details(_) => {}
            Msg::Install => {
                let Page::Details(index) = self.page else {
                    return Task::none();
                };
                let Some(item) = self.listing(index).filter(|i| self.can_install(i)).cloned()
                else {
                    return Task::none();
                };
                self.installing = Some(item.id.clone());
                self.message = None;
                return background(
                    move || {
                        let dir = rtools_market::install(&item, &Runtime::Js.root())?;
                        let warning = register(&dir).err();
                        Ok((discover(), warning))
                    },
                    Msg::InstalledResult,
                );
            }
            Msg::InstalledResult(result) => {
                let id = self.installing.take().unwrap_or_default();
                self.message = Some(match result {
                    Ok((plugins, warning)) => {
                        self.local = plugins;
                        if let Some(warning) = warning {
                            format!("已安装 {id}，但{warning}，请手动管理。")
                        } else if self.installed(&id) {
                            format!("已安装 {id}，可在「我的插件」或启动器中打开。")
                        } else {
                            format!("已保存 {id}，当前兼容模式无法加载此插件。")
                        }
                    }
                    Err(e) => format!("安装失败 · {e}"),
                });
            }
            Msg::Toggle(dir) => {
                if self.refreshing
                    || self.installing.is_some()
                    || self.runner.busy
                    || !matches!(self.page, Page::Local | Page::Details(_))
                {
                    return Task::none();
                }
                let Some(plugin) = self
                    .local
                    .iter()
                    .find(|p| p.dir == dir && p.state.manageable())
                    .cloned()
                else {
                    return Task::none();
                };
                self.toggling = Some(dir);
                self.refreshing = true;
                self.message = None;
                return background(
                    move || {
                        plugin.toggle()?;
                        Ok(discover())
                    },
                    Msg::Discovered,
                );
            }
            Msg::Discovered(result) => {
                self.refreshing = false;
                let changed = self.toggling.take();
                match result {
                    Ok(plugins) => {
                        self.local = plugins;
                        if let Some(dir) = changed {
                            self.message = Some(
                                match self.local.iter().find(|p| p.dir == dir).map(|p| p.state) {
                                    Some(State::Disabled) => {
                                        "已停用，插件和数据已保留，可随时重新启用。"
                                    }
                                    Some(State::Enabled) => "已重新启用，现在可从启动器打开。",
                                    _ => "插件目录已变化，请刷新。",
                                }
                                .into(),
                            );
                        }
                    }
                    Err(e) => self.message = Some(e),
                }
            }
            Msg::Listed(result) => {
                self.listing = false;
                match result {
                    Ok(items) => self.market = Some(items),
                    Err(e) if matches!(self.page, Page::Market) => {
                        self.message = Some(format!("获取市场目录失败 · {e}"))
                    }
                    Err(_) => {}
                }
            }
            Msg::Open(id) if matches!(self.page, Page::Details(_)) => return self.open(Some(&id)),
            Msg::Open(id) => return self.select(Some(&id)),
            Msg::Input(value) => {
                self.runner.reset(value);
                self.message = None;
            }
            Msg::Run(row) => return self.run(row),
            Msg::EditField(index) if !self.runner.busy => {
                if let Some(field) = self
                    .runner
                    .row(index)
                    .filter(|r| r.editable && r.action.is_some())
                {
                    self.runner.editing =
                        Some((index, text_editor::Content::with_text(&field.value)));
                    self.message = None;
                    return operation::focus(FIELD);
                }
            }
            Msg::EditField(_) => {}
            Msg::Edit(action) => {
                if let Some((_, editor)) = &mut self.runner.editing {
                    if matches!(&action, text_editor::Action::Edit(text_editor::Edit::Paste(value)) if value.len() > 32 * 1024)
                    {
                        self.message = Some("字段内容不能超过 32 KiB".into());
                        return Task::none();
                    }
                    editor.perform(action);
                }
            }
            Msg::CancelEdit => {
                self.runner.editing = None;
                self.message = None;
                return operation::focus(INPUT);
            }
            Msg::Rendered(revision, result) => {
                self.runner.busy = false;
                if revision == self.runner.revision {
                    match result {
                        Ok(output) => {
                            self.runner.result = Some(output);
                            self.runner.editing = None;
                        }
                        Err(e) => self.message = Some(format!("运行失败 · {e}")),
                    }
                }
            }
            Msg::Copy => return self.copy(false),
            Msg::CopyImage => return self.copy(true),
            Msg::Copied(revision, result) => {
                self.runner.copying = false;
                if revision == self.runner.revision {
                    self.message = Some(result.err().unwrap_or_else(|| "已复制到剪贴板".into()));
                }
            }
        }
        Task::none()
    }
}

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        let body = match &self.page {
            Page::Local => self.browser(false),
            Page::Market => self.browser(true),
            Page::Runner(plugin) => self.runner_view(plugin),
            Page::Details(index) => match self.listing(*index) {
                Some(item) => self.details(item),
                None => self.browser(true),
            },
        };
        let mut content = column![body].spacing(8).height(Fill);
        if let Some(message) = &self.message {
            content = content.push(
                container(text(short(message, 180)).size(12))
                    .width(Fill)
                    .padding([6, 10])
                    .style(card),
            );
        }
        content.width(Fill).into()
    }

    fn browser(&self, market: bool) -> Element<'_, Msg> {
        let keyword = self.filter.trim().to_lowercase();
        let placeholder = if market {
            "搜索名称、作者或描述"
        } else {
            "搜索本地插件"
        };
        let search = container(
            row![
                glyph("search", 15),
                text_input(placeholder, &self.filter)
                    .id(SEARCH)
                    .on_input(Msg::Filter)
                    .style(style::search)
                    .size(13)
                    .padding([6, 0]),
            ]
            .spacing(7)
            .align_y(Center),
        )
        .padding([1, 9])
        .width(214)
        .style(card);
        let busy = if market {
            self.listing
        } else {
            self.refreshing
        };
        // 主窗口侧栏已经区分市场和本地，工具栏只保留当前列表的筛选操作。
        let filter: Element<'_, Msg> = if market {
            let choice = |label, active| {
                button(text(label).size(14))
                    .padding([7, 14])
                    .style(selectable(active))
                    .on_press_maybe((!active).then_some(Msg::Compatible))
            };
            row![
                choice("通过预检", self.compatible),
                choice("全部插件", !self.compatible)
            ]
            .spacing(6)
            .into()
        } else {
            text(format!("已安装 {} 个插件", self.local.len()))
                .size(14)
                .style(secondary)
                .into()
        };
        let toolbar = row![
            filter,
            space::horizontal(),
            search,
            button(text(if busy { "刷新中" } else { "刷新" }).size(13))
                .style(style::soft)
                .padding([7, 10])
                .on_press_maybe(
                    (!busy && (market || self.installing.is_none())).then_some(Msg::Refresh)
                ),
        ]
        .spacing(6)
        .align_y(Center);
        let mut list = column![].spacing(2);
        let mut count = 0;
        // 市场可能包含几千个条目。搜索覆盖整个目录，只为当前批次创建控件。
        if market {
            for (index, item) in self.market.iter().flatten().enumerate() {
                let ok = item.download_url().is_some();
                if (self.compatible && !ok)
                    || !matches_query(
                        &keyword,
                        &[&item.name, &item.id, &item.author, &item.description],
                    )
                {
                    continue;
                }
                count += 1;
                if count > self.shown {
                    continue;
                }
                let status = if let Some(plugin) = self.local_plugin(&item.id) {
                    if plugin.state.available() {
                        "已安装"
                    } else {
                        "已停用"
                    }
                } else if self.installing.as_ref() == Some(&item.id) {
                    "安装中"
                } else if ok {
                    "查看详情"
                } else {
                    "不兼容"
                };
                let author = if item.author.is_empty() {
                    &item.id
                } else {
                    &item.author
                };
                list = list.push(entry(
                    &item.name,
                    &item.description,
                    author,
                    status,
                    Msg::Details(index),
                ));
            }
        } else {
            for p in &self.local {
                if !matches_query(&keyword, &[&p.item.name, &p.item.target, &p.description]) {
                    continue;
                }
                count += 1;
                if count > self.shown {
                    continue;
                }
                let status = match p.state {
                    State::Disabled => "已停用",
                    State::Invalid => "状态异常",
                    _ => "打开",
                };
                let mut item = row![entry(
                    &p.item.name,
                    &p.description,
                    p.runtime.label(),
                    status,
                    Msg::Open(p.item.target.clone()),
                )]
                .align_y(Center)
                .spacing(5);
                if p.state.manageable() {
                    let label = if p.state == State::Disabled {
                        "启用"
                    } else {
                        "停用"
                    };
                    item = item.push(
                        button(text(label).size(13))
                            .padding([6, 10])
                            .style(style::soft)
                            .on_press_maybe(
                                (!self.refreshing
                                    && self.installing.is_none()
                                    && !self.runner.busy)
                                    .then(|| Msg::Toggle(p.dir.clone())),
                            ),
                    );
                }
                list = list.push(item);
            }
        }
        if count > self.shown {
            list = list.push(
                container(pill("加载更多", Msg::More))
                    .center_x(Fill)
                    .padding(8),
            );
        }
        let body: Element<'_, Msg> = if count == 0 {
            self.empty(market)
        } else {
            scrollable(list.padding([0, 9]))
                .id(LIST)
                .height(Fill)
                .width(Fill)
                .into()
        };
        let footer = if market {
            row![
                text(format!("{count} 个结果   ·   来源  cdn.ztools.cn"))
                    .size(12)
                    .style(secondary),
                space::horizontal(),
                text("安装前请核对来源和权限").size(12).style(secondary),
            ]
        } else {
            row![
                text("每个插件使用独立目录，放入后点击刷新")
                    .size(12)
                    .style(secondary),
                space::horizontal(),
                folder(Runtime::Js),
                folder(Runtime::Wasm),
            ]
        }
        .spacing(6)
        .align_y(Center);
        column![toolbar, line(), body, line(), footer]
            .spacing(7)
            .height(Fill)
            .into()
    }

    fn empty(&self, market: bool) -> Element<'_, Msg> {
        let (title, hint, cta) = if market && self.listing {
            (
                "正在读取市场目录…",
                "只获取插件信息，安装前会再次确认。",
                None,
            )
        } else if market && self.market.is_none() {
            (
                "暂时无法连接插件市场",
                "请检查网络后重试。",
                Some(("重新加载", Msg::Refresh)),
            )
        } else if !market && self.local.is_empty() {
            (
                "还没有安装插件",
                "从市场选择兼容插件，或把本地插件放入下方对应目录。",
                Some(("浏览插件市场", Msg::Market)),
            )
        } else if market && self.compatible && self.filter.trim().is_empty() {
            (
                "没有通过预检的插件",
                "当前仅支持部分声明式 JS 插件。",
                Some(("显示全部插件", Msg::Compatible)),
            )
        } else if !self.filter.trim().is_empty() {
            (
                "没有找到匹配的插件",
                "试试其他关键词。",
                Some(("清空搜索", Msg::Filter(String::new()))),
            )
        } else {
            ("市场目录暂时为空", "稍后可刷新重试。", None)
        };
        let mut body = column![
            container(glyph(
                if self.filter.is_empty() {
                    "grid"
                } else {
                    "search"
                },
                26
            ))
            .padding(12)
            .style(card),
            text(title).size(17).font(BOLD),
            text(hint).size(13).style(secondary),
        ]
        .align_x(Center)
        .spacing(12);
        if let Some((label, msg)) = cta {
            body = body.push(action(label, msg));
        }
        container(body).center(Fill).into()
    }

    fn details<'a>(&'a self, item: &'a Listing) -> Element<'a, Msg> {
        let header = row![
            back("插件市场"),
            space::horizontal(),
            text("安装前请核对来源与权限").style(secondary).size(12)
        ]
        .align_y(Center);
        let identity = row![
            mark(&item.name),
            column![
                text(short(&item.name, 56)).font(BOLD).size(17),
                text(format!(
                    "{}    ·    {}    ·    {}",
                    item.id,
                    item.version,
                    if item.author.is_empty() {
                        "未提供作者"
                    } else {
                        &item.author
                    }
                ))
                .style(secondary)
                .size(12)
            ]
            .spacing(3)
        ]
        .align_y(Center)
        .spacing(12);
        let rights = if item.permissions.is_empty() {
            if item.compatibility().is_ok() {
                "无"
            } else {
                "未列出"
            }
            .to_owned()
        } else {
            item.permissions.join("、")
        };
        let mut facts = column![
            fact(
                "下载来源",
                item.download_url()
                    .unwrap_or("cdn.ztools.cn  ·  无兼容安装包")
            ),
            fact("声明权限", rights),
        ]
        .spacing(8);
        if let Some(size) = item.download_size() {
            facts = facts.push(fact(
                "安装包",
                format!(
                    "{} KB    ·    安装前复核目录并校验 SHA-256",
                    size.div_ceil(1024)
                ),
            ));
        }
        let mut body = column![
            identity,
            container(facts).style(card).width(Fill).padding(12),
            text(LIMITS).size(13),
        ]
        .spacing(12)
        .padding([0, 12]);
        if let Err(reason) = item.compatibility() {
            body = body.push(text(format!("不兼容 · {reason}")).size(13).font(BOLD));
        }
        body = body.push(text(&item.description).size(13).style(secondary));
        let control: Element<'_, Msg> = if let Some(plugin) = self.local_plugin(&item.id) {
            match plugin.state {
                State::Disabled => action("启用插件", Msg::Toggle(plugin.dir.clone())),
                State::Invalid => action("检查已安装插件", Msg::Installed),
                _ => action("打开插件", Msg::Open(plugin.item.target.clone())),
            }
        } else {
            let label = if self.installing.as_ref() == Some(&item.id) {
                "安装中…"
            } else if item.compatibility().is_err() {
                "暂不支持安装"
            } else {
                "确认安装"
            };
            button(text(label).size(13))
                .padding([7, 14])
                .style(style::primary)
                .on_press_maybe(self.can_install(item).then_some(Msg::Install))
                .into()
        };
        let footer = row![
            text("只安装你信任的插件，已有目录不会被覆盖。")
                .size(12)
                .style(secondary),
            space::horizontal(),
            pill("返回市场", Msg::Back),
            control
        ]
        .spacing(8)
        .align_y(Center);
        column![
            header,
            line(),
            scrollable(body).height(Fill).width(Fill),
            line(),
            footer
        ]
        .height(Fill)
        .spacing(9)
        .into()
    }

    fn runner_view<'a>(&'a self, plugin: &'a Plugin) -> Element<'a, Msg> {
        let header = row![
            back("我的插件"),
            text(short(&plugin.item.target, 58))
                .style(secondary)
                .size(12),
            space::horizontal(),
            style::key(plugin.runtime.label())
        ]
        .spacing(10)
        .align_y(Center);
        if !self.runner.busy
            && let Some((index, editor)) = &self.runner.editing
            && let Some(field) = self.runner.row(*index)
        {
            return column![
                header,
                line(),
                text(short(&field.title, 80)).size(14).font(BOLD),
                text_editor(editor)
                    .id(FIELD)
                    .size(14)
                    .height(Fill)
                    .padding(10)
                    .on_action(Msg::Edit),
                row![
                    text("可输入多行文字，上限 32 KiB。应用后将重新运行插件。")
                        .size(12)
                        .style(secondary),
                    space::horizontal(),
                    pill("取消", Msg::CancelEdit),
                    action("应用", Msg::Run(Some(*index)))
                ]
                .align_y(Center)
                .spacing(8),
            ]
            .spacing(10)
            .height(Fill)
            .into();
        }
        let run = (!self.runner.busy).then_some(Msg::Run(None));
        let query = row![
            container(
                text_input("输入内容，按 Enter 运行", &self.runner.input)
                    .id(INPUT)
                    .size(14)
                    .padding([8, 11])
                    .on_input(Msg::Input)
                    .on_submit_maybe(run.clone())
                    .style(style::search)
            )
            .width(Fill)
            .style(card),
            button(
                text(if self.runner.busy {
                    "运行中…"
                } else {
                    "运行"
                })
                .size(14)
            )
            .padding([9, 20])
            .style(style::primary)
            .on_press_maybe(run)
        ]
        .spacing(10)
        .align_y(Center);
        let mut output = column![].spacing(8).padding([0, 10]);
        if self.runner.busy {
            output = output.push(text("正在运行插件…").size(13).style(secondary));
        } else if let Some(result) = &self.runner.result {
            let view = &result.view;
            if !view.title.is_empty() {
                output = output.push(text(&view.title).font(BOLD).size(15));
            }
            if !view.notice.is_empty() {
                output = output.push(text(&view.notice).size(13).style(secondary));
            }
            if !view.text.is_empty() && view.copy.as_ref() != Some(&view.text) {
                output = output.push(text(&view.text).size(14));
            }
            if let Some(handle) = &result.picture {
                let mut preview = column![
                    image(handle.clone())
                        .filter_method(image::FilterMethod::Nearest)
                        .width(192)
                        .height(192)
                ]
                .align_x(Center)
                .spacing(5);
                if view.image_copy_allowed {
                    preview = preview.push(pill("复制图片", Msg::CopyImage));
                }
                output = output.push(container(preview).center_x(Fill));
            }
            if let Some(value) = &view.copy {
                let preview = if value.is_empty() {
                    "（空文本）"
                } else {
                    value.as_str()
                };
                output = output.push(
                    container(
                        column![
                            row![
                                text("输出内容").size(12).style(secondary),
                                space::horizontal(),
                                pill("复制结果", Msg::Copy)
                            ]
                            .align_y(Center),
                            text(preview).size(14)
                        ]
                        .spacing(4),
                    )
                    .width(Fill)
                    .padding([8, 12])
                    .style(card),
                );
            }
            for (index, result) in view.rows.iter().enumerate() {
                let mut row_text = column![text(&result.title).size(14)].spacing(2).width(Fill);
                if !result.subtitle.is_empty() {
                    row_text = row_text.push(text(&result.subtitle).size(12).style(secondary));
                }
                if result.action.is_some() {
                    let (label, msg) = if result.editable {
                        ("编辑", Msg::EditField(index))
                    } else {
                        ("", Msg::Run(Some(index)))
                    };
                    output = output.push(
                        button(
                            row![
                                row_text,
                                text(label).size(12).style(secondary),
                                glyph("next", 15)
                            ]
                            .spacing(5)
                            .align_y(Center),
                        )
                        .width(Fill)
                        .padding([7, 10])
                        .style(selectable(false))
                        .on_press(msg),
                    );
                } else {
                    output = output.push(container(row_text).padding([7, 10]));
                }
            }
            if view.title.is_empty()
                && view.text.is_empty()
                && view.copy.is_none()
                && result.picture.is_none()
                && view.rows.is_empty()
                && view.notice.is_empty()
            {
                output = output.push(text("运行完成，插件未返回内容。").size(13).style(secondary));
            }
        } else {
            output = output.push(text(&plugin.description).size(14)).push(
                text("仅在你点击运行或按回车后，插件才会收到输入内容。")
                    .size(13)
                    .style(secondary),
            );
        }
        let hint = match plugin.runtime {
            Runtime::Js => LIMITS,
            Runtime::Wasm => {
                "WASM 纯文本模式   ·   输入上限 64 KiB，每次运行使用独立实例，插件无法访问系统资源。"
            }
        };
        column![
            header,
            query,
            scrollable(output).height(Fill).width(Fill),
            line(),
            text(hint).size(12).style(secondary)
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }
}

fn matches_query(query: &str, fields: &[&str]) -> bool {
    query.is_empty() || fields.iter().any(|s| s.to_lowercase().contains(query))
}

// 只截断列表预览。完整的输入、操作令牌与待复制内容始终原样传递。
fn short(value: &str, width: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in value.trim().chars() {
        used += if c.is_ascii() { 1 } else { 2 };
        if used > width {
            out.push('…');
            break;
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    out
}

fn entry(name: &str, description: &str, by: &str, status: &str, msg: Msg) -> Element<'static, Msg> {
    let title = row![
        text(short(name, 34)).size(14).font(BOLD),
        text(short(by, 22)).size(12).style(secondary),
    ]
    .spacing(9)
    .align_y(Center);
    let mut details = column![title].spacing(3).width(Fill);
    if !description.is_empty() {
        details = details.push(text(short(description, 74)).size(12).style(secondary));
    }
    button(
        row![
            mark(name),
            details,
            text(status.to_owned())
                .size(13)
                .style(|theme| iced::widget::text::Style {
                    color: Some(style::palette(theme).subtle),
                }),
            glyph("next", 14)
        ]
        .spacing(11)
        .align_y(Center),
    )
    .padding([9, 10])
    .style(selectable(false))
    .on_press(msg)
    .width(Fill)
    .into()
}

fn mark(name: &str) -> Element<'static, Msg> {
    let letter = name
        .trim()
        .chars()
        .next()
        .unwrap_or('·')
        .to_ascii_uppercase();
    container(text(letter.to_string()).font(BOLD).size(17))
        .center(36)
        .style(|theme| {
            let mut bg = card(theme);
            bg.background = Some(
                iced::Color {
                    a: 0.12,
                    ..style::ACCENT
                }
                .into(),
            );
            bg.text_color = Some(if theme.extended_palette().is_dark {
                iced::color!(0xffad88)
            } else {
                iced::color!(0xae431b)
            });
            bg.border.width = 0.;
            bg
        })
        .into()
}

fn folder(runtime: Runtime) -> Element<'static, Msg> {
    button(
        row![
            glyph("folder", 15),
            text(format!("{} 目录", runtime.label())).size(12)
        ]
        .spacing(5)
        .align_y(Center),
    )
    .padding([6, 10])
    .style(style::soft)
    .on_press(Msg::Folder(runtime))
    .into()
}

fn back(label: &str) -> Element<'_, Msg> {
    button(
        row![glyph("back", 16), text(label).size(13)]
            .align_y(Center)
            .spacing(5),
    )
    .padding([6, 8])
    .style(style::soft)
    .on_press(Msg::Back)
    .into()
}

fn fact<'a>(label: &'a str, value: impl iced::widget::text::IntoFragment<'a>) -> Element<'a, Msg> {
    row![
        text(label).size(12).style(secondary).width(74),
        text(value).size(13).width(Fill)
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtools_plugins::Row;

    #[test]
    fn managed_plugin_disable_survives_refresh_and_preserves_files() {
        use std::time::{SystemTime, UNIX_EPOCH};

        // 使用独立的临时安装目录，绝不读取或修改真实用户配置。
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("rtools-plugins-{}-{nonce}", std::process::id()));
        let dir = root.join("demo");
        let manifest = dir.join("plugin.json");
        let entry = dir.join("main.js");
        let data = root.join("plugin-data");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(
            &manifest,
            r#"{"id":"demo","name":"Demo","entry":"main.js"}"#,
        )
        .unwrap();
        fs::write(&entry, "// demo").unwrap();
        fs::write(&data, "user data").unwrap();
        let scan = || Panel::with_plugins(discover_in(&root, &root.join("unused")));

        let manual = scan();
        assert_eq!(manual.local[0].state, State::Manual);
        assert!(manual.local[0].toggle().is_err());
        assert!(!dir.join(MANAGED).exists());

        register(&dir).unwrap();
        let enabled = scan();
        assert_eq!(enabled.entries()[0].target, "plugin:demo");
        enabled.local[0].toggle().unwrap();
        assert!(enabled.local[0].toggle().is_err());
        let mut disabled = scan();
        assert!(disabled.entries().is_empty());
        let _ = disabled.open(Some("plugin:demo"));
        assert!(disabled.active_item().is_none());
        assert!(disabled.message.as_deref().unwrap().contains("停用"));
        assert!(disabled.local[0].execute("", None).is_err());

        let extra = dir.join(MANAGED).join(DISABLED).join("unexpected");
        fs::create_dir(&extra).unwrap();
        assert!(disabled.local[0].toggle().is_err());
        assert!(extra.is_dir());
        fs::remove_dir(&extra).unwrap();
        disabled.local[0].toggle().unwrap();
        assert_eq!(scan().entries(), enabled.entries());
        assert_eq!(fs::read_to_string(&data).unwrap(), "user data");
        assert_eq!(fs::read_to_string(&entry).unwrap(), "// demo");

        fs::remove_file(&data).unwrap();
        fs::remove_file(&entry).unwrap();
        fs::remove_file(&manifest).unwrap();
        fs::remove_dir(dir.join(MANAGED)).unwrap();
        fs::remove_dir(&dir).unwrap();
        fs::remove_dir(&root).unwrap();
    }

    fn panel() -> Panel {
        let plugin = |runtime, target: &str| Plugin {
            item: Item {
                name: "测试插件".into(),
                target: target.into(),
            },
            dir: PathBuf::new(),
            runtime,
            description: String::new(),
            state: State::Manual,
        };
        Panel::with_plugins(vec![
            plugin(Runtime::Js, "plugin:demo"),
            plugin(Runtime::Wasm, "wasm:demo"),
        ])
    }

    #[test]
    fn launcher_targets_are_distinct_and_opening_never_executes() {
        let mut panel = panel();
        assert_eq!(panel.entries()[0].target, "plugin:demo");
        assert_eq!(panel.entries()[1].target, "wasm:demo");
        let _ = panel.open(Some("wasm:demo"));
        assert!(matches!(&panel.page, Page::Runner(p) if p.runtime == Runtime::Wasm));
        assert_eq!(panel.active_item(), Some(&panel.entries()[1]));
        let _ = panel.update(Msg::Input("hello".into()));
        assert!(!panel.runner.busy);
        assert!(!panel.listing);
        assert!(panel.runner.result.is_none());
        let _ = panel.open(Some("plugin:missing"));
        assert!(matches!(panel.page, Page::Local));
        assert!(panel.active_item().is_none());
        assert!(panel.message.is_some());
        assert!(panel.runner.input.is_empty());
    }

    #[test]
    fn bundled_wasm_produces_a_preview_without_touching_the_clipboard() {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("crates/wasm/examples/ascii-uppercase");
        let plugin = Plugin {
            item: Item {
                name: "大写".into(),
                target: "wasm:ascii-uppercase".into(),
            },
            runtime: Runtime::Wasm,
            dir,
            description: String::new(),
            state: State::Manual,
        };
        let output = plugin.execute("你好，RTools!", None).unwrap();
        let mut panel = Panel::with_plugins(vec![plugin]);
        let _ = panel.open(Some("wasm:ascii-uppercase"));
        let _ = panel.update(Msg::Rendered(panel.runner.revision, Ok(output)));
        assert_eq!(
            panel.runner.result.as_ref().unwrap().view.copy.as_deref(),
            Some("你好，RTOOLS!")
        );
        assert!(!panel.runner.copying);
        let _ = panel.view();
    }

    #[test]
    fn changed_input_discards_late_results_and_action_tokens() {
        let mut panel = panel();
        let _ = panel.open(Some("plugin:demo"));
        let previous = panel.runner.revision;
        let result = Output::new(View {
            rows: vec![Row {
                action: Some("opaque".into()),
                ..Row::default()
            }],
            copy: Some("old data".into()),
            ..View::default()
        })
        .unwrap();
        let _ = panel.update(Msg::Rendered(previous, Ok(result.clone())));
        assert_eq!(panel.runner.token(0).unwrap(), "opaque");
        let _ = panel.update(Msg::Input("new query".into()));
        let _ = panel.update(Msg::Rendered(previous, Ok(result)));
        let _ = panel.update(Msg::Copy);
        assert!(!panel.runner.copying);
        assert!(panel.runner.result.is_none());
        assert!(panel.runner.token(0).is_err());
    }

    #[test]
    fn form_edits_keep_original_query_and_can_be_cancelled() {
        let mut panel = panel();
        let _ = panel.open(Some("plugin:demo"));
        let _ = panel.update(Msg::Input("original".into()));
        panel.runner.result = Some(
            Output::new(View {
                rows: vec![Row {
                    action: Some("expired-session".into()),
                    editable: true,
                    value: "第一行\n第二行".into(),
                    subtitle: "第一行…".into(),
                    ..Row::default()
                }],
                ..View::default()
            })
            .unwrap(),
        );
        assert!(panel.runner.token(0).is_err());
        let _ = panel.update(Msg::EditField(0));
        let (_, field) = panel.runner.editing.as_ref().unwrap();
        assert_eq!(field.text().replace("\r\n", "\n"), "第一行\n第二行");
        // 会话过期时保留编辑内容，让用户选择继续编辑或取消。
        let _ = panel.update(Msg::Run(Some(0)));
        assert!(panel.message.is_some());
        assert!(panel.runner.editing.is_some());
        assert_eq!(panel.runner.input, "original");
        assert!(!panel.runner.busy);
        let _ = panel.update(Msg::CancelEdit);
        assert!(panel.runner.editing.is_none());
        assert!(panel.runner.result.is_some());
    }

    #[test]
    fn invalid_images_and_unapproved_copies_are_rejected() {
        for image in [vec![0; 12], vec![0; 128 * 1024 + 1]] {
            assert!(
                Output::new(View {
                    image: Some(image),
                    ..View::default()
                })
                .is_err()
            );
        }
        let mut panel = panel();
        let _ = panel.open(Some("plugin:demo"));
        panel.runner.result = Some(Arc::new(Output {
            view: View {
                image: Some(vec![]),
                image_copy_allowed: false,
                ..View::default()
            },
            picture: Some(image::Handle::from_rgba(1, 1, vec![0; 4])),
        }));
        let _ = panel.update(Msg::CopyImage);
        assert!(!panel.runner.copying);
    }

    #[test]
    fn browsing_offline_cannot_install_or_request_market() {
        let mut panel = panel();
        let _ = panel.open(None);
        let _ = panel.update(Msg::More);
        let _ = panel.update(Msg::Filter("demo".into()));
        let _ = panel.update(Msg::Details(0));
        let _ = panel.update(Msg::Install);
        assert!(matches!(panel.page, Page::Local));
        assert_eq!(panel.shown, BATCH_SIZE);
        assert!(panel.installing.is_none());
        assert!(!panel.listing);
    }
}
