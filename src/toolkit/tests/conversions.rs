use super::*;

#[test]
fn decoded_text_matching_ui_labels_is_preserved() {
    for label in ["取消", "JSON 格式正确", "两段文本一致"] {
        let mut panel = Panel::default();
        let _ = panel.open("json-format", label);
        let _ = panel.update(Msg::Mode(4));
        finish(&mut panel);
        assert_eq!(panel.output.text, label);
        assert_eq!(panel.preview.text(), label);
    }
}

fn finish(panel: &mut Panel) {
    let input = panel.inputs[0].content.text();
    let result = Output::generate(&panel.id, &input, &panel.extra, panel.mode);
    let _ = panel.update(Msg::Ready(panel.revision, result));
    assert!(!panel.busy);
    assert!(panel.feedback.is_none());
}

#[test]
fn json_reuses_whole_documents_with_the_expected_direction() {
    let input = r#"{"a":[20000000000000000001,"中文"],"a":2}"#;
    let mut panel = Panel::default();
    let _ = panel.open("json-format", input);
    finish(&mut panel);
    let pretty = panel.output.text.clone();
    let _ = panel.update(Msg::Reverse);
    assert_eq!(panel.mode, 1);
    assert_eq!(panel.inputs[0].content.text(), pretty);
    finish(&mut panel);
    assert_eq!(panel.output.text, input);
    let _ = panel.update(Msg::Reverse);
    assert_eq!(panel.mode, 0);
    let _ = panel.update(Msg::Mode(3));
    finish(&mut panel);
    let _ = panel.update(Msg::Reverse);
    assert_eq!(panel.mode, 4);
    finish(&mut panel);
    assert_eq!(panel.output.text, input);
    for mode in [2, 5, 6, 7, 8, 9] {
        let _ = panel.update(Msg::Mode(mode));
        assert!(panel.reverse_mode().is_none());
    }
}

#[test]
fn timestamp_round_trip_keeps_units_offsets_and_zone_preference() {
    for (mode, time) in [(1, "-1234567"), (2, "1704067200123"), (2, "1")] {
        let mut panel = Panel::default();
        let _ = panel.open("timestamp", time);
        let _ = panel.update(Msg::Extra("Asia/Shanghai".into()));
        let _ = panel.update(Msg::Mode(mode));
        finish(&mut panel);
        let _ = panel.update(Msg::Reverse);
        assert_eq!(panel.mode, mode + 2);
        finish(&mut panel);
        assert_eq!(panel.output.text, time);
        let _ = panel.update(Msg::Mode(5));
        finish(&mut panel);
        assert!(
            panel
                .output
                .parts
                .iter()
                .any(|(title, _)| title == "Asia/Shanghai")
        );
    }
}

#[test]
fn summary_rows_copy_only_the_value_from_the_same_snapshot() {
    let time = Output::generate("timestamp", "1704067200123", "", 0).unwrap();
    assert_eq!(time.parts.len(), 4);
    assert_eq!(time.parts[2].1, "1704067200");
    assert_eq!(time.parts[3].1, "1704067200123");
    let color = Output::generate("color-picker", "#0d716b", "", 0).unwrap();
    assert_eq!(color.parts.len(), 5);
    assert_eq!(color.parts[0].1, "#0D716B");
    for (i, (_, value)) in color.parts.iter().enumerate() {
        assert_eq!(*value, run("color-picker", "#0d716b", "", i + 1).unwrap());
    }
}

#[test]
fn contrast_uses_default_white_and_swaps_against_the_chosen_background() {
    let mut panel = Panel::default();
    let _ = panel.open("color-picker", "#000");
    let _ = panel.update(Msg::Mode(6));
    finish(&mut panel);
    let _ = panel.update(Msg::SwapColors);
    assert_eq!(panel.inputs[0].content.text(), "#FFFFFF");
    assert_eq!(panel.extra, "#000");
    finish(&mut panel);
    assert!(panel.output.text.contains("21.00"));
    let _ = panel.update(Msg::Mode(1));
    let _ = panel.update(Msg::Mode(6));
    assert_eq!(panel.extra, "#000");
    let _ = panel.update(Msg::Clear);
    assert!(panel.extra.is_empty() && panel.output.swatch.is_none());
}

#[test]
fn calculator_only_chains_numbers_and_can_reverse_chinese_money() {
    let mut panel = Panel::default();
    let _ = panel.open("calculator", "(3 + 4) * 6");
    finish(&mut panel);
    let _ = panel.update(Msg::Reuse);
    assert_eq!(panel.inputs[0].content.text(), "42");
    let _ = panel.update(Msg::Example("12345.67"));
    let _ = panel.update(Msg::Mode(2));
    finish(&mut panel);
    let _ = panel.update(Msg::Reverse);
    assert_eq!(panel.mode, 3);
    finish(&mut panel);
    assert_eq!(panel.output.text, "12345.67");
}

#[test]
fn clearing_one_side_cancels_only_its_pending_import() {
    let mut panel = Panel::default();
    let _ = panel.open("file-compare", "");
    let left = panel.reserve(0);
    let right = panel.reserve(1);
    let _ = panel.update(Msg::ClearSide(0));
    let _ = panel.update(Msg::Loaded(0, left, Some("a".into()), Ok("old".into())));
    let _ = panel.update(Msg::Loaded(1, right, Some("b".into()), Ok("keep".into())));
    assert!(panel.inputs[0].vacant());
    assert_eq!(panel.inputs[1].content.text(), "keep");
    let _ = panel.dropped("next.txt".into());
    assert!(panel.inputs[0].pending.is_some());
}
