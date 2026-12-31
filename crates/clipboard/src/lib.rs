//! Opt-in clipboard history. Creating a History never reads the system clipboard.
//! Only poll while the setting is enabled; drop it to stop collection.
mod content;
mod pictures;
mod platform;
mod sample;
mod storage;

use content::Content;
pub use content::{Entry, Kind, copy_png, copy_rgba, copy_text, read_text};
pub use pictures::SavedImage;
use rtools_i18n::{tr, trf};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_ENTRIES: usize = 300;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_PINS: usize = 60;

pub struct History {
    entries: Vec<Entry>,
    next_id: u64,
    sequence: Option<u64>,
    // Windows 等待中的读取只持有弱引用。关闭或清空历史时立即撤销这一代任务。
    #[cfg(windows)]
    capture_scope: Arc<()>,
    capture: Option<JoinHandle<platform::Read>>,
    storage: Option<storage::Store>,
    error: Option<String>,
}

impl History {
    /// The data directory belongs to RTools. The old client's history is not imported.
    pub fn new(dir: PathBuf) -> Self {
        let (storage, entries, error) = storage::Store::open(dir);
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        Self {
            entries,
            next_id,
            sequence: None,
            #[cfg(windows)]
            capture_scope: Arc::new(()),
            capture: None,
            storage: Some(storage),
            error,
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 离屏自检样本不具备文件与剪贴板操作权限。
    pub fn is_sample(&self) -> bool {
        self.storage.is_none()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The first tick establishes a baseline. Only changed versions are read.
    /// Reading and image conversion can trigger delayed rendering by other apps;
    /// both run off the UI thread, with at most one pending capture.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let Some(storage) = &self.storage else {
            return false;
        };
        if let Some(err) = storage.failure() {
            self.error = Some(err);
            changed = true;
        }
        if self.capture.as_ref().is_some_and(|task| task.is_finished()) {
            changed |= self.finish_capture();
        }
        if self.capture.is_none() {
            #[cfg(windows)]
            let read = {
                let scope = Arc::downgrade(&self.capture_scope);
                move |expected, _| platform::capture(expected, &scope)
            };
            #[cfg(not(windows))]
            let read = platform::capture;
            self.observe(platform::sequence(), read);
        }
        changed
    }

    fn finish_capture(&mut self) -> bool {
        let Some(task) = self.capture.take() else {
            return false;
        };
        match task.join() {
            Ok(platform::Read::Value(value)) => self.record(value),
            Ok(platform::Read::Skip) => false,
            #[cfg(windows)]
            Ok(platform::Read::Rendered(version, value)) => {
                // 只消费读取时在锁内确认过的版本，不跳过解码期间发生的下一次复制。
                self.sequence = Some(version);
                value.is_some_and(|value| self.record(value))
            }
            #[cfg(any(not(windows), test))]
            Ok(platform::Read::Retry(previous)) => {
                self.sequence = Some(previous);
                false
            }
            Err(_) => {
                self.error = Some(tr("剪贴板读取失败，已略过这一项").into());
                true
            }
        }
    }

    fn observe<F>(&mut self, now: Option<u64>, read: F)
    where
        F: FnOnce(u64, u64) -> platform::Read + Send + 'static,
    {
        let Some(now) = now else { return };
        let Some(previous) = self.sequence.replace(now) else {
            return;
        };
        if previous == now {
            return;
        }
        match thread::Builder::new()
            .name("clipboard-read".into())
            .spawn(move || read(now, previous))
        {
            Ok(task) => self.capture = Some(task),
            Err(_) => {
                self.sequence = Some(previous);
                self.error = Some(tr("无法启动剪贴板读取任务").into());
            }
        }
    }

    /// Restore through the native format, never a stringified file list or image placeholder.
    pub fn copy(&self, id: u64) -> Result<(), String> {
        self.copy_feedback(id).map(drop)
    }

    /// 用户要求复制后才写系统剪贴板。部分文件失效时报告成功数和跳过数。
    /// 全部失效或写入失败时返回错误，样本历史禁止访问系统剪贴板。
    pub fn copy_feedback(&self, id: u64) -> Result<String, String> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| tr("剪贴板记录不存在").to_string())?
            .restore()
    }

    /// Moves an entry to the front of the pinned or the recent section.
    pub fn toggle_pin(&mut self, id: u64) -> bool {
        let Some(pos) = self.entries.iter().position(|entry| entry.id == id) else {
            return false;
        };
        if !self.entries[pos].pinned && self.pinned_len() >= MAX_PINS {
            self.error = Some(trf!("最多固定 {} 条剪贴板记录", MAX_PINS));
            return false;
        }
        let mut entry = self.entries.remove(pos);
        entry.pinned = !entry.pinned;
        let pos = if entry.pinned { 0 } else { self.pinned_len() };
        self.entries.insert(pos, entry);
        self.persist();
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let Some(pos) = self.entries.iter().position(|entry| entry.id == id) else {
            return false;
        };
        self.entries.remove(pos);
        self.persist();
        true
    }

    fn cancel_capture(&mut self) {
        #[cfg(windows)]
        {
            self.capture_scope = Arc::new(());
        }
        self.capture = None;
        self.sequence = None;
    }

    /// Clear only this application's history, including pins. Never clear the system clipboard.
    pub fn clear(&mut self) -> bool {
        self.cancel_capture();
        let had_data = !self.entries.is_empty();
        self.entries.clear();
        self.error = self.storage.as_mut().and_then(|store| store.clear().err());
        had_data
    }

    /// 只清除未收藏的记录，保留收藏、原文件和系统剪贴板。
    pub fn clear_unpinned(&mut self) -> bool {
        self.cancel_capture();
        let pins = self.pinned_len();
        if pins == self.entries.len() {
            return false;
        }
        self.entries.truncate(pins);
        self.persist();
        true
    }

    fn pinned_len(&self) -> usize {
        self.entries.partition_point(|entry| entry.pinned)
    }

    fn record(&mut self, value: Content) -> bool {
        self.record_at(Arc::new(value), now())
    }

    fn record_at(&mut self, value: Arc<Content>, copied_at: Option<u64>) -> bool {
        if !value.acceptable() {
            return false;
        }
        let pins = self.pinned_len();
        if let Some(idx) = self.entries.iter().position(|entry| entry.same_as(&value)) {
            if idx <= pins && self.entries[idx].copied_at == copied_at {
                return false;
            }
            self.entries[idx].copied_at = copied_at;
            if idx > pins {
                let existing = self.entries.remove(idx);
                self.entries.insert(pins, existing);
            }
        } else {
            let cost = value.cost();
            let mut total = self.entries.iter().map(Entry::cost).sum::<usize>() + cost;
            if self.entries[..pins].iter().map(Entry::cost).sum::<usize>() + cost > MAX_BYTES {
                return false;
            }
            while total > MAX_BYTES || self.entries.len() >= MAX_ENTRIES {
                total -= self.entries.pop().unwrap().cost();
            }
            self.entries
                .insert(pins, Entry::captured(self.next_id, value, copied_at));
            self.next_id += 1;
        }
        self.persist();
        true
    }

    fn persist(&mut self) {
        if let Some(store) = &mut self.storage {
            self.error = store.save(&self.entries).err();
        }
    }
}

fn now() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

#[cfg(test)]
mod tests;
