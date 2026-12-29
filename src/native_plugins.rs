//! Offline plugin UI used when the legacy plugin runtime is not linked.

mod availability;
mod view;

use crate::task::blocking;
use availability::Availability;
use iced::{
    Task,
    widget::{operation, text_editor},
};
use rtools_i18n::{tr, trf};
use rtools_store::Item;
use rtools_wasm::Plugin;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const INPUT: &str = "wasm-input";
const FILTER: &str = "wasm-filter";
const SAMPLE: &str = "ascii-uppercase";
const LIMIT: usize = 64 * 1024;
const BATCH: usize = 40;

fn root() -> PathBuf {
    rtools_store::data_dir().join("wasm-plugins")
}

fn ensure_root(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| trf!("无法创建插件目录，{}", e))?;
    let meta = fs::symlink_metadata(path).map_err(|e| trf!("无法检查插件目录，{}", e))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(tr("插件目录不能是目录联接或重解析点").into());
        }
    }
    if !meta.is_dir() || meta.is_symlink() {
        return Err(tr("请选择普通的本地插件目录").into());
    }
    Ok(())
}

/// Only called after an explicit confirmation. Publish the manifest last and
/// never write into any pre-existing folder, including incomplete installations.
fn install_sample(path: &Path) -> Result<(), String> {
    ensure_root(path)?;
    let dir = path.join(SAMPLE);
    fs::create_dir(&dir).map_err(|err| {
        if err.kind() == io::ErrorKind::AlreadyExists {
            tr("示例目录已存在，请刷新列表或检查该目录，现有文件已保留").to_owned()
        } else {
            trf!("无法新建示例目录，{}", err)
        }
    })?;
    let files: [(&str, &[u8]); 2] = [
        (
            "plugin.wasm",
            include_bytes!("../crates/wasm/examples/ascii-uppercase/plugin.wasm"),
        ),
        (
            "plugin.json",
            include_bytes!("../crates/wasm/examples/ascii-uppercase/plugin.json"),
        ),
    ];
    let mut created = Vec::new();
    let mut write = || -> io::Result<()> {
        for (name, bytes) in files {
            let path = dir.join(name);
            let mut file = fs::File::create_new(&path)?;
            created.push(path);
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        Ok(())
    };
    if let Err(err) = write() {
        for file in created {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir(&dir);
        return Err(trf!("无法写入示例，{}", err));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub enum Msg {
    Filter(String),
    More,
    Select(Option<String>),
    Folder,
    FolderOpened(Result<(), String>),
    Confirm(bool),
    Refresh,
    Install,
    Catalog(Result<Vec<Plugin>, String>),
    Edit(text_editor::Action),
    Run,
    Completed(u64, Result<String, String>),
    Copy,
}

impl Msg {
    pub fn changes_catalog(&self) -> bool {
        matches!(self, Self::Catalog(Ok(_)))
    }
}

struct Installed {
    item: Item,
    dir: PathBuf,
    description: String,
    availability: Availability,
}

fn installed(plugins: Vec<Plugin>) -> Vec<Installed> {
    plugins
        .into_iter()
        .filter_map(|p| {
            let availability = Availability::read(&p.dir)?;
            Some(Installed {
                item: Item {
                    name: p.name,
                    target: format!("wasm:{}", p.id),
                },
                dir: p.dir,
                description: p.description,
                availability,
            })
        })
        .collect()
}

pub struct Panel {
    local: Vec<Installed>,
    active: Option<usize>,
    filter: String,
    shown: usize,
    input: text_editor::Content,
    output: Option<String>,
    notice: Option<String>,
    confirming: bool,
    refreshing: bool,
    running: bool,
    revision: u64,
}

impl Default for Panel {
    fn default() -> Self {
        Self::new(rtools_wasm::discover_installed(
            &rtools_store::data_dir().join("plugins"),
            &root(),
        ))
    }
}

impl Panel {
    fn new(plugins: Vec<Plugin>) -> Self {
        Self {
            local: installed(plugins),
            active: None,
            filter: String::new(),
            shown: BATCH,
            input: text_editor::Content::new(),
            output: None,
            notice: None,
            confirming: false,
            refreshing: false,
            running: false,
            revision: 0,
        }
    }

    pub fn entries(&self) -> Vec<Item> {
        self.local.iter().map(|entry| entry.item.clone()).collect()
    }

    fn current(&self) -> Option<&Installed> {
        self.active.and_then(|i| self.local.get(i))
    }

    pub fn active_item(&self) -> Option<&Item> {
        self.current().map(|p| &p.item)
    }

    pub fn open(&mut self, id: Option<&str>) -> Task<Msg> {
        self.filter.clear();
        self.shown = BATCH;
        self.select(id)
    }

    fn select(&mut self, id: Option<&str>) -> Task<Msg> {
        self.revision += 1;
        self.confirming = false;
        self.notice = None;
        self.input = text_editor::Content::new();
        self.output = None;
        self.active = id.and_then(|value| self.local.iter().position(|p| p.item.target == value));
        if self.active.is_some() {
            return operation::focus(INPUT);
        }
        if let Some(target) = id {
            self.notice = Some(if target.starts_with("wasm:") {
                tr("插件不存在、已停用或状态异常，请检查后刷新。").into()
            } else {
                tr("当前版本仅支持 WASM 文本插件。").into()
            });
        }
        operation::focus(FILTER)
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Filter(s) => {
                self.filter = s;
                self.shown = BATCH;
            }
            Msg::More => self.shown = self.shown.saturating_add(BATCH),
            Msg::Select(id) => return self.select(id.as_deref()),
            Msg::Folder => {
                return blocking(
                    || {
                        let path = root();
                        ensure_root(&path)?;
                        rtools_catalog::open(path.to_str().ok_or(tr("目录路径无法显示"))?)
                    },
                    Msg::FolderOpened,
                );
            }
            Msg::FolderOpened(result) => self.notice = result.err(),
            Msg::Confirm(yes) => {
                self.confirming = yes;
                self.notice = None;
            }
            Msg::Refresh | Msg::Install => {
                let install = matches!(msg, Msg::Install);
                if self.refreshing || (install && !self.confirming) {
                    return Task::none();
                }
                self.refreshing = true;
                self.confirming = false;
                self.notice = None;
                return blocking(
                    move || {
                        let path = root();
                        if install {
                            install_sample(&path)?;
                        } else {
                            ensure_root(&path)?;
                        }
                        fs::read_dir(&path).map_err(|e| trf!("无法读取插件目录，{}", e))?;
                        Ok(rtools_wasm::discover_installed(
                            &rtools_store::data_dir().join("plugins"),
                            &path,
                        ))
                    },
                    Msg::Catalog,
                );
            }
            Msg::Catalog(result) => {
                self.refreshing = false;
                match result {
                    Err(e) => self.notice = Some(e),
                    Ok(plugins) => {
                        // Resolve by target instead of keeping a list index across refreshes.
                        let id = self.active_item().map(|item| item.target.clone());
                        self.local = installed(plugins);
                        // A user can enter a plugin from a pinned shortcut while the
                        // list refresh is still in flight. Do not discard their edits.
                        if let Some(target) = &id
                            && let Some(index) =
                                self.local.iter().position(|p| &p.item.target == target)
                        {
                            self.active = Some(index);
                            return Task::none();
                        }
                        return self.select(id.as_deref());
                    }
                }
            }
            Msg::Edit(action) => {
                if action.is_edit() {
                    self.revision += 1;
                    self.notice = None;
                    self.output = None;
                }
                self.input.perform(action);
            }
            Msg::Run => {
                let Some(plugin) = self.current() else {
                    return Task::none();
                };
                if self.running {
                    return Task::none();
                }
                let dir = plugin.dir.clone();
                let availability = plugin.availability.clone();
                let input = self.input.text();
                if input.len() > LIMIT {
                    self.notice = Some(tr("输入超过 64 KiB，请缩短文本后再试。").into());
                    return Task::none();
                }
                self.revision += 1;
                let revision = self.revision;
                self.notice = None;
                self.output = None;
                self.running = true;
                return blocking(
                    move || availability.run(&dir, &input),
                    move |res| Msg::Completed(revision, res),
                );
            }
            Msg::Completed(revision, result) => {
                self.running = false;
                if revision == self.revision && self.current().is_some() {
                    match result {
                        Ok(output) => self.output = Some(output),
                        Err(e) => self.notice = Some(e),
                    }
                }
            }
            Msg::Copy => {
                if let Some(text) = self.output.as_deref().filter(|s| !s.is_empty()) {
                    self.notice = Some(match rtools_clipboard::copy_text(text) {
                        Ok(()) => tr("已复制全部结果").into(),
                        Err(e) => e,
                    });
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;
