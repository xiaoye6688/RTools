//! 文件系统 I/O 和通知句柄创建均在扫描线程完成。
use super::{
    Entry, Exclusions, Folder, PAGE_SIZE, REFRESH_INTERVAL, Shared, Snapshot, Watch, cache, scope,
    seconds,
};
use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{Arc, Weak, atomic::Ordering},
    time::Instant,
};

pub(super) struct Scan(pub Weak<Shared>);

impl Drop for Scan {
    fn drop(&mut self) {
        if let Some(state) = self.0.upgrade() {
            state.scanning.store(false, Ordering::Release);
        }
    }
}

impl Scan {
    pub fn active(&self) -> Option<Arc<Shared>> {
        self.0
            .upgrade()
            .filter(|s| !s.stopped.load(Ordering::Acquire))
    }

    pub fn run(&self, startup: bool) {
        let Some(shared) = self.active() else { return };
        let omitted = shared.omitted.clone();
        let ignored = Exclusions::new(&omitted);
        let mut roots = scope::valid_roots(shared.roots.clone());
        roots.retain(|p| !ignored.contains(p));
        // Cache writes must never trigger their own refresh notification.
        let cache = shared
            .cache
            .clone()
            .filter(|p| !roots.iter().any(|r| p.starts_with(r)));
        let watch = Watch::new(&roots);
        *shared.watch.lock().unwrap_or_else(|e| e.into_inner()) = watch;
        let initial = shared.snapshot().count == 0;
        drop(shared);
        if startup
            && let Some(path) = &cache
            && let Some(snapshot) = cache::load(path, &roots, &omitted, self)
        {
            if let Some(state) = self.active() {
                state.publish(&snapshot);
            }
            return;
        }
        let Some(mut snapshot) = self.walk(&roots, &ignored, initial) else {
            return;
        };
        snapshot.refresh_at = Some(Instant::now() + REFRESH_INTERVAL);
        if let Some(state) = self.active() {
            state.publish(&snapshot);
        }
        if let Some(path) = cache {
            let _ = cache::save(&path, &roots, &omitted, &snapshot, self);
        }
    }

    fn walk(&self, roots: &[PathBuf], ignored: &Exclusions, initial: bool) -> Option<Snapshot> {
        let mut queue = VecDeque::from(roots.to_vec());
        let mut page = Vec::with_capacity(PAGE_SIZE);
        let mut snapshot = Snapshot::default();
        'scan: while let Some(dir) = queue.pop_front() {
            self.active()?;
            if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !scope::excluded(&m)) {
                continue;
            }
            let Ok(items) = fs::read_dir(&dir) else {
                continue;
            };
            let folder = Folder::new(&dir);
            for item in items.flatten() {
                if snapshot.count.is_multiple_of(256) {
                    self.active()?;
                }
                let name = item.file_name();
                let label = name.to_string_lossy();
                if scope::skip_name(&label) {
                    continue;
                }
                let Ok(meta) = item.metadata() else { continue };
                if scope::excluded(&meta) || !(meta.is_dir() || meta.is_file()) {
                    continue;
                }
                if meta.is_dir() {
                    if scope::noisy_directory(&label) || ignored.contains(&item.path()) {
                        continue;
                    }
                    queue.push_back(item.path());
                }
                let entry = Entry::new(
                    &folder,
                    &name,
                    meta.is_dir(),
                    if meta.is_file() { meta.len() } else { 0 },
                    meta.modified().map(seconds).unwrap_or(0),
                );
                if !snapshot.push(&mut page, entry) {
                    break 'scan;
                }
                if initial && page.is_empty() {
                    self.active()?.publish(&snapshot);
                    page.reserve(PAGE_SIZE);
                }
            }
        }
        if !page.is_empty() {
            snapshot.pages.push(page.into());
        }
        Some(snapshot)
    }
}
