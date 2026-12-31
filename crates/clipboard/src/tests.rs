//! Synthetic inputs only. Never inspect the desktop clipboard or call History::poll here.
mod replay;
#[cfg(windows)]
mod windows;

use super::*;
use crate::content::{MAX_FILES, MAX_PNG, MAX_TEXT, decode_png, encode_image};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) struct Sandbox(pub(crate) PathBuf);

#[test]
fn invalid_screen_crops_fail_before_accessing_the_clipboard() {
    assert!(copy_rgba(0, 1, vec![]).is_err());
    assert!(copy_rgba(2, 2, vec![0; 15]).is_err());
    assert!(copy_rgba(u32::MAX, u32::MAX, vec![]).is_err());
}

impl Sandbox {
    pub(crate) fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let suffix = ID.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rtools-clipboard-{}-{nanos}-{suffix}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn history(&self) -> History {
        History::new(self.0.clone())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        #[cfg(windows)]
        let _ = fs::remove_file(self.0.join(storage::FILE_NAME));
        let _ = fs::remove_dir(&self.0);
    }
}

fn text(value: &str) -> Content {
    Content::Text(value.into())
}

fn sample_image() -> Content {
    encode_image(arboard::ImageData {
        width: 2,
        height: 1,
        bytes: vec![30, 50, 70, 255, 90, 100, 110, 128].into(),
    })
    .unwrap()
}

#[test]
fn opening_does_not_read_existing_or_unchanged_content() {
    let dir = Sandbox::new();
    let mut history = dir.history();
    history.observe(None, |_, _| panic!("no observation"));
    history.observe(Some(10), |_, _| panic!("initial baseline"));
    history.observe(Some(10), |_, _| panic!("still unchanged"));
    assert!(history.capture.is_none());
    assert!(history.entries().is_empty());

    history.observe(Some(11), |_, previous| platform::Read::Retry(previous));
    assert!(!history.finish_capture());
    assert_eq!(history.sequence, Some(10));
    history.observe(Some(11), |current, previous| {
        assert_eq!((current, previous), (11, 10));
        platform::Read::Value(text("新复制的内容"))
    });
    assert!(history.finish_capture());
    assert_eq!(history.entries()[0].text, "新复制的内容");

    history.observe(Some(12), |_, _| {
        platform::Read::Value(text("清空前的待处理项"))
    });
    assert!(history.clear());
    assert!(!history.finish_capture());
    history.observe(Some(12), |_, _| panic!("baseline after clear"));
    assert!(history.entries().is_empty());
}

#[test]
fn pins_are_stable_and_recopy_moves_an_existing_item() {
    let dir = Sandbox::new();
    let mut history = dir.history();
    assert!(history.record(text("第一条")));
    assert!(history.record(text("第二条")));
    assert!(history.record(text("第三条")));
    assert!(history.toggle_pin(1));
    let first = history.entries()[0].copied_at;
    assert!(!history.record_at(Arc::new(text("第一条")), first));
    assert!(history.record(text("第二条")));
    let second = history.entries()[1].copied_at;
    assert!(!history.record_at(Arc::new(text("第二条")), second));
    let ids = |h: &History| h.entries().iter().map(|e| e.id).collect::<Vec<_>>();
    assert_eq!(ids(&history), vec![1, 2, 3]);
    assert!(history.toggle_pin(3));
    assert!(history.toggle_pin(1));
    assert_eq!(ids(&history), vec![3, 1, 2]);
    assert!(history.entries()[0].pinned);
    assert!(!history.entries()[1].pinned);
    assert!(history.remove(1));
    assert!(!history.remove(1));
    assert!(!history.toggle_pin(1));
    assert_eq!(ids(&history), vec![3, 2]);
    assert!(history.clear());
    assert!(!history.clear());
    assert!(history.entries().is_empty());
}

#[test]
fn search_preserves_full_text_and_all_file_names() {
    let dir = Sandbox::new();
    let value = format!("  测试\n{}EndOfDocument \r\n", "长".repeat(220));
    let entry = Entry::new(1, text(&value));
    assert!(entry.matches("  endofDOCUMENT "));
    assert!(entry.text.ends_with('…'));
    assert!(!entry.text.contains('\n'));
    assert_eq!(entry.full_text(), Some(value.as_str()));
    assert!(!format!("{entry:?}").contains("测试"));
    let paths = vec![dir.0.join("foo.png"), dir.0.join("子目录").join("bar.txt")];
    let entry = Entry::new(2, Content::Files(paths.clone()));
    assert_eq!(entry.files(), Some(paths.as_slice()));
    assert!(entry.matches("BaR.TxT"));
    assert!(entry.matches("子目录"));
    assert_eq!(entry.kind(), Kind::Files);
    assert!(entry.text.contains("2 个文件"));
}

#[test]
fn preview_refreshes_captions_without_translating_copied_text() {
    let copied = Entry::new(1, text("已固定"));
    assert!(matches!(
        copied.preview(),
        std::borrow::Cow::Borrowed("已固定")
    ));
    let mut image = Entry::new(2, sample_image());
    image.text = "old caption".into();
    assert_eq!(image.preview(), "图片 · 2 × 1");
    assert!(image.matches("图片"));
    assert!(!image.matches("old caption"));
}

#[test]
fn reject_sensitive_or_excessive_samples() {
    for sample in [
        "",
        " \n\t ",
        "a\0b",
        "012345",
        "ghp_example",
        "Authorization: Bearer sample",
        "password=example",
        "-----BEGIN PRIVATE KEY-----",
        "Aye1%&2jI4As!b6+",
    ] {
        assert!(!text(sample).acceptable());
    }
    assert!(text("这是一段普通文本").acceptable());
    assert!(text("https://example.org/Document-1").acceptable());
    assert!(platform::excluded_source("KeePassXC.exe"));
    assert!(platform::excluded_source("com.agilebits.onepassword7"));
    assert!(!platform::excluded_source("explorer.exe"));
    assert!(!text(&"a".repeat(MAX_TEXT + 1)).acceptable());
    assert!(!Content::Files(Vec::new()).acceptable());
    assert!(!Content::Files(vec![PathBuf::from("relative.txt")]).acceptable());
    assert!(!Content::Files(vec![std::env::temp_dir(); MAX_FILES + 1]).acceptable());
    #[cfg(windows)]
    for path in [r"\\server\share\a.png", r"C:\foo:stream", r"\\?\C:\example"] {
        assert!(!Content::Files(vec![PathBuf::from(path)]).acceptable());
    }
}

#[test]
fn image_round_trip_and_limits_are_checked_before_replay() {
    let entry = Entry::new(1, sample_image());
    assert_eq!(entry.kind(), Kind::Image);
    assert!(entry.matches("图片"));
    let pixels = decode_png(entry.png().unwrap()).unwrap();
    assert_eq!(entry.thumbnail(), Some((2, 1, &*pixels.bytes)));
    assert_eq!((pixels.width, pixels.height), (2, 1));
    assert_eq!(&*pixels.bytes, &[30, 50, 70, 255, 90, 100, 110, 128]);
    assert!(decode_png(b"invalid").is_err());
    assert!(decode_png(&vec![0; MAX_PNG + 1]).is_err());
    assert!(
        encode_image(arboard::ImageData {
            width: 1,
            height: 1,
            bytes: vec![255].into(),
        })
        .is_none()
    );
    for (width, height) in [(0, 1), (8193, 1), (8192, 8192), (usize::MAX, 88)] {
        assert!(!content::dimensions_allowed(width, height));
    }
}

#[test]
fn thumbnail_dimensions_and_payload_budget_are_bounded() {
    let image = encode_image(arboard::ImageData {
        width: 90,
        height: 60,
        bytes: vec![0x7f; 90 * 60 * 4].into(),
    })
    .unwrap();
    let entry = Entry::new(1, image);
    let (w, h, preview) = entry.thumbnail().unwrap();
    assert_eq!((w, h), (48, 32));
    assert_eq!(preview.len(), 48 * 32 * 4);

    let dir = Sandbox::new();
    let mut history = dir.history();
    let mut value = Entry::new(1, text(&"a".repeat(MAX_TEXT)));
    value.pinned = true;
    for i in 0..MAX_BYTES / MAX_TEXT {
        value.id = i as u64 + 1;
        history.entries.push(value.clone());
    }
    assert!(!history.record(text("超过总容量")));
    assert_eq!(history.entries().len(), MAX_BYTES / MAX_TEXT);
}

#[test]
fn retention_never_evicts_a_pin() {
    let dir = Sandbox::new();
    let mut history = dir.history();
    history.record(text("固定的内容"));
    history.toggle_pin(1);
    for i in 0..MAX_ENTRIES + 10 {
        history.record(text(&format!("记录 {i}")));
    }
    assert_eq!(history.entries().len(), MAX_ENTRIES);
    assert_eq!(history.entries()[0].id, 1);
    assert_eq!(history.entries()[1].id, MAX_ENTRIES as u64 + 11);
    assert_eq!(history.entries().last().unwrap().id, 13);
    for i in 1..MAX_PINS {
        assert!(history.toggle_pin(history.entries()[i].id));
    }
    assert!(!history.toggle_pin(history.entries()[MAX_PINS].id));
    assert_eq!(history.pinned_len(), MAX_PINS);
    assert!(history.last_error().is_some());
}

#[cfg(windows)]
#[test]
fn dib_is_decoded_without_a_bmp_file_header() {
    let mut bytes = vec![0; 44];
    bytes[..4].copy_from_slice(&40u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
    bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
    bytes[14..16].copy_from_slice(&24u16.to_le_bytes());
    bytes[40..43].copy_from_slice(&[3, 2, 1]);
    let pixels = content::decode_dib(&bytes).unwrap();
    assert_eq!(&*pixels.bytes, &[1, 2, 3, 255]);
    assert!(content::decode_dib(&bytes[..10]).is_none());
}

#[cfg(windows)]
#[test]
fn local_encrypted_history_survives_restart_and_clear() {
    let dir = Sandbox::new();
    let archive = dir.0.join(storage::FILE_NAME);
    let sample = "local clipboard history payload for roundtrip";
    {
        let mut history = dir.history();
        assert!(history.record(text(sample)));
        assert!(history.record(sample_image()));
        assert!(history.record(Content::Files(vec![dir.0.join("项目.txt")])));
        assert!(history.toggle_pin(2));
    }
    let bytes = fs::read(&archive).unwrap();
    assert!(
        !bytes
            .windows(sample.len())
            .any(|window| window == sample.as_bytes())
    );
    {
        let mut history = dir.history();
        assert_eq!(history.last_error(), None);
        assert_eq!(history.entries().len(), 3);
        assert!(history.entries()[0].pinned);
        assert_eq!(history.entries()[0].kind(), Kind::Image);
        assert!(history.entries()[1].matches("项目.txt"));
        assert_eq!(history.entries()[2].full_text(), Some(sample));
        assert!(history.record(text("new value")));
        assert_eq!(history.entries()[1].id, 4);
    }
    {
        let mut history = dir.history();
        assert_eq!(history.entries().len(), 4);
        assert!(history.clear());
    }
    assert!(!archive.exists());
}

#[cfg(windows)]
#[test]
fn unreadable_archive_is_not_overwritten_without_clear() {
    let dir = Sandbox::new();
    let archive = dir.0.join(storage::FILE_NAME);
    fs::write(&archive, b"not an archive").unwrap();
    {
        let mut history = dir.history();
        assert!(history.last_error().is_some());
        history.record(text("unrelated"));
        history.remove(1);
        assert!(history.last_error().is_some());
    }
    assert_eq!(fs::read(&archive).unwrap(), b"not an archive");
    {
        let mut history = dir.history();
        history.clear();
        assert!(history.last_error().is_none());
    }
    assert!(!archive.exists());
}
