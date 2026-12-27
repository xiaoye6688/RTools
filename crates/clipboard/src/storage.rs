//! Clipboard data never falls back to an unencrypted file. Targets without a
//! protected store keep an in-memory history only.
use super::Entry;
use std::path::PathBuf;

#[cfg(windows)]
mod windows;
#[cfg(all(windows, test))]
pub(crate) use windows::FILE_NAME;
#[cfg(windows)]
pub(crate) use windows::Store;

#[cfg(not(windows))]
pub(crate) struct Store;

#[cfg(not(windows))]
impl Store {
    pub(crate) fn open(_: PathBuf) -> (Self, Vec<Entry>, Option<String>) {
        (Self, vec![], None)
    }

    pub(crate) fn save(&mut self, _: &[Entry]) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn clear(&mut self) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn failure(&self) -> Option<String> {
        None
    }
}
