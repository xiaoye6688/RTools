mod conversions;
mod interaction;
mod reader;

use super::files::{read_text, save_png};
use iced::widget::text_editor::Edit;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

#[test]
fn text_import_preserves_line_endings_and_bounds_memory() {
    assert_eq!(
        read_text("\u{feff}一\r\n二\n".as_bytes()).unwrap(),
        "一\r\n二\n"
    );
    assert!(read_text(&b"a\0b"[..]).is_err());
    assert!(read_text(&[0xff][..]).is_err());
    assert!(read_text(std::io::repeat(b'a')).is_err());
}

#[test]
fn concurrent_file_imports_keep_drop_order() {
    let mut panel = Panel::default();
    let _ = panel.open("file-compare", "");
    let _ = panel.dropped("old.txt".into());
    let _ = panel.dropped("new.txt".into());
    let first = panel.inputs[0].pending.unwrap();
    let second = panel.inputs[1].pending.unwrap();
    let _ = panel.update(Msg::Loaded(
        1,
        second,
        Some("new.txt".into()),
        Ok("乙".into()),
    ));
    assert!(!panel.busy);
    let _ = panel.update(Msg::Loaded(
        0,
        first,
        Some("old.txt".into()),
        Ok("甲".into()),
    ));
    assert_eq!(panel.inputs[0].content.text(), "甲");
    assert_eq!(panel.inputs[1].content.text(), "乙");
    assert!(panel.busy);
    let _ = panel.update(Msg::Swap);
    assert_eq!(panel.inputs[0].content.text(), "乙");
}

#[test]
fn successful_second_import_does_not_hide_the_first_error() {
    let mut panel = Panel::default();
    let _ = panel.open("file-compare", "");
    let first = panel.reserve(0);
    let second = panel.reserve(1);
    let _ = panel.update(Msg::Loaded(
        0,
        first,
        Some("bad.txt".into()),
        Err("格式错误".into()),
    ));
    let _ = panel.update(Msg::Loaded(
        1,
        second,
        Some("new.txt".into()),
        Ok("乙".into()),
    ));
    assert!(matches!(panel.feedback, Some(Err(_))));
    assert_eq!(panel.inputs[1].content.text(), "乙");
    assert!(!panel.busy);
}

#[test]
fn editing_or_closing_invalidates_pending_data() {
    let mut panel = Panel::default();
    let _ = panel.open("qr-code", "My Network");
    let _ = panel.update(Msg::Mode(1));
    let _ = panel.update(Msg::Extra("hidden-key".into()));
    assert!(!format!("{:?}", Msg::Extra("hidden-key".into())).contains("hidden-key"));
    let ticket = panel.reserve(0);
    let _ = panel.update(Msg::Edit(0, Action::Edit(Edit::Insert('z'))));
    let _ = panel.update(Msg::Loaded(0, ticket, None, Ok("stale".into())));
    assert_eq!(panel.inputs[0].content.text(), "My Networkz");
    let previous = panel.revision;
    panel.close();
    let _ = panel.update(Msg::Ready(
        previous,
        Ok(Output {
            text: "stale".into(),
            ..Output::default()
        }),
    ));
    assert!(panel.inputs[0].vacant());
    assert!(panel.extra.is_empty());
    assert!(panel.output.text.is_empty());
}

#[test]
fn results_allow_selection_without_editing() {
    let mut panel = Panel::default();
    let _ = panel.open("calculator", "6 * 7");
    let result = Output::generate("calculator", "6 * 7", "", 0);
    let _ = panel.update(Msg::Ready(panel.revision, result));
    let _ = panel.update(Msg::Select(Action::SelectAll));
    let _ = panel.update(Msg::Select(Action::Edit(Edit::Delete)));
    assert_eq!(panel.preview.selection().as_deref(), Some("42"));
    assert_eq!(panel.output.text, "42");
}

#[test]
fn keypad_edits_the_focused_expression_and_examples_are_valid() {
    let mut panel = Panel::default();
    let _ = panel.open("calculator", "");
    for key in ["1", "2", "×", "5", "退格", "3"] {
        let _ = panel.update(Msg::Keypad(key));
    }
    let expression = panel.inputs[0].content.text();
    assert_eq!(expression, "12×3");
    assert_eq!(run("calculator", &expression, "", 0).unwrap(), "36");
    for (sample, mode) in [
        ("sqrt(144) + 2^3", 0),
        ("5斤转公斤", 0),
        ("5 kg to lb", 0),
        ("2024-01-31 + 1 个月", 0),
        ("2024-01-31 + 1 month", 0),
        ("255 to hex", 0),
        ("sin(30)", 1),
        ("一万二千三百四十五点六七", 2),
        ("一万二千三百四十五点六七", 3),
    ] {
        assert!(run("calculator", sample, "", mode).is_ok(), "{sample}");
    }
}

#[test]
fn save_uses_the_original_and_rejects_overwrites() {
    assert!(save_png("relative.png", &[]).is_err());
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("rtools-截图 {}-{suffix}.png", std::process::id()));
    let raw = qr_png_for("ztools", "", 0).unwrap();
    assert!(save_png_path(path.with_extension("jpg"), &raw).is_err());
    save_png_path(path.with_extension(""), &raw).unwrap();
    let second = save_png(&format!("  \"{}\" ", path.display()), b"replacement");
    let saved = std::fs::read(&path);
    std::fs::remove_file(path).unwrap();
    assert!(second.is_err());
    assert_eq!(saved.unwrap(), raw);
}

#[test]
fn qr_preview_keeps_copyable_png_and_is_discarded_on_close() {
    let mut panel = Panel::default();
    let _ = panel.open("qr-code", "ztools");
    let result = Output::generate("qr-code", "ztools", "", 0);
    let _ = panel.update(Msg::Ready(panel.revision, result));
    let (_, image) = panel.output.image.as_ref().unwrap();
    assert!(image.starts_with(b"\x89PNG"));
    panel.close();
    assert!(panel.output.image.is_none());
}
