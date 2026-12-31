//! Consume subtree changes when a search needs them. No polling thread or timer.
use std::path::PathBuf;

#[derive(Debug)]
pub(super) struct Watch {
    #[cfg(windows)]
    signals: Vec<windows::Signal>,
}

#[cfg(not(windows))]
impl Watch {
    pub(super) fn new(_: &[PathBuf]) -> Option<Self> {
        None
    }

    pub(super) fn changed(&mut self) -> bool {
        false
    }
}

#[cfg(windows)]
impl Watch {
    /// The scanner has already rejected unsupported roots and merged nested paths.
    /// A root can disappear after validation. Other roots still get notifications,
    /// and the scanner's expiry check covers missing or unsupported notifications.
    pub(super) fn new(roots: &[PathBuf]) -> Option<Self> {
        let signals: Vec<_> = roots
            .iter()
            .filter_map(|root| windows::Signal::open(root))
            .collect();
        (!signals.is_empty()).then_some(Self { signals })
    }

    pub(super) fn changed(&mut self) -> bool {
        let mut changed = false;
        // Consume all pending roots in one pass, even when the first one changed.
        self.signals.retain_mut(|signal| {
            let state = signal.poll();
            changed |= state.unwrap_or(true);
            state.is_some()
        });
        changed
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification,
        FindFirstChangeNotificationW, FindNextChangeNotification,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    const FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_ATTRIBUTES
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE;

    #[derive(Debug)]
    pub(super) struct Signal(HANDLE);

    // SAFETY: Change notification handles are process-wide and have no thread affinity.
    // Each handle has a unique owner. Polling and closing both require exclusive access.
    unsafe impl Send for Signal {}

    impl Signal {
        pub(super) fn open(root: &Path) -> Option<Self> {
            let mut wide: Vec<u16> = root.as_os_str().encode_wide().collect();
            if wide.contains(&0) {
                return None;
            }
            wide.push(0);
            // SAFETY: The terminated buffer lives through the call. Only valid handles
            // pass into Signal, whose Drop uses the dedicated notification close API.
            let handle = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 1, FILTER) };
            if handle == INVALID_HANDLE_VALUE {
                return None;
            }
            Some(Self(handle))
        }

        // None means that the watch was lost. Invalidate once and discard the handle.
        pub(super) fn poll(&mut self) -> Option<bool> {
            // SAFETY: We own a live handle for the duration of this nonblocking wait.
            match unsafe { WaitForSingleObject(self.0, 0) } {
                WAIT_TIMEOUT => Some(false),
                WAIT_OBJECT_0 => {
                    // SAFETY: Rearm only after the wait observed a signaled notification.
                    let armed = unsafe { FindNextChangeNotification(self.0) };
                    (armed != 0).then_some(true)
                }
                _ => None,
            }
        }
    }

    impl Drop for Signal {
        fn drop(&mut self) {
            // SAFETY: No waits outlive poll. This is the handle's only owner and close.
            unsafe { FindCloseChangeNotification(self.0) };
        }
    }
}

#[cfg(all(test, windows))]
mod tests;
