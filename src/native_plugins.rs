//! Offline plugin UI used when the legacy plugin runtime is not linked.
use crate::style::{self, BOLD, action, glyph, line, pill, secondary};
use iced::{
    Center, Element, Fill, Task,
    widget::{
        Space, button, column, container, operation, row, scrollable, text, text_editor, text_input,
    },
};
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
    fs::create_dir_all(path).map_err(|e| format!("无法创建插件目录，{e}"))?;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("无法检查插件目录，{e}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("插件目录不能是目录联接或重解析点".into());
        }
    }
    if !meta.is_dir() || meta.is_symlink() {
        return Err("请选择普通的本地插件目录".into());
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
            "示例目录已存在，请刷新列表或检查该目录，现有文件已保留".to_owned()
        } else {
            format!("无法新建示例目录，{err}")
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
        return Err(format!("无法写入示例，{err}"));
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
}

fn installed(plugins: Vec<Plugin>) -> Vec<Installed> {
    plugins
        .into_iter()
        .map(|p| Installed {
            item: Item {
                name: p.name,
                target: format!("wasm:{}", p.id),
            },
            dir: p.dir,
            description: p.description,
        })
        .collect()
}

fn worker<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    done: impl Fn(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|_| "后台任务中断，请重试".to_owned())?
        },
        done,
    )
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
        Self::new(rtools_wasm::discover(&root()))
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
                "未找到此插件，请检查目录后刷新。".into()
            } else {
                "当前版本仅支持 WASM 文本插件。".into()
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
                return worker(
                    || {
                        let path = root();
                        ensure_root(&path)?;
                        rtools_catalog::open(path.to_str().ok_or("目录路径无法显示")?)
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
                return worker(
                    move || {
                        let path = root();
                        if install {
                            install_sample(&path)?;
                        } else {
                            ensure_root(&path)?;
                        }
                        fs::read_dir(&path).map_err(|e| format!("无法读取插件目录，{e}"))?;
                        Ok(rtools_wasm::discover(&path))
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
                let input = self.input.text();
                if input.len() > LIMIT {
                    self.notice = Some("输入超过 64 KiB，请缩短文本后再试。".into());
                    return Task::none();
                }
                self.revision += 1;
                let revision = self.revision;
                self.notice = None;
                self.output = None;
                self.running = true;
                return worker(
                    move || rtools_wasm::run(&dir, &input),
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
                        Ok(()) => "已复制全部结果".into(),
                        Err(e) => e,
                    });
                }
            }
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let body = if let Some(plugin) = self.current() {
            self.runner(plugin)
        } else {
            self.catalog()
        };
        let mut page = column![body].spacing(8).height(Fill);
        if let Some(msg) = &self.notice {
            page = page.push(text(short(msg, 74)).size(13).style(secondary));
        }
        page.into()
    }

    fn catalog(&self) -> Element<'_, Msg> {
        let query = self.filter.trim().to_lowercase();
        let mut matches = self
            .local
            .iter()
            .filter(|p| {
                query.is_empty()
                    || p.item.name.to_lowercase().contains(&query)
                    || p.description.to_lowercase().contains(&query)
                    || p.item.target.contains(&query)
            })
            .peekable();
        let first = matches
            .peek()
            .map(|p| Msg::Select(Some(p.item.target.clone())));
        let top = row![
            text(format!("本地插件  {}", self.local.len()))
                .size(15)
                .font(BOLD),
            Space::new().width(Fill),
            text_input("搜索名称或描述", &self.filter)
                .id(FILTER)
                .on_input(Msg::Filter)
                .on_submit_maybe(first.clone())
                .style(style::search)
                .padding(7)
                .size(14)
                .width(206),
            pill("打开目录", Msg::Folder),
            button(
                text(if self.refreshing {
                    "刷新中…"
                } else {
                    "刷新"
                })
                .size(13)
            )
            .on_press_maybe((!self.refreshing).then_some(Msg::Refresh))
            .style(style::soft)
            .padding(6),
        ]
        .align_y(Center)
        .spacing(8);
        let mut list = column![].spacing(3);
        for p in matches.by_ref().take(self.shown) {
            let label = if p.description.is_empty() {
                &p.item.target
            } else {
                &p.description
            };
            let info = column![
                text(short(&p.item.name, 35)).font(BOLD).size(14),
                text(short(label, 42)).size(12).style(secondary)
            ]
            .spacing(4)
            .width(Fill);
            list = list.push(
                button(
                    row![glyph("grid", 23), info, glyph("next", 16)]
                        .spacing(13)
                        .align_y(Center),
                )
                .width(Fill)
                .style(style::soft)
                .padding([10, 12])
                .on_press(Msg::Select(Some(p.item.target.clone()))),
            );
        }
        if matches.next().is_some() {
            list = list.push(pill("加载更多", Msg::More));
        }
        let main: Element<Msg> = if first.is_none() {
            let empty = self.local.is_empty();
            container(
                column![
                    glyph("grid", 36),
                    text(if empty {
                        "添加第一个 WASM 插件"
                    } else {
                        "未找到匹配的插件"
                    })
                    .font(BOLD)
                    .size(18),
                    text(if empty {
                        "将含有 plugin.json 和 plugin.wasm 的文件夹放入插件目录，再点击刷新。"
                    } else {
                        "可搜索插件名称、标识或描述。"
                    })
                    .size(13)
                    .style(secondary)
                ]
                .spacing(12)
                .align_x(Center),
            )
            .center(Fill)
            .into()
        } else {
            scrollable(list).height(Fill).into()
        };
        let sample = self
            .local
            .iter()
            .any(|p| p.item.target == "wasm:ascii-uppercase");
        let bottom: Element<Msg> = if self.confirming {
            row![
                text("在本机插件目录添加「英文转大写」示例？已存在的文件不会被覆盖。").size(13),
                Space::new().width(Fill),
                pill("取消", Msg::Confirm(false)),
                action("确认添加", Msg::Install)
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        } else {
            let mut bar = row![
                text("WASM  ·  仅处理手动输入的文本，无法访问网络和文件。")
                    .size(12)
                    .style(secondary),
                Space::new().width(Fill),
            ]
            .align_y(Center);
            if !sample && !self.refreshing {
                bar = bar.push(action("添加内置示例", Msg::Confirm(true)));
            }
            bar.into()
        };
        column![top, line(), main, line(), bottom]
            .spacing(10)
            .height(Fill)
            .into()
    }

    fn runner<'a>(&'a self, plugin: &'a Installed) -> Element<'a, Msg> {
        let top = row![
            pill("全部插件", Msg::Select(None)),
            Space::new().width(Fill),
            text(short(&plugin.description, 38))
                .size(12)
                .style(secondary)
        ]
        .align_y(Center);
        let editor = text_editor(&self.input)
            .id(INPUT)
            .on_action(Msg::Edit)
            .size(15)
            .placeholder("输入要处理的文本…")
            .height(126)
            .padding(10);
        let mut actions = row![
            button(
                text(if self.running {
                    "运行中…"
                } else {
                    "运行"
                })
                .size(13)
            )
            .padding([7, 18])
            .on_press_maybe((!self.running).then_some(Msg::Run))
            .style(style::primary),
            text("输入上限 64 KiB").size(12).style(secondary),
            Space::new().width(Fill)
        ]
        .spacing(12)
        .align_y(Center);
        if self.output.as_ref().is_some_and(|s| !s.is_empty()) {
            actions = actions.push(pill("复制全部结果", Msg::Copy));
        }
        let result: Element<Msg> = match self.output.as_deref() {
            None => text("运行结果将在这里显示")
                .size(14)
                .style(secondary)
                .into(),
            Some("") => text("插件返回了空文本").size(14).style(secondary).into(),
            Some(value) => scrollable(text(short(value, 8192)).size(14).width(Fill))
                .height(Fill)
                .into(),
        };
        column![
            top,
            editor,
            actions,
            container(result)
                .padding(12)
                .width(Fill)
                .height(Fill)
                .style(style::card)
        ]
        .spacing(10)
        .height(Fill)
        .into()
    }
}

fn short(value: &str, max: usize) -> String {
    if let Some((i, _)) = value.char_indices().nth(max) {
        format!("{}…", &value[..i])
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_is_optional_and_never_overwrites_an_existing_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(rtools_wasm::discover(dir.path()).is_empty());
        let plugin = dir.path().join(SAMPLE);
        fs::create_dir(&plugin).unwrap();
        let existing = plugin.join("plugin.json");
        fs::write(&existing, b"existing").unwrap();
        assert!(install_sample(dir.path()).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"existing");
        assert!(!plugin.join("plugin.wasm").exists());
    }

    #[test]
    fn installed_sample_can_be_opened_from_pins_and_executed_offline() {
        let dir = tempfile::tempdir().unwrap();
        install_sample(dir.path()).unwrap();
        let plugins = rtools_wasm::discover(dir.path());
        assert_eq!(plugins.len(), 1);
        let mut panel = Panel::new(vec![]);
        let catalog = Msg::Catalog(Ok(plugins));
        assert!(catalog.changes_catalog());
        let _ = panel.update(catalog);
        let entries = panel.entries();
        assert_eq!(entries[0].target, "wasm:ascii-uppercase");
        let _ = panel.open(Some(&entries[0].target));
        assert_eq!(panel.active_item(), entries.first());
        assert_eq!(
            rtools_wasm::run(&panel.current().unwrap().dir, "aБ你好！").unwrap(),
            "AБ你好！"
        );
        assert!(panel.output.is_none());
        let _ = panel.open(Some("wasm:missing"));
        assert!(panel.active_item().is_none());
        assert!(panel.notice.is_some());
    }

    #[test]
    fn refreshing_catalog_preserves_user_text_and_remaps_selection() {
        let dir = tempfile::tempdir().unwrap();
        install_sample(dir.path()).unwrap();
        let mut plugins = rtools_wasm::discover(dir.path());
        let mut panel = Panel::new(plugins.clone());
        let _ = panel.open(Some("wasm:ascii-uppercase"));
        panel.input = text_editor::Content::with_text("中文\ninput");
        let mut other = plugins[0].clone();
        other.id = "a".to_owned();
        plugins.insert(0, other);
        let _ = panel.update(Msg::Catalog(Ok(plugins)));
        assert_eq!(panel.active_item().unwrap().target, "wasm:ascii-uppercase");
        assert_eq!(panel.input.text(), "中文\ninput");
    }

    #[test]
    fn installation_requires_confirmation_and_running_checks_the_byte_limit() {
        let dir = tempfile::tempdir().unwrap();
        install_sample(dir.path()).unwrap();
        let mut panel = Panel::new(rtools_wasm::discover(dir.path()));
        let _ = panel.update(Msg::Confirm(true));
        let _ = panel.update(Msg::Confirm(false));
        let _ = panel.update(Msg::Install);
        assert!(!panel.refreshing);
        let _ = panel.open(Some("wasm:ascii-uppercase"));
        panel.input = text_editor::Content::with_text(&"文".repeat(LIMIT / 3 + 1));
        let _ = panel.update(Msg::Run);
        assert!(!panel.running);
        assert!(panel.notice.unwrap().contains("64 KiB"));
    }

    #[test]
    fn a_late_response_cannot_replace_a_new_session() {
        let dir = tempfile::tempdir().unwrap();
        install_sample(dir.path()).unwrap();
        let mut panel = Panel::new(rtools_wasm::discover(dir.path()));
        let _ = panel.open(Some("wasm:ascii-uppercase"));
        let ticket = panel.revision;
        let _ = panel.open(None);
        let _ = panel.update(Msg::Completed(ticket, Ok("stale".into())));
        assert!(panel.output.is_none());
        assert!(panel.active_item().is_none());
    }
}
