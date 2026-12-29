//! The same list drives the visible tiles, keyboard navigation and command dispatch.
use rtools_search::{SearchKey, SearchQuery};
use rtools_store::{Item, State};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

pub const COLUMNS: usize = 9;
pub const PAGE: usize = COLUMNS * 3;
pub const MAX_PINS: usize = COLUMNS * 2;
pub const HOME_CAPACITY: usize = COLUMNS + MAX_PINS + COLUMNS;
pub const LIST: usize = 7;

/// 首页各组在搜索结果中的连续区间。绘制、键盘和拖放共用同一套下标。
pub struct HomeGroup {
    pub shelf: Shelf,
    pub total: usize,
    pub range: std::ops::Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Recent,
    Pinned,
    Apps,
    System,
    Tools,
    Plugins,
}

impl Shelf {
    pub const ALL: [Self; 6] = [
        Self::Recent,
        Self::Pinned,
        Self::Apps,
        Self::System,
        Self::Tools,
        Self::Plugins,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Recent => "最近使用",
            Self::Pinned => "已固定",
            Self::Apps => "本地应用",
            Self::System => "系统工具",
            Self::Tools => "内置工具",
            Self::Plugins => "我的插件",
        }
    }
}

pub fn tool_item(id: &str) -> Item {
    Item {
        name: rtools_builtin::get(id).map_or(id, |t| t.name).to_owned(),
        target: format!("tool:{id}"),
    }
}
pub fn file_item(path: PathBuf) -> Option<Item> {
    if !path.is_absolute() {
        return None;
    }
    let target = path.to_str()?.to_owned();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&target)
        .to_owned();
    Some(Item { name, target })
}
pub fn is_plugin(s: &str) -> bool {
    s.starts_with("plugin:") || s.starts_with("wasm:")
}
pub fn is_external(s: &str) -> bool {
    !s.starts_with("tool:") && !s.starts_with("copy:") && !is_plugin(s)
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub item: Item,
    key: SearchKey,
    pub category: Shelf,
}
impl Entry {
    fn new(item: Item, category: Shelf, aliases: &str) -> Self {
        Self {
            key: SearchKey::new(&item.name, aliases),
            item,
            category,
        }
    }
    pub fn apps(apps: Vec<rtools_catalog::App>, category: Shelf) -> Vec<Self> {
        apps.into_iter()
            .map(|app| {
                let alias = Path::new(&app.target)
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .unwrap_or("");
                let key = if cfg!(target_os = "macos") {
                    SearchKey::with_alternate_name(&app.name, alias)
                } else {
                    SearchKey::new(&app.name, alias)
                };
                Self {
                    key,
                    item: Item {
                        name: app.name,
                        target: app.target,
                    },
                    category,
                }
            })
            .collect()
    }
}
pub struct Library {
    pub apps: Vec<Entry>,
    system: Vec<Entry>,
    tools: Vec<Entry>,
    plugins: Vec<Entry>,
    commands: HashMap<String, Vec<String>>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            system: Entry::apps(rtools_catalog::system_apps(), Shelf::System),
            tools: rtools_builtin::TOOLS
                .iter()
                .map(|tool| Entry::new(tool_item(tool.id), Shelf::Tools, tool.keywords))
                .collect(),
            plugins: vec![],
            commands: HashMap::new(),
        }
    }
}
impl Library {
    pub fn update_plugins(&mut self, panel: &crate::plugins::Panel) {
        #[cfg(feature = "legacy-js")]
        {
            self.commands = panel.commands();
        }
        self.plugins = panel
            .entries()
            .into_iter()
            .map(|item| {
                let aliases = self
                    .commands
                    .get(&item.target)
                    .map(|cmds| format!("plugin 插件 utools {}", cmds.join(" ")));
                Entry::new(
                    item,
                    Shelf::Plugins,
                    aliases.as_deref().unwrap_or("plugin 插件"),
                )
            })
            .collect();
    }

    /// 只在完整命令或命令加空白分隔的文本时带入查询，不把无关搜索词送入插件。
    pub(super) fn matches_command(&self, target: &str, query: &str) -> bool {
        let input = query.trim();
        self.commands.get(target).is_some_and(|cmds| {
            cmds.iter().any(|cmd| {
                // 大小写变体的 UTF-8 字节数可能不同，按字符取出指令后再比较。
                let end = input
                    .char_indices()
                    .nth(cmd.chars().count())
                    .map_or(input.len(), |(offset, _)| offset);
                let (head, tail) = input.split_at(end);
                tail.chars().next().is_none_or(char::is_whitespace)
                    && (head.eq_ignore_ascii_case(cmd)
                        || ((!head.is_ascii() || !cmd.is_ascii())
                            && head.to_lowercase() == cmd.to_lowercase()))
            })
        })
    }

    pub fn category(&self, item: &Item) -> &'static str {
        if item.target.starts_with(super::links::PREFIX) {
            return "浏览器";
        }
        if item.target.starts_with("copy:") {
            return "复制结果";
        }
        self.all()
            .find(|entry| entry.item.target == item.target)
            .map_or("文件或目录", |entry| entry.category.title())
    }
    fn all(&self) -> impl Iterator<Item = &Entry> {
        self.tools
            .iter()
            .chain(&self.system)
            .chain(&self.apps)
            .chain(&self.plugins)
    }
    pub fn shelf(&self, state: &State, section: Shelf) -> Vec<Item> {
        let saved = match section {
            Shelf::Recent => &state.recent,
            Shelf::Pinned => &state.pins,
            s => {
                return self
                    .all()
                    .filter(|entry| entry.category == s)
                    .map(|entry| entry.item.clone())
                    .collect();
            }
        };
        // 旧版可能保存了英文名称。仅更新展示，保留固定顺序、启动路径和原始记录。
        #[cfg(target_os = "macos")]
        return saved
            .iter()
            .map(|item| {
                if item.target.ends_with(".app")
                    && let Some(app) = self.apps.iter().find(|app| app.item.target == item.target)
                {
                    return app.item.clone();
                }
                item.clone()
            })
            .collect();
        #[cfg(not(target_os = "macos"))]
        saved.clone()
    }
    pub fn home(&self, state: &State) -> [HomeGroup; 3] {
        let first = if state.recent.is_empty() {
            (Shelf::System, self.system.len())
        } else {
            (Shelf::Recent, state.recent.len())
        };
        let mut start = 0;
        [
            first,
            (Shelf::Pinned, state.pins.len()),
            (Shelf::Tools, self.tools.len()),
        ]
        .map(|(shelf, total)| {
            let limit = if shelf == Shelf::Pinned {
                MAX_PINS
            } else {
                COLUMNS
            };
            let range = start..start + total.min(limit);
            start = range.end;
            HomeGroup {
                shelf,
                total,
                range,
            }
        })
    }
    pub fn results(&self, state: &State, search: &str, section: Option<Shelf>) -> Vec<Item> {
        let search = search.trim();
        if search.is_empty() {
            return if let Some(s) = section {
                self.shelf(state, s)
            } else {
                self.home(state)
                    .into_iter()
                    .flat_map(|group| {
                        self.shelf(state, group.shelf)
                            .into_iter()
                            .take(group.range.len())
                    })
                    .collect()
            };
        }
        let mut result = Vec::new();
        let action = super::links::link(search).or_else(|| super::links::local(search));
        let direct = action.is_some();
        if let Some(action) = action {
            result.push(action);
        } else if search.len() <= 512
            && (search.starts_with('=')
                || search.contains(['+', '-', '*', '/', '^', '%', '(', '×', '÷']))
            && let Some(answer) = rtools_tools::calculate(search.trim_start_matches('=').trim())
        {
            result.push(Item {
                name: format!("= {answer}"),
                target: format!("copy:{answer}"),
            });
        }
        let mut seen = HashSet::new();
        if super::super_panel::translation::after_command(search).is_some() {
            let panel = tool_item("super-panel");
            seen.insert(panel.target.clone());
            result.push(panel);
        }
        // 命令参数只参与本次交互，固定项和最近记录仍只保存插件本身。
        for entry in &self.plugins {
            if self.matches_command(&entry.item.target, search) {
                seen.insert(entry.item.target.clone());
                result.push(entry.item.clone());
            }
        }
        // 网址和路径仍优先展示，允许用户另选同名文本指令。长文本仅匹配指令前缀。
        if direct || search.len() > 1024 {
            return result;
        }
        let query = SearchQuery::new(search);
        let mut ranked = Vec::new();
        let mut push = |item: &Item, key: &SearchKey| {
            if !seen.insert(item.target.clone()) {
                return;
            }
            if let Some(score) = query.score(key) {
                let bonus = state
                    .recent
                    .iter()
                    .position(|i| i.target == item.target)
                    .map_or(0, |i| 100 - i.min(100)) as i64;
                ranked.push((
                    score + bonus + if state.is_pinned(&item.target) { 72 } else { 0 },
                    item.clone(),
                ));
            }
        };
        for e in self.all() {
            push(&e.item, &e.key);
        }
        for item in state.pins.iter().chain(&state.recent) {
            if is_plugin(&item.target) {
                continue;
            }
            push(item, &SearchKey::new(&item.name, ""));
        }
        ranked.sort_by_key(|v| std::cmp::Reverse(v.0));
        // A Store shortcut and the corresponding Windows utility frequently
        // have the same name. Keep the most relevant one, retaining distinct
        // native tools, installed plugins and user-pinned targets.
        let mut titles = HashSet::new();
        result.extend(
            ranked
                .into_iter()
                .map(|(_, item)| item)
                .filter(|item| {
                    !is_external(&item.target)
                        || titles.insert(item.name.to_lowercase())
                        || state.is_pinned(&item.target)
                })
                .take(150),
        );
        result
    }
}

pub fn add_files(items: &mut Vec<Item>, files: Vec<PathBuf>) {
    for item in files.into_iter().filter_map(file_item) {
        if !items.iter().any(|i| i.target == item.target) {
            items.push(item);
        }
    }
}

/// In a short row retain the requested column if possible and clamp it otherwise.
pub fn step(lengths: &[usize], current: usize, direction: i32) -> usize {
    let total: usize = lengths.iter().sum();
    if total == 0 {
        return 0;
    }
    let mut offset = 0;
    for (row, &len) in lengths.iter().enumerate() {
        if current < offset + len {
            for delta in 1..=lengths.len() {
                let next = (row as i32 + direction * delta as i32).rem_euclid(lengths.len() as i32)
                    as usize;
                if lengths[next] > 0 {
                    return lengths[..next].iter().sum::<usize>()
                        + (current - offset).min(lengths[next] - 1);
                }
            }
        }
        offset += len;
    }
    0
}

#[cfg(test)]
mod tests;
