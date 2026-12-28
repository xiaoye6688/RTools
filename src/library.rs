//! The same list drives the visible tiles, keyboard navigation and command dispatch.
use rtools_search::{SearchKey, SearchQuery};
use rtools_store::{Item, State};
use std::{
    collections::HashSet,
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
        }
    }
}
impl Library {
    pub fn update_plugins(&mut self, plugins: Vec<Item>) {
        self.plugins = plugins
            .into_iter()
            .map(|item| Entry::new(item, Shelf::Plugins, "plugin 插件"))
            .collect()
    }
    pub fn category(&self, item: &Item) -> &'static str {
        if item.target.starts_with(crate::links::PREFIX) {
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
        if let Some(action) = crate::links::link(search).or_else(|| crate::links::local(search)) {
            return vec![action];
        }
        // Avoid unbounded normalization on pasted documents.
        if search.len() > 1024 {
            return result;
        }
        if search.len() <= 512
            && (search.starts_with('=')
                || search.contains(['+', '-', '*', '/', '^', '%', '(', '×', '÷']))
            && let Some(answer) = rtools_tools::calculate(search.trim_start_matches('=').trim())
        {
            result.push(Item {
                name: format!("= {answer}"),
                target: format!("copy:{answer}"),
            });
        }
        let query = SearchQuery::new(search);
        let mut seen = HashSet::new();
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
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn localized_app_keeps_filename_and_pinyin_search_and_refreshes_saved_labels() {
        let mut state = State::default();
        let old = Item {
            name: "WeChat".into(),
            target: "/Applications/WeChat.app".into(),
        };
        state.toggle_pin(old.clone());
        state.record(old.clone());
        let mut library = Library::default();
        assert_eq!(
            library.shelf(&state, Shelf::Pinned),
            std::slice::from_ref(&old)
        );
        library.apps = Entry::apps(
            vec![rtools_catalog::App {
                name: "微信".into(),
                target: old.target.clone(),
            }],
            Shelf::Apps,
        );
        let current = Item {
            name: "微信".into(),
            target: old.target.clone(),
        };
        for q in ["微信", "we", "WeChat", "weixin", "wx"] {
            let results = library.results(&state, q, None);
            let mut matched = results.iter().filter(|i| i.target == old.target);
            assert_eq!(matched.next(), Some(&current), "{q}");
            assert!(matched.next().is_none());
        }
        for shelf in [Shelf::Recent, Shelf::Pinned, Shelf::Apps] {
            assert_eq!(library.shelf(&state, shelf), std::slice::from_ref(&current));
        }
        assert_eq!(state.pins[0], old);
        assert_eq!(state.recent[0], old);
    }

    #[test]
    fn home_pins_wrap_once_and_keep_older_overflow_in_the_shelf() {
        let library = Library::default();
        let mut state = State::default();
        state.record(tool_item("settings"));
        for count in [0, 1, 8, 9, 10, 17, 18, 19, 32] {
            state.pins = (0..count).map(|i| tool_item(&format!("pin-{i}"))).collect();
            let [recent, pins, tools] = library.home(&state);
            let items = library.results(&state, "", None);
            let shown = count.min(18);
            assert_eq!(recent.range, 0..1);
            assert_eq!(pins.range, 1..1 + shown);
            assert_eq!(items[pins.range], state.pins[..shown]);
            assert_eq!(tools.range, 1 + shown..items.len());
            assert_eq!(items[tools.range.start], tool_item("calculator"));
            assert_eq!(library.results(&state, "", Some(Shelf::Pinned)), state.pins);
        }
    }

    #[test]
    fn navigation_skips_empty_grid_rows() {
        assert_eq!(step(&[9, 0, 4], 8, 1), 12);
        assert_eq!(step(&[9, 0, 4], 12, -1), 3);
        assert_eq!(step(&[0, 0], 0, 1), 0);
        assert_eq!(step(&[3, 4, 1], 0, -1), 7);
    }
    #[test]
    fn recents_pins_and_search_share_ids() {
        let l = Library::default();
        let mut state = State::default();
        let item = tool_item("calculator");
        state.record(item.clone());
        state.toggle_pin(item.clone());
        let hits = l.results(&state, "jsq", None);
        assert_eq!(hits.iter().filter(|i| **i == item).count(), 1);
        assert_eq!(l.results(&state, "2+2", None)[0].target, "copy:4");
        assert_eq!(l.results(&state, "", None)[0], item);
    }
}
