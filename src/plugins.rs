//! 插件中心。加载目录、查看详情和编辑输入都不会执行插件。

mod capabilities;
mod catalog;
mod execution;
mod importing;
mod inputs;
mod management;
mod smoke;
mod update;
mod upgrades;
mod view;
pub(crate) mod webview;

use ::image::{ImageFormat, ImageReader, Limits};
use catalog::{Plugin, State, discover};
use iced::{
    Task,
    widget::{image, operation, text_editor},
};
pub(crate) use importing::write_example;
use rtools_i18n::tr;
use rtools_market::{Listing, Runtime};
use rtools_plugins::View;
use rtools_store::Item;
use std::{io::Cursor, path::PathBuf, sync::Arc};

const SEARCH: &str = "plugin-search";
const INPUT: &str = "plugin-input";
const FIELD: &str = "plugin-field";
const LIST: &str = "plugin-list";
const BATCH_SIZE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Feed {
    #[default]
    All,
    Featured,
    Latest,
    Updates,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Feed(Feed),
    Category(String),
    Publish,
    ImportGuide,
    PreviewExample,
    ImportUtools,
    PreviewImport(PathBuf),
    Previewed(u64, Result<Option<Arc<importing::Import>>, String>),
    ConfirmImport,
    CancelImport,
    Imported(Result<(Vec<Plugin>, String), String>),
    AutoUpdate(bool),
    Scheduled,
    Available(Result<Vec<Listing>, String>),
    CheckUpdates,
    Checked(Result<upgrades::Report, String>),
    ShowUpdate(PathBuf),
    Remove(PathBuf),
    CancelRemove,
    ConfirmRemove,
    Removed(Result<(Vec<Plugin>, String), String>),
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
    Access(capabilities::Access),
    Run(Option<usize>),
    EditField(usize),
    Edit(text_editor::Action),
    CancelEdit,
    Copy,
    CopyImage,
    Copied(u64, Result<(), String>),
    Discovered(Result<Vec<Plugin>, String>),
    Listed(Result<(Vec<Listing>, bool), String>),
    InstalledResult(Result<(Vec<Plugin>, String), String>),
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
                return Err(tr("插件图片超过 128 KiB").into());
            }
            let mut reader = ImageReader::with_format(Cursor::new(data), ImageFormat::Png);
            let mut limits = Limits::default();
            limits.max_image_width = Some(1024);
            limits.max_image_height = Some(1024);
            limits.max_alloc = Some(8 * 1024 * 1024);
            reader.limits(limits);
            let pixels = reader
                .decode()
                .map_err(|_| tr("插件图片无效或超过尺寸限制"))?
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
    ImportGuide,
    Market,
    Details(usize),
    Runner(Box<Plugin>),
}

#[derive(Default)]
struct Runner {
    input: String,
    result: Option<Arc<Output>>,
    editing: Option<(usize, text_editor::Content)>,
    copying: bool,
    busy: bool,
    revision: u64,
    grant: capabilities::Grant,
    dismissed: bool,
}

impl Runner {
    // 用户编辑了输入或切换了插件时，不允许旧请求回填结果或复用旧的操作令牌。
    fn reset(&mut self, input: String) {
        self.busy = false;
        self.grant.confirming = false;
        self.grant.install = None;
        self.dismissed = false;
        self.input = input;
        self.result = None;
        self.editing = None;
        self.revision += 1;
    }

    fn row(&self, index: usize) -> Option<&rtools_plugins::Row> {
        self.result.as_ref()?.view.rows.get(index)
    }

    fn token(&self, index: usize) -> Result<String, String> {
        let row = self.row(index).ok_or_else(|| tr("操作已失效"))?;
        let action = row.action.as_ref().ok_or_else(|| tr("该行没有操作"))?;
        if !row.editable {
            return Ok(action.clone());
        }
        let (_, editor) = self
            .editing
            .as_ref()
            .filter(|(i, _)| *i == index)
            .ok_or_else(|| tr("请先编辑此字段"))?;
        rtools_plugins::with_input(action, &editor.text())
    }
}

impl Msg {
    pub fn changes_catalog(&self) -> bool {
        matches!(
            self,
            Self::Discovered(Ok(_))
                | Self::InstalledResult(Ok(_))
                | Self::Removed(Ok(_))
                | Self::Imported(Ok(_))
                | Self::Checked(Ok(_))
        )
    }
}

pub struct Panel {
    local: Vec<Plugin>,
    category: String,
    feed: Feed,
    offline: bool,
    importing: Option<Arc<importing::Import>>,
    previewing: bool,
    removing: Option<PathBuf>,
    report: Option<String>,
    pub(crate) auto_update: bool,
    pub(crate) file_menu: Vec<String>,
    updating: Vec<PathBuf>,
    checking: bool,
    pending_details: Option<PathBuf>,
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
        let error = catalog::recover().err();
        let mut panel = Self::with_plugins(discover());
        panel.report = error;
        panel
    }
}

impl Panel {
    fn with_plugins(local: Vec<Plugin>) -> Self {
        Self {
            local,
            category: String::new(),
            feed: Feed::All,
            offline: false,
            report: None,
            auto_update: false,
            file_menu: Vec::new(),
            updating: Vec::new(),
            checking: false,
            importing: None,
            previewing: false,
            removing: None,
            pending_details: None,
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

impl Panel {
    pub fn market_open(&self) -> bool {
        matches!(self.page, Page::Market | Page::Details(_))
    }

    pub(crate) fn commands(&self) -> std::collections::HashMap<String, Vec<String>> {
        self.local
            .iter()
            .filter(|p| p.state.available() && !p.commands.is_empty())
            .map(|p| (p.item.target.clone(), p.commands.clone()))
            .collect()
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
        self.importing = None;
        self.removing = None;
        self.pending_details = None;
        self.runner.leave();
        self.message = None;
        if let Some(target) = id {
            let reason = match self.local.iter().find(|p| p.item.target == target) {
                Some(p) if !self.can_open(p) => tr("正在更改插件，请稍候。"),
                Some(p) if p.state == State::Disabled => {
                    tr("这个插件已停用，可在「我的插件」中重新启用。")
                }
                Some(p) if p.state == State::Invalid => tr("插件管理标记异常，请检查目录后刷新。"),
                Some(p) => {
                    self.page = Page::Runner(Box::new(p.clone()));
                    return operation::focus(INPUT);
                }
                None => tr("找不到这个插件，请检查插件目录后刷新。"),
            };
            self.message = Some(reason.into());
        }
        self.page = Page::Local;
        operation::focus(SEARCH)
    }

    fn local_plugin(&self, item: &Listing) -> Option<&Plugin> {
        self.local.iter().find(|p| {
            p.runtime == item.runtime
                && p.item
                    .target
                    .split_once(':')
                    .is_some_and(|(_, id)| id == item.id)
        })
    }

    // 读取目录不影响启动器。仅拦截可能被本次操作替换的插件。
    fn can_open(&self, plugin: &Plugin) -> bool {
        self.toggling.as_ref() != Some(&plugin.dir)
            && !self.updating.contains(&plugin.dir)
            && plugin
                .receipt
                .as_ref()
                .is_none_or(|r| !self.refreshing && self.installing.as_ref() != Some(&r.id))
    }

    fn busy(&self) -> bool {
        self.listing || self.local_busy()
    }

    // 在线目录查询不会改写本地文件或插件列表，离线导入无需等它返回。
    fn local_busy(&self) -> bool {
        self.previewing
            || self.refreshing
            || self.installing.is_some()
            || self.runner.busy
            || self.checking
    }

    fn update_available(&self, item: &Listing) -> bool {
        self.local_plugin(item)
            .and_then(|p| p.receipt.as_ref())
            .is_some_and(|r| item.updates(r))
    }

    fn permission_change(&self, item: &Listing) -> bool {
        self.local_plugin(item)
            .and_then(|p| p.receipt.as_ref())
            .is_some_and(|r| item.requests_more(r))
    }

    fn listing(&self, index: usize) -> Option<&Listing> {
        self.market.as_ref()?.get(index)
    }

    fn can_install(&self, item: &Listing) -> bool {
        !self.busy()
            && (self.local_plugin(item).is_none() || self.update_available(item))
            && item.compatibility().is_ok()
            && item.download_url().is_some()
    }
}

#[cfg(test)]
mod tests;
