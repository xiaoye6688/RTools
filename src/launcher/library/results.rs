//! 搜索网格首屏保留一行与当前输入相关的操作。翻页、图标加载和键盘移动共用此布局。
use super::{Library, file_item, is_external, is_plugin};
use rtools_i18n::tr;
use rtools_search::{SearchKey, SearchQuery};
use rtools_store::{Item, State};
use std::{collections::HashSet, ops::Range, path::PathBuf};

pub(in crate::launcher) const SEARCH_COLUMNS: usize = 8;
const ROWS: usize = 3;
const FIRST_RESULTS: usize = SEARCH_COLUMNS * (ROWS - 1);

impl Library {
    pub(super) fn ranked_results(
        &self,
        state: &State,
        search: &str,
        mut seen: HashSet<String>,
    ) -> impl Iterator<Item = Item> {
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
        ranked
            .into_iter()
            .map(|(_, item)| item)
            .filter(move |item| {
                !is_external(&item.target)
                    || titles.insert(item.name.to_lowercase())
                    || state.is_pinned(&item.target)
            })
            .take(150)
    }
}

pub(in crate::launcher) fn add_files(items: &mut Vec<Item>, files: Vec<PathBuf>) {
    // 匹配操作始终在首屏末尾，新到的文件应当优先占用实际结果的空位。
    let start = items
        .iter()
        .position(|item| Match::parse(&item.target).is_some());
    let appended = items.len();
    for item in files.into_iter().filter_map(file_item) {
        if !items.iter().any(|i| {
            i.target == item.target
                || (cfg!(windows) && i.target.eq_ignore_ascii_case(&item.target))
        }) {
            items.push(item);
        }
    }
    if let Some(start) = start {
        let n = FIRST_RESULTS
            .saturating_sub(start)
            .min(items.len() - appended);
        if n > 0 {
            items[start..appended + n].rotate_right(n);
        }
    }
}

/// 临时操作仅携带稳定标识。选中后才读取本次搜索词，绝不将输入写入固定项或历史。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::launcher) enum Match {
    Translate,
    Plugins,
    Clipboard,
    Files,
    Baidu,
    Bing,
}

impl Match {
    const ENTRIES: [(Self, &'static str, &'static str); 6] = [
        (Self::Translate, "match:translate", "翻译"),
        #[cfg(feature = "legacy-js")]
        (Self::Plugins, "match:plugins", "搜索插件市场"),
        #[cfg(not(feature = "legacy-js"))]
        (Self::Plugins, "match:plugins", "搜索我的插件"),
        (Self::Clipboard, "match:clipboard", "剪贴板历史"),
        (Self::Files, "match:files", "文件搜索"),
        (Self::Baidu, "match:baidu", "百度一下"),
        (Self::Bing, "match:bing", "必应搜索"),
    ];

    pub(in crate::launcher) fn parse(target: &str) -> Option<Self> {
        target.strip_prefix("match:")?;
        Self::ENTRIES
            .iter()
            .find(|(_, id, _)| *id == target)
            .map(|e| e.0)
    }

    pub(in crate::launcher) fn tool(self) -> Option<&'static str> {
        Some(match self {
            Self::Translate => "super-panel",
            Self::Plugins => "plugins",
            Self::Clipboard => "clipboard",
            Self::Files | Self::Baidu | Self::Bing => return None,
        })
    }

    pub(super) fn insert(items: &mut Vec<Item>, search: &str, file_search: bool) {
        if search.len() > 512
            || search.chars().any(char::is_control)
            || search.split_whitespace().any(|word| {
                let word = word.to_ascii_lowercase();
                matches!(word.as_str(), "file:" | "dir:" | "folder:")
                    || word.starts_with("type:")
                    || word.starts_with("ext:")
                    || word.starts_with("path:")
            })
        {
            return;
        }
        let at = items.len().min(FIRST_RESULTS);
        let matches = Self::ENTRIES
            .into_iter()
            .filter(|(action, _, _)| {
                *action != Self::Files || file_search && search.len() + "file: ".len() <= 512
            })
            .map(|(_, target, name)| Item {
                name: tr(name).into(),
                target: target.into(),
            });
        items.splice(at..at, matches);
    }
}

pub(in crate::launcher) fn result_lengths(items: &[Item]) -> Vec<usize> {
    items
        .chunk_by(|a, b| Match::parse(&a.target).is_some() == Match::parse(&b.target).is_some())
        .flat_map(|section| section.chunks(SEARCH_COLUMNS).map(<[Item]>::len))
        .collect()
}

pub(in crate::launcher) struct Pages {
    pub current: usize,
    pub total: usize,
    pub range: Range<usize>,
    first: usize,
    size: usize,
}

impl Pages {
    pub(in crate::launcher) fn search(items: &[Item], selected: usize) -> Self {
        let size = SEARCH_COLUMNS * ROWS;
        let actions = items
            .iter()
            .take(size)
            .filter(|item| Match::parse(&item.target).is_some())
            .count();
        let first = if actions > 0 {
            FIRST_RESULTS + actions
        } else {
            size
        };
        Self::new(items.len(), selected, first, size)
    }

    pub(in crate::launcher) fn regular(len: usize, selected: usize, capacity: usize) -> Self {
        Self::new(len, selected, capacity, capacity)
    }

    fn new(len: usize, selected: usize, first: usize, size: usize) -> Self {
        let selected = selected.min(len.saturating_sub(1));
        let current = if selected < first {
            0
        } else {
            1 + (selected - first) / size
        };
        let total = 1 + len.saturating_sub(first).div_ceil(size);
        let mut pages = Self {
            current,
            total,
            first,
            size,
            range: 0..0,
        };
        pages.range = pages.start(current)..pages.start(current + 1).min(len);
        pages
    }

    fn start(&self, page: usize) -> usize {
        if page == 0 {
            0
        } else {
            self.first + (page - 1) * self.size
        }
    }

    pub(in crate::launcher) fn turn(&self, delta: i32) -> Option<usize> {
        let page = self.current.checked_add_signed(delta as isize)?;
        (page < self.total).then(|| self.start(page))
    }
}
