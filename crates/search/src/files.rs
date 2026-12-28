use crate::filter::Filter;
use crate::matcher::{TextKey, normalise};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::fs::{self, Metadata};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const PAGE_SIZE: usize = 512;
const MAX_ITEMS: usize = 150_000;

/// Prefer OS-known folders (including redirected Windows Documents/Desktop)
/// over assuming an English directory layout. Never fall back to indexing a drive.
pub fn default_roots() -> Vec<PathBuf> {
    let home = dirs::home_dir();
    [
        (dirs::desktop_dir(), "Desktop"),
        (dirs::document_dir(), "Documents"),
        (dirs::download_dir(), "Downloads"),
    ]
    .into_iter()
    .filter_map(|(known, fallback)| known.or_else(|| home.as_ref().map(|h| h.join(fallback))))
    .collect()
}

#[derive(Debug)]
pub(super) struct Entry {
    path: PathBuf,
    pub name: TextKey,
    pub parent: Arc<str>,
    pub directory: bool,
    pub size: u64,
    pub modified: u64,
}

#[derive(Clone, Debug, Default)]
struct Snapshot {
    pages: Vec<Arc<[Entry]>>,
    count: usize,
    truncated: bool,
    refresh_at: Option<Instant>,
}

#[derive(Debug)]
struct Shared {
    roots: Vec<PathBuf>,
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

/// Concurrent in-memory index. Dropping the last handle stops outstanding scans.
/// No directory listing or full pathname is serialized to disk.
#[derive(Clone, Debug)]
pub struct FileIndex(Arc<Shared>);

impl FileIndex {
    /// Start a breadth-first scan of the selected absolute directories.
    pub fn start(roots: Vec<PathBuf>) -> Self {
        let index = Self(Arc::new(Shared {
            roots,
            current: RwLock::default(),
            scanning: AtomicBool::new(false),
        }));
        index.refresh();
        index
    }

    /// Refresh in the background. While rebuilding, searches keep using the previous
    /// snapshot. Concurrent refresh requests are coalesced.
    pub fn refresh(&self) -> bool {
        if self.0.scanning.swap(true, Ordering::AcqRel) {
            return false;
        }
        let state = Arc::downgrade(&self.0);
        let roots = self.0.roots.clone();
        let initial = self.count() == 0;
        if std::thread::Builder::new()
            .name("rtools-file-index".into())
            .spawn(move || {
                let scan = Scan(state);
                scan.run(roots, initial);
            })
            .is_err()
        {
            self.0.scanning.store(false, Ordering::Release);
            return false;
        }
        true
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
        let scanning = self.is_scanning();
        let snapshot = self.0.snapshot();
        if !scanning && snapshot.refresh_at.is_none_or(|due| Instant::now() >= due) {
            self.refresh();
        }
        // Only keep the top matches, not a second copy of the index.
        let mut heap = BinaryHeap::new();
        for page in &snapshot.pages {
            for entry in page.iter() {
                let Some(score) = filter.score(entry) else {
                    continue;
                };
                let rank = (score, entry.directory, entry.modified, Reverse(&entry.path));
                if heap.len() < limit {
                    heap.push(Reverse(rank));
                } else if let Some(mut lowest) = heap.peek_mut()
                    && rank > lowest.0
                {
                    *lowest = Reverse(rank);
                }
            }
        }
        heap.into_sorted_vec()
            .into_iter()
            .map(|Reverse((_, _, _, Reverse(path)))| path.clone())
            .collect()
    }
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

struct Scan(Weak<Shared>);

impl Drop for Scan {
    fn drop(&mut self) {
        if let Some(state) = self.0.upgrade() {
            state.scanning.store(false, Ordering::Release);
        }
    }
}

impl Scan {
    fn run(&self, roots: Vec<PathBuf>, initial: bool) {
        let mut queue = VecDeque::from(valid_roots(roots));
        let mut page = Vec::with_capacity(PAGE_SIZE);
        let mut snapshot = Snapshot::default();
        'scan: while let Some(dir) = queue.pop_front() {
            if self.0.strong_count() == 0 {
                return;
            }
            // The queued directory may have become a link since it was enumerated.
            if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !excluded(&m)) {
                continue;
            }
            let Ok(items) = fs::read_dir(&dir) else {
                continue;
            };
            let parent: Arc<str> = normalise(&dir.to_string_lossy()).into();
            for item in items.flatten() {
                if self.0.strong_count() == 0 {
                    return;
                }
                if snapshot.count == MAX_ITEMS {
                    snapshot.truncated = true;
                    break 'scan;
                }
                let name = item.file_name();
                let label = name.to_string_lossy();
                if label.starts_with('.') || label.starts_with("~$") {
                    continue;
                }
                // DirEntry::metadata does not follow symlinks. Also reject other
                // Windows reparse points, including directory junctions.
                let Ok(meta) = item.metadata() else { continue };
                if excluded(&meta) || !(meta.is_dir() || meta.is_file()) {
                    continue;
                }
                if meta.is_dir() && noisy_directory(&label) {
                    continue;
                }
                let path = item.path();
                if meta.is_dir() {
                    queue.push_back(path.clone());
                }
                page.push(Entry {
                    path,
                    name: TextKey::new(&label),
                    directory: meta.is_dir(),
                    parent: Arc::clone(&parent),
                    modified: meta.modified().map(seconds).unwrap_or(0),
                    size: if meta.is_file() { meta.len() } else { 0 },
                });
                snapshot.count += 1;
                if page.len() == PAGE_SIZE {
                    snapshot
                        .pages
                        .push(std::mem::replace(&mut page, Vec::with_capacity(PAGE_SIZE)).into());
                    if initial && let Some(state) = self.0.upgrade() {
                        state.publish(&snapshot);
                    }
                }
            }
        }
        if !page.is_empty() {
            snapshot.pages.push(page.into());
        }
        if let Some(state) = self.0.upgrade() {
            snapshot.refresh_at = Some(Instant::now() + REFRESH_INTERVAL);
            state.publish(&snapshot);
        }
    }
}

fn noisy_directory(label: &str) -> bool {
    matches!(
        label.to_ascii_lowercase().as_str(),
        "appdata"
            | "library"
            | "node_modules"
            | "__pycache__"
            | "target"
            | "cache"
            | "caches"
            | "code cache"
            | "gpucache"
            | "tmp"
            | "temp"
            | "system volume information"
            | "$recycle.bin"
            | "recycler"
            | "bower_components"
    )
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

fn excluded(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        if metadata.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            return true;
        }
    }
    is_link(metadata)
}

fn valid_roots(mut roots: Vec<PathBuf>) -> Vec<PathBuf> {
    roots.sort_by_key(|p| p.components().count());
    let mut accepted = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for root in roots {
        if !root.is_absolute()
            || root.parent().is_none()
            || root
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            continue;
        }
        // Never trigger network authentication by enumerating UNC paths.
        #[cfg(windows)]
        if !matches!(root.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        {
            continue;
        }
        // Reject a link also when a requested root lies *under* a junction.
        if root
            .ancestors()
            .any(|p| !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m)))
        {
            continue;
        }
        #[cfg(windows)]
        let key = PathBuf::from(root.to_string_lossy().to_lowercase());
        #[cfg(not(windows))]
        let key = root.clone();
        if seen.iter().any(|other| key.starts_with(other)) {
            continue;
        }
        seen.push(key);
        accepted.push(root);
    }
    accepted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_refreshes_expired_snapshots_only() {
        let index = FileIndex(Arc::new(Shared {
            roots: Vec::new(),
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
