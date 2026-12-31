//! Opt-in clipboard history. Creating a History never reads the system clipboard.
//! Only poll while the setting is enabled; drop it to stop collection.
mod content;
mod platform;
mod storage;

use content::Content;
pub use content::{Entry, Kind, copy_png, copy_rgba, copy_text, read_text};
use rtools_i18n::{tr, trf};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};

const MAX_ENTRIES: usize = 300;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_PINS: usize = 60;

pub struct History {
    entries: Vec<Entry>,
    next_id: u64,
    sequence: Option<u64>,
    capture: Option<JoinHandle<platform::Read>>,
    storage: storage::Store,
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
            capture: None,
            storage,
            error,
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The first tick establishes a baseline. Only changed versions are read.
    /// Reading and image conversion can trigger delayed rendering by other apps;
    /// both run off the UI thread, with at most one pending capture.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(err) = self.storage.failure() {
            self.error = Some(err);
            changed = true;
        }
        if self.capture.as_ref().is_some_and(|task| task.is_finished()) {
            changed |= self.finish_capture();
        }
        if self.capture.is_none() {
            self.observe(platform::sequence(), platform::capture);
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

    /// Clear only this application's history, including pins. Never clear the system clipboard.
    pub fn clear(&mut self) -> bool {
        self.capture = None;
        self.sequence = None;
        let had_data = !self.entries.is_empty();
        self.entries.clear();
        self.error = self.storage.clear().err();
        had_data
    }

    fn pinned_len(&self) -> usize {
        self.entries.partition_point(|entry| entry.pinned)
    }

    fn record(&mut self, value: Content) -> bool {
        if !value.acceptable() {
            return false;
        }
        let pins = self.pinned_len();
        if let Some(idx) = self.entries.iter().position(|entry| entry.same_as(&value)) {
            if idx <= pins {
                return false;
            }
            let existing = self.entries.remove(idx);
            self.entries.insert(pins, existing);
        } else {
            let cost = value.cost();
            let mut total = self.entries.iter().map(Entry::cost).sum::<usize>() + cost;
            if self.entries[..pins].iter().map(Entry::cost).sum::<usize>() + cost > MAX_BYTES {
                return false;
            }
            while total > MAX_BYTES || self.entries.len() >= MAX_ENTRIES {
                total -= self.entries.pop().unwrap().cost();
            }
            self.entries.insert(pins, Entry::new(self.next_id, value));
            self.next_id += 1;
        }
        self.persist();
        true
    }

    fn persist(&mut self) {
        self.error = self.storage.save(&self.entries).err();
    }
}

#[cfg(test)]
mod tests;
