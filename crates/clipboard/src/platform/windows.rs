mod formats;
mod schedule;

use super::{Read, excluded_source};
use crate::content::{Content, MAX_FILES, MAX_PNG, MAX_TEXT, decode_dib, decode_png, encode_image};
use formats::Formats;
use schedule::Attempt;
use std::{path::PathBuf, ptr::null_mut, sync::Weak};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
            GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
    UI::{Shell::DragQueryFileW, WindowsAndMessaging::GetWindowThreadProcessId},
};

pub(crate) fn sequence() -> Option<u64> {
    // SAFETY: The system sequence counter has no pointer or ownership requirements.
    let value = unsafe { GetClipboardSequenceNumber() };
    (value != 0).then_some(value.into())
}

enum Snapshot {
    Text(Vec<u8>),
    Files(Vec<Vec<u16>>),
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

pub(crate) fn capture(expected: u64, scope: &Weak<()>) -> Read {
    schedule::collect(std::thread::sleep, || try_capture(expected, scope))
}

fn owner() -> HWND {
    // SAFETY: Only compare the borrowed handle or query its process ID.
    unsafe { GetClipboardOwner() }
}

fn try_capture(expected: u64, scope: &Weak<()>) -> Attempt {
    let current = || scope.strong_count() > 0 && sequence() == Some(expected);
    if !current() {
        return Attempt::Done(Read::Skip);
    }
    if schedule::keys_down() {
        return Attempt::KeyDown;
    }
    let source = owner();
    let Some(formats) = Formats::registered() else {
        return Attempt::Done(Read::Skip);
    };
    if owner_is_sensitive(source) || !current() || owner() != source {
        return Attempt::Done(Read::Skip);
    }
    if schedule::keys_down() {
        return Attempt::KeyDown;
    }
    let (snapshot, version) = {
        let Some(clipboard) = Open::acquire() else {
            return Attempt::Busy;
        };
        if !current() || owner() != source {
            return Attempt::Done(Read::Skip);
        }
        let data = if clipboard.excluded(formats) || scope.strong_count() == 0 {
            None
        } else {
            clipboard.snapshot(formats.png)
        };
        // Delayed rendering may advance the sequence during GetClipboardData.
        // Only acknowledge the generation still protected by this open.
        (data, sequence().unwrap_or(expected))
    };
    let value = snapshot.and_then(decode);
    Attempt::Done(if version == expected {
        value.map_or(Read::Skip, Read::Value)
    } else {
        Read::Rendered(version, value)
    })
}

fn decode(snapshot: Snapshot) -> Option<Content> {
    match snapshot {
        Snapshot::Text(bytes) => decode_text(&bytes).map(Content::Text),
        Snapshot::Files(paths) => paths
            .into_iter()
            .map(|path| String::from_utf16(&path).ok().map(PathBuf::from))
            .collect::<Option<_>>()
            .map(Content::Files),
        Snapshot::Png(bytes) => decode_png(&bytes).ok().and_then(encode_image),
        Snapshot::Dib(bytes) => decode_dib(&bytes).and_then(encode_image),
    }
}

struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: Constructed only after a successful OpenClipboard on this thread.
        unsafe { CloseClipboard() };
    }
}

impl Open {
    fn acquire() -> Option<Self> {
        // SAFETY: Passing NULL is supported for a read-only open.
        (unsafe { OpenClipboard(null_mut()) } != 0).then(|| Self)
    }

    fn available(&self, format: u32) -> bool {
        // SAFETY: Format IDs are scalar values. Zero denotes failed registration.
        format != 0 && unsafe { IsClipboardFormatAvailable(format) != 0 }
    }

    fn snapshot(&self, png: u32) -> Option<Snapshot> {
        if self.available(CF_HDROP.into()) {
            return self.files().map(Snapshot::Files);
        }
        if self.available(png) {
            return self.bytes(png, MAX_PNG).map(Snapshot::Png);
        }
        let mut format = 0;
        let formats = std::iter::from_fn(|| {
            // SAFETY: Clipboard is open. Zero starts enumeration and marks its end.
            format = unsafe { EnumClipboardFormats(format) };
            (format != 0).then_some(format)
        });
        if self.available(CF_DIB.into())
            && let Some(dib) = formats::native_dib(formats)
        {
            return self.bytes(dib, 65 * 1024 * 1024).map(Snapshot::Dib);
        }
        if self.available(CF_UNICODETEXT.into()) {
            return self
                .bytes(CF_UNICODETEXT.into(), 2 * MAX_TEXT + 16)
                .map(Snapshot::Text);
        }
        None
    }

    fn bytes(&self, format: u32, limit: usize) -> Option<Vec<u8>> {
        // SAFETY: Used only for HGLOBAL-backed clipboard formats. The system owns
        // this memory. Copy exactly GlobalSize bytes while locked, then unlock.
        unsafe {
            let data = GetClipboardData(format);
            if data.is_null() {
                return None;
            }
            let len = GlobalSize(data);
            if !(1..=limit).contains(&len) {
                return None;
            }
            let ptr = GlobalLock(data);
            if ptr.is_null() {
                return None;
            }
            let buffer = std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec();
            GlobalUnlock(data);
            Some(buffer)
        }
    }

    fn files(&self) -> Option<Vec<Vec<u16>>> {
        // SAFETY: DragQueryFileW accepts the clipboard-owned CF_HDROP handle.
        // The buffer length includes space for the terminating code unit.
        unsafe {
            let drop = GetClipboardData(CF_HDROP.into());
            if drop.is_null() || GlobalSize(drop) > 2 * MAX_TEXT {
                return None;
            }
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0) as usize;
            if !(1..=MAX_FILES).contains(&count) {
                return None;
            }
            let mut files = Vec::with_capacity(count);
            for index in 0..count as u32 {
                let len = DragQueryFileW(drop, index, null_mut(), 0);
                if !(1..=32767).contains(&len) {
                    return None;
                }
                let mut path = vec![0; len as usize + 1];
                if DragQueryFileW(drop, index, path.as_mut_ptr(), len + 1) != len {
                    return None;
                }
                path.truncate(len as usize);
                files.push(path);
            }
            Some(files)
        }
    }
}

fn owner_is_sensitive(owner: HWND) -> bool {
    // SAFETY: The process handle is opened for query only and always closed.
    // QueryFullProcessImageNameW returns a length in UTF-16 code units.
    unsafe {
        if owner.is_null() {
            return false;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(owner, &mut pid) == 0 || pid == 0 {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return false;
        }
        let name = String::from_utf16_lossy(&name[..len as usize]);
        excluded_source(name.rsplit('\\').next().unwrap_or_default())
    }
}

fn decode_text(bytes: &[u8]) -> Option<String> {
    let units: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_attempt_exits_before_any_system_calls() {
        assert!(matches!(
            try_capture(1, &Weak::new()),
            Attempt::Done(Read::Skip)
        ));
    }

    #[test]
    fn utf16_stops_at_terminator_and_rejects_bad_input() {
        let bytes: Vec<u8> = "复制 🍎\0old"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_text(&bytes).as_deref(), Some("复制 🍎"));
        assert_eq!(decode_text(&[0, 0xd8]), None);
    }
}
