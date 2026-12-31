//! 外部应用与文件图标。仅为最新一页补发请求，缓存未命中以避免重复探测磁盘。

use super::{Msg, smoke};
use iced::Task;
use iced::widget::image::Handle;
use std::{collections::HashMap, sync::mpsc};

const MAX_ENTRIES: usize = 480;
const MAX_BYTES: usize = 8 * 1024 * 1024;
// 两个常驻工作线程各预留几项，快速翻页时不在系统调用前堆积数百个旧路径。
const IN_FLIGHT: usize = 8;

struct Entry {
    handle: Option<Handle>,
    last_page: u64,
}

impl Entry {
    fn bytes(&self) -> usize {
        match &self.handle {
            Some(Handle::Bytes(_, data) | Handle::Rgba { pixels: data, .. }) => data.len(),
            _ => 0,
        }
    }
}

pub(super) struct Cache {
    entries: HashMap<String, Entry>,
    bytes: usize,
    page: u64,
    waiting: Vec<String>,
    // 已交给工作线程的路径。重新索引后旧结果失效，但收到回复才腾出投递名额。
    active: HashMap<String, bool>,
    queue: Option<mpsc::Sender<String>>,
}

impl Cache {
    pub(super) fn new(queue: Option<mpsc::Sender<String>>) -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            page: 0,
            waiting: Vec::new(),
            active: HashMap::new(),
            queue,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.entries.values().filter(|e| e.handle.is_some()).count()
    }

    pub(super) fn get(&self, target: &str) -> Option<&Handle> {
        self.entries.get(target)?.handle.as_ref()
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.waiting.clear();
        for valid in self.active.values_mut() {
            *valid = false;
        }
    }

    pub(super) fn load(&mut self, mut targets: Vec<String>) -> Task<Msg> {
        self.page += 1;
        targets.retain(|target| {
            if let Some(entry) = self.entries.get_mut(target) {
                entry.last_page = self.page;
                false
            } else {
                true
            }
        });
        self.waiting = targets;
        self.trim();
        self.dispatch()
    }

    fn dispatch(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        for target in &self.waiting {
            if self.active.len() >= IN_FLIGHT {
                break;
            }
            if self.active.contains_key(target) {
                continue;
            }
            if let Some(queue) = &self.queue {
                if queue.send(target.clone()).is_err() {
                    break;
                }
            } else {
                // 离屏自检没有常驻线程，由任务流驱动当前页及后续补发。
                tasks.push(smoke::load_icon(target.clone()));
            }
            self.active.insert(target.clone(), true);
        }
        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    pub(super) fn finish(&mut self, target: String, handle: Option<Handle>) -> Task<Msg> {
        if self.active.remove(&target) == Some(true) && self.waiting.contains(&target) {
            self.waiting.retain(|t| t != &target);
            self.remember(target, handle);
        }
        self.dispatch()
    }

    pub(super) fn remember(&mut self, target: String, handle: Option<Handle>) {
        let entry = Entry {
            handle,
            last_page: self.page,
        };
        self.bytes += entry.bytes();
        if let Some(previous) = self.entries.insert(target, entry) {
            self.bytes -= previous.bytes();
        }
        self.trim();
    }

    fn trim(&mut self) {
        // 按最近一次显示的页批量淘汰。超大图标在当前页仍可正常显示，翻页后再回收。
        while self.entries.len() > MAX_ENTRIES || self.bytes > MAX_BYTES {
            let oldest = self.entries.values().map(|e| e.last_page).min();
            let Some(oldest) = oldest.filter(|&page| page < self.page) else {
                break;
            };
            self.entries.retain(|_, entry| {
                if entry.last_page == oldest {
                    self.bytes -= entry.bytes();
                    false
                } else {
                    true
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache() -> (Cache, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        (Cache::new(Some(tx)), rx)
    }

    fn icon() -> Option<Handle> {
        Some(Handle::from_rgba(1, 1, vec![255; 4]))
    }

    #[test]
    fn quick_paging_keeps_only_the_latest_queue_and_reuses_active_requests() {
        let (mut cache, rx) = cache();
        let _ = cache.load((0..24).map(|n| n.to_string()).collect());
        let sent: Vec<_> = rx.try_iter().collect();
        assert_eq!(sent.len(), IN_FLIGHT);
        for page in 1..100 {
            let _ = cache.load((0..24).map(|n| format!("{page}-{n}")).collect());
            assert_eq!(cache.waiting.len(), 24);
            assert!(rx.try_recv().is_err());
        }
        let _ = cache.load(vec!["0".into(), "latest".into(), "latest".into()]);
        for target in sent {
            let _ = cache.finish(target, icon());
        }
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["latest"]);
        assert!(cache.get("0").is_some());
        assert_eq!(cache.len(), 1);
        let _ = cache.finish("latest".into(), None);
        let _ = cache.load(vec!["latest".into(), "0".into()]);
        assert!(rx.try_recv().is_err(), "失败的路径也应缓存");
        assert!(cache.waiting.is_empty());
        assert!(cache.active.is_empty());
    }

    #[test]
    fn reindex_discards_old_replies_even_for_the_same_target() {
        let (mut cache, rx) = cache();
        let _ = cache.load(vec!["app".into()]);
        assert_eq!(rx.try_recv().unwrap(), "app");
        cache.clear();
        let _ = cache.load(vec!["app".into()]);
        let _ = cache.finish("app".into(), icon());
        assert!(cache.get("app").is_none());
        assert_eq!(rx.try_recv().unwrap(), "app");
        let _ = cache.finish("app".into(), icon());
        assert!(cache.get("app").is_some());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn entry_limit_counts_misses_and_keeps_recent_pages() {
        let (mut cache, rx) = cache();
        cache.remember("pinned".into(), icon());
        for n in 0..MAX_ENTRIES * 2 {
            let _ = cache.load(vec!["pinned".into(), n.to_string()]);
            let target = rx.try_recv().unwrap();
            assert_eq!(target, n.to_string());
            let _ = cache.finish(target, None);
            assert!(cache.entries.len() <= MAX_ENTRIES);
        }
        assert!(cache.get("pinned").is_some());
        assert!(!cache.entries.contains_key("0"));
        assert!(
            cache
                .entries
                .contains_key(&(MAX_ENTRIES * 2 - 2).to_string())
        );
        assert_eq!(cache.bytes, 4);
    }

    #[test]
    fn byte_limit_spares_visible_icons_and_recovers_after_paging() {
        let (mut cache, rx) = cache();
        let _ = cache.load(vec!["big".into(), "small".into()]);
        let big = Handle::from_bytes(vec![0; MAX_BYTES]);
        let _ = cache.finish(rx.try_recv().unwrap(), Some(big));
        let _ = cache.finish(rx.try_recv().unwrap(), icon());
        assert_eq!(cache.len(), 2);
        let _ = cache.load(vec!["small".into()]);
        assert!(cache.get("small").is_some());
        assert!(cache.get("big").is_none());
        assert_eq!(cache.bytes, 4);
        cache.clear();
        assert_eq!(cache.bytes, 0);
    }
}
