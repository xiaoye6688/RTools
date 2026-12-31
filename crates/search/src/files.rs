//! 只索引名称与属性。查询读取快照，重建不阻塞已有查询。
mod cache;
mod scan;
pub(crate) mod scope;
mod watch;

use crate::filter::Filter;
use crate::matcher::{TextKey, normalise};
use scope::Exclusions;
pub use scope::{allowed_folder, default_roots};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use watch::Watch;

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const PAGE_SIZE: usize = 512;
const MAX_ITEMS: usize = 150_000;
const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Folder {
    pub path: PathBuf,
    pub lower: Box<str>,
}

impl Folder {
    pub fn new(path: &Path) -> Arc<Self> {
        Arc::new(Self {
            path: path.into(),
            lower: normalise(&path.to_string_lossy()).into(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub file: Box<OsStr>,
    pub name: TextKey,
    pub folder: Arc<Folder>,
    pub directory: bool,
    pub size: u64,
    pub modified: u64,
}

impl Entry {
    pub fn new(
        folder: &Arc<Folder>,
        file: &OsStr,
        directory: bool,
        size: u64,
        modified: u64,
    ) -> Self {
        Self {
            file: file.into(),
            name: TextKey::new(&file.to_string_lossy()),
            folder: folder.clone(),
            directory,
            size,
            modified,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Snapshot {
    pages: Vec<Arc<[Entry]>>,
    count: usize,
    bytes: usize,
    truncated: bool,
    refresh_at: Option<Instant>,
    cached: bool,
}

impl Snapshot {
    fn push(&mut self, page: &mut Vec<Entry>, entry: Entry) -> bool {
        let bytes = size_of::<Entry>()
            + entry.file.len()
            + entry.name.bytes()
            + if Arc::strong_count(&entry.folder) == 2 {
                size_of::<Folder>() + entry.folder.path.as_os_str().len() + entry.folder.lower.len()
            } else {
                0
            };
        if self.count >= MAX_ITEMS || self.bytes + bytes > MAX_BYTES {
            self.truncated = true;
            return false;
        }
        self.bytes += bytes;
        self.count += 1;
        page.push(entry);
        if page.len() == PAGE_SIZE {
            self.pages.push(std::mem::take(page).into());
        }
        true
    }
}

#[derive(Debug)]
struct Shared {
    roots: Vec<PathBuf>,
    omitted: Vec<PathBuf>,
    cache: Option<PathBuf>,
    watch: Mutex<Option<Watch>>,
    stopped: AtomicBool,
    current: RwLock<Arc<Snapshot>>,
    scanning: AtomicBool,
}

impl Shared {
    fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&self.current.read().unwrap_or_else(|e| e.into_inner()))
    }

    fn publish(&self, snapshot: &Snapshot) {
        let mut guard = self.current.write().unwrap_or_else(|e| e.into_inner());
        let previous = std::mem::replace(&mut *guard, Arc::new(snapshot.clone()));
        // A refresh can retire the entire previous generation. Free it outside the lock.
        drop(guard);
        drop(previous);
    }
}

/// Last handle dropped cancels a scan. Disk caching is strictly opt-in.
#[derive(Clone, Debug)]
pub struct FileIndex(Arc<Shared>);

impl FileIndex {
    /// Create a memory-only index for the given directories.
    pub fn start(roots: Vec<PathBuf>) -> Self {
        Self::configured(roots, Vec::new(), None)
    }

    /// Start in the background. A cache file, if provided, must be dedicated
    /// to this index. It contains local file names and attributes in plain text.
    pub fn configured(roots: Vec<PathBuf>, omitted: Vec<PathBuf>, cache: Option<PathBuf>) -> Self {
        let index = Self(Arc::new(Shared {
            roots,
            omitted,
            cache,
            watch: Mutex::default(),
            stopped: AtomicBool::new(false),
            current: RwLock::default(),
            scanning: AtomicBool::new(false),
        }));
        index.spawn(true);
        index
    }

    /// Prevent stale workers from publishing a cache after a settings change.
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Release);
    }

    /// Delete a dedicated local cache, serialized with atomic replacements.
    pub fn clear_cache(path: &Path) -> std::io::Result<()> {
        cache::clear(path)
    }

    /// Rebuild while previous results remain available.
    pub fn refresh(&self) -> bool {
        self.spawn(false)
    }

    fn spawn(&self, startup: bool) -> bool {
        if self.0.stopped.load(Ordering::Acquire) || self.0.scanning.swap(true, Ordering::AcqRel) {
            return false;
        }
        let state = Arc::downgrade(&self.0);
        if std::thread::Builder::new()
            .name("rtools-file-index".into())
            .spawn(move || scan::Scan(state).run(startup))
            .is_err()
        {
            self.0.scanning.store(false, Ordering::Release);
            return false;
        }
        true
    }

    /// Consume queued notifications only during an active query.
    pub fn refresh_changed(&self) -> bool {
        if self.is_scanning() {
            return false;
        }
        let snapshot = self.0.snapshot();
        let now = Instant::now();
        if snapshot
            .refresh_at
            .is_some_and(|due| due > now + REFRESH_INTERVAL - Duration::from_secs(2))
        {
            return false;
        }
        let changed = self
            .0
            .watch
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .is_some_and(Watch::changed);
        changed && self.refresh()
    }

    pub fn from_cache(&self) -> bool {
        self.0.snapshot().cached
    }

    pub fn count(&self) -> usize {
        self.0.snapshot().count
    }

    pub fn is_scanning(&self) -> bool {
        self.0.scanning.load(Ordering::Acquire)
    }

    /// True if the item budget was reached before all roots had been walked.
    pub fn truncated(&self) -> bool {
        self.0.snapshot().truncated
    }

    /// The highest-scoring matches first. Ties favor folders, then newer items,
    /// then lexical pathname order, independent of filesystem enumeration order.
    /// A search after one minute triggers a background refresh. Idle indexes
    /// never poll the filesystem and the previous results remain available.
    pub fn search(&self, query: &str, limit: usize) -> Vec<PathBuf> {
        if limit == 0 {
            return Vec::new();
        }
        let Some(filter) = Filter::parse(query, seconds(SystemTime::now())) else {
            return Vec::new();
        };
        let snapshot = self.0.snapshot();
        if snapshot.refresh_at.is_none_or(|due| Instant::now() >= due) {
            self.refresh();
        } else {
            self.refresh_changed();
        }
        let entries = snapshot.pages.iter().flat_map(|page| page.iter());
        let mut results = ranked(entries, &filter, limit);
        if snapshot.cached {
            let mut drives = scope::Drives::default();
            results.retain(|path| scope::current_item(path, &self.0.roots, &mut drives).is_some());
        }
        results
    }
}

pub(crate) fn ranked<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    filter: &Filter,
    limit: usize,
) -> Vec<PathBuf> {
    let mut heap = BinaryHeap::new();
    for entry in entries {
        let Some(score) = filter.score(entry) else {
            continue;
        };
        let path = (&entry.folder.path, &entry.file);
        let rank = (score, entry.directory, entry.modified, Reverse(path));
        if heap.len() < limit {
            heap.push(Reverse(rank));
        } else if let Some(mut lowest) = heap.peek_mut()
            && rank > lowest.0
        {
            *lowest = Reverse(rank);
        }
    }
    heap.into_sorted_vec()
        .into_iter()
        .map(|Reverse((_, _, _, Reverse((dir, file))))| dir.join(file.as_ref()))
        .collect()
}

pub(crate) fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_refreshes_expired_snapshots_only() {
        let index = FileIndex(Arc::new(Shared {
            roots: Vec::new(),
            omitted: vec![],
            cache: None,
            watch: Mutex::default(),
            stopped: AtomicBool::new(false),
            current: RwLock::default(),
            scanning: AtomicBool::new(false),
        }));
        let expired = Instant::now();
        index.0.publish(&Snapshot {
            refresh_at: Some(expired),
            ..Snapshot::default()
        });
        index.search("test", 1);
        let timeout = Instant::now() + Duration::from_secs(5);
        while index.is_scanning() {
            assert!(Instant::now() < timeout, "refresh failed to finish");
            std::thread::sleep(Duration::from_millis(1));
        }
        let fresh = index.0.snapshot();
        assert!(fresh.refresh_at.is_some_and(|due| due > expired));
        index.search("test", 1);
        assert!(!index.is_scanning());
        assert!(Arc::ptr_eq(&fresh, &index.0.snapshot()));
    }
}
