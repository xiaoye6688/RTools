use super::Open;
use std::sync::OnceLock;
use windows_sys::{
    Win32::System::{
        DataExchange::RegisterClipboardFormatW,
        Ole::{CF_BITMAP, CF_DIB, CF_DIBV5},
    },
    core::w,
};

pub(super) struct Formats {
    ignore: u32,
    exclude: u32,
    history: u32,
    cloud: u32,
    pub(super) png: u32,
}

impl Formats {
    pub(super) fn registered() -> Option<&'static Self> {
        static CACHE: OnceLock<Formats> = OnceLock::new();
        if let Some(formats) = CACHE.get() {
            return Some(formats);
        }
        // SAFETY: All names are static, NUL-terminated UTF-16 strings.
        let formats = unsafe {
            Self {
                ignore: RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
                exclude: RegisterClipboardFormatW(w!(
                    "ExcludeClipboardContentFromMonitorProcessing"
                )),
                history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                cloud: RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
                png: RegisterClipboardFormatW(w!("PNG")),
            }
        };
        if [
            formats.ignore,
            formats.exclude,
            formats.history,
            formats.cloud,
            formats.png,
        ]
        .contains(&0)
        {
            return None;
        }
        Some(CACHE.get_or_init(|| formats))
    }
}

impl Open {
    pub(super) fn excluded(&self, formats: &Formats) -> bool {
        let disallowed = |format| {
            self.available(format)
                && self.bytes(format, 64).as_deref().and_then(|v| v.get(..4))
                    != Some(&1u32.to_le_bytes()[..])
        };
        self.available(formats.ignore)
            || self.available(formats.exclude)
            || disallowed(formats.history)
            || disallowed(formats.cloud)
    }
}

// EnumClipboardFormats lists a source before its synthetic conversions.
// A leading device bitmap must not force Windows to synthesize a DIB.
pub(super) fn native_dib(formats: impl Iterator<Item = u32>) -> Option<u32> {
    formats
        .take(256)
        .find(|&format| {
            [CF_DIB, CF_DIBV5, CF_BITMAP]
                .map(u32::from)
                .contains(&format)
        })
        .filter(|&format| format != u32::from(CF_BITMAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_source_dib_and_avoid_bitmap_conversion() {
        let [bitmap, dib, v5] = [CF_BITMAP, CF_DIB, CF_DIBV5].map(u32::from);
        assert_eq!(native_dib([12345, dib, bitmap, v5].into_iter()), Some(dib));
        assert_eq!(native_dib([v5, dib, bitmap].into_iter()), Some(v5));
        assert_eq!(native_dib([bitmap, dib, v5].into_iter()), None);
        assert_eq!(native_dib([12345].into_iter()), None);
    }
}
