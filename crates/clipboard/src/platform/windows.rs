use super::{Read, excluded_source};
use crate::content::{Content, MAX_FILES, MAX_PNG, MAX_TEXT, decode_dib, decode_png, encode_image};
use std::{path::PathBuf, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::CloseHandle,
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, GetClipboardOwner, GetClipboardSequenceNumber,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
            Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::{Shell::DragQueryFileW, WindowsAndMessaging::GetWindowThreadProcessId},
    },
    core::w,
};

pub(crate) fn sequence() -> Option<u64> {
    // SAFETY: The system sequence counter has no pointer or ownership requirements.
    let value = unsafe { GetClipboardSequenceNumber() };
    (value != 0).then_some(value.into())
}

enum Snapshot {
    Value(Content),
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

pub(crate) fn capture(expected: u64, previous: u64) -> Read {
    let snapshot = {
        // Keep the owner, exclusion flags and bytes under the same clipboard lock.
        // Do not hold the lock while decoding or encoding an image.
        let Some(clipboard) = Open::acquire() else {
            return Read::Retry(previous);
        };
        if sequence() != Some(expected) || clipboard.excluded() {
            return Read::Skip;
        }
        clipboard.snapshot()
    };
    let value = match snapshot {
        Some(Snapshot::Value(value)) => Some(value),
        Some(Snapshot::Png(bytes)) => decode_png(&bytes).ok().and_then(encode_image),
        Some(Snapshot::Dib(bytes)) => decode_dib(&bytes).and_then(encode_image),
        None => None,
    };
    value.map_or(Read::Skip, Read::Value)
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

    fn excluded(&self) -> bool {
        // SAFETY: All names are static, NUL-terminated UTF-16 strings.
        let (ignore, exclude, history, cloud) = unsafe {
            (
                RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            )
        };
        let disallowed = |format| {
            self.available(format)
                && self.bytes(format, 64).as_deref().and_then(|v| v.get(..4))
                    != Some(&1u32.to_le_bytes()[..])
        };
        self.available(ignore)
            || self.available(exclude)
            || disallowed(history)
            || disallowed(cloud)
            || owner_is_sensitive()
    }

    fn snapshot(&self) -> Option<Snapshot> {
        if self.available(CF_HDROP.into()) {
            return self.files().map(Content::Files).map(Snapshot::Value);
        }
        // SAFETY: The name is a static NUL-terminated UTF-16 string.
        let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        if self.available(png) {
            return self.bytes(png, MAX_PNG).map(Snapshot::Png);
        }
        for format in [CF_DIBV5, CF_DIB] {
            if self.available(format.into()) {
                return self
                    .bytes(format.into(), 65 * 1024 * 1024)
                    .map(Snapshot::Dib);
            }
        }
        if self.available(CF_UNICODETEXT.into()) {
            let bytes = self.bytes(CF_UNICODETEXT.into(), 2 * MAX_TEXT + 16)?;
            return decode_text(&bytes).map(Content::Text).map(Snapshot::Value);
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

    fn files(&self) -> Option<Vec<PathBuf>> {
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
                files.push(PathBuf::from(
                    String::from_utf16(&path[..len as usize]).ok()?,
                ));
            }
            Some(files)
        }
    }
}

fn owner_is_sensitive() -> bool {
    // SAFETY: The process handle is opened for query only and always closed.
    // QueryFullProcessImageNameW returns a length in UTF-16 code units.
    unsafe {
        let owner = GetClipboardOwner();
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
    fn utf16_stops_at_terminator_and_rejects_bad_input() {
        let bytes: Vec<u8> = "复制 🍎\0old"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_text(&bytes).as_deref(), Some("复制 🍎"));
        assert_eq!(decode_text(&[0, 0xd8]), None);
    }
}
