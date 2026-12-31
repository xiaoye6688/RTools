//! Optional local indexes. No shell, SDK redistributable or administrator access.
mod everything;
mod system;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

const MAX_RESULTS: usize = 256;
type Results = Option<Vec<PathBuf>>;

pub(super) fn everything_running() -> bool {
    everything::running()
}

pub(super) fn everything(term: &str, limit: usize) -> Results {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if !everything_running() {
        return None;
    }
    query(term, limit, &BUSY, 350, everything::search)
}

pub(super) fn system(term: &str, limit: usize) -> Results {
    static BUSY: AtomicBool = AtomicBool::new(false);
    query(term, limit, &BUSY, 750, system::search)
}

// Native COM providers can ignore their own timeout. Isolate the call on a
// disposable thread and never accumulate workers or queue outdated requests.
fn query(
    term: &str,
    limit: usize,
    busy: &'static AtomicBool,
    timeout_ms: u64,
    search: fn(&str, usize) -> Results,
) -> Results {
    if limit == 0
        || term.trim().is_empty()
        || term.len() > 512
        || term.chars().any(char::is_control)
        || term.contains(['"', '<', '>', ':', '/', '\\', '|', '?', '*'])
        || busy.swap(true, Ordering::AcqRel)
    {
        return None;
    }
    struct Permit(&'static AtomicBool);
    impl Drop for Permit {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let permit = Permit(busy);
    let term = term.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("rtools-windows-index".into())
        .spawn(move || {
            let result = search(&term, limit.min(MAX_RESULTS));
            drop(permit);
            let _ = tx.send(result);
        })
        .ok()?;
    rx.recv_timeout(Duration::from_millis(timeout_ms)).ok()?
}

// Do not pass UNC, device or relative paths to any filesystem operation.
fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && parts.next() == Some(Component::RootDir)
        && path.file_name().is_some()
        && parts
            .all(|part| matches!(part, Component::Normal(s) if !s.to_string_lossy().contains(':')))
}

#[cfg(test)]
mod tests;
