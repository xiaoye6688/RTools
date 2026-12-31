use super::*;

fn sample() -> Panel {
    let mut panel = Panel::default();
    let _ = panel.open("qr-code", "保留的输入");
    let _ = panel.update(Msg::ReadQr);
    let _ = panel.captured(Ok(vec![]));
    assert!(panel.busy);
    panel
}

#[test]
fn results_stay_local_and_can_generate_a_new_code_on_request() {
    let mut panel = sample();
    let text = "https://example.org/本地测试";
    let _ = panel.update(Msg::QrScanned(panel.revision, None, Ok(text.into())));
    assert!(panel.copy_ready());
    assert_eq!(panel.preview.text(), text);
    let _ = panel.update(Msg::GenerateQr);
    assert!(panel.reader.is_none() && panel.busy && panel.mode == 0);
    assert_eq!(panel.inputs[0].content.text(), text);
}

#[test]
fn wifi_payload_is_hidden_and_never_reused_as_plain_text() {
    let mut panel = sample();
    let fake = "\u{feff}  wifi:T:WPA;S:Sample;P:demo-only;;";
    let result = Msg::QrScanned(panel.revision, None, Ok(fake.into()));
    assert!(!format!("{result:?}").contains("demo-only"));
    let _ = panel.update(result);
    assert!(panel.private_qr() && !panel.copy_ready() && panel.preview.is_empty());
    assert!(panel.copy_action().is_none());
    let _ = panel.update(Msg::RevealQr);
    assert!(panel.copy_ready());
    assert!(panel.copy_action().is_some());
    assert_eq!(panel.preview.text(), fake);
    let _ = panel.update(Msg::GenerateQr);
    assert!(panel.reader.is_some());
    let _ = panel.update(Msg::RevealQr);
    assert!(!panel.copy_ready() && panel.preview.is_empty());
    let _ = panel.update(Msg::Clear);
    assert!(panel.output.text.is_empty() && !panel.private_qr());
}

#[test]
fn close_drops_private_results_and_ignores_a_late_scan() {
    let mut panel = sample();
    let ticket = panel.revision;
    let _ = panel.update(Msg::QrScanned(
        ticket,
        None,
        Ok("WIFI:S:Sample;P:demo;;".into()),
    ));
    assert!(panel.private_qr());
    panel.close();
    let _ = panel.update(Msg::QrScanned(ticket, None, Ok("late".into())));
    assert!(panel.reader.is_none() && panel.output.text.is_empty() && !panel.private_qr());
}

#[test]
fn leaving_reader_restores_draft_and_rejects_outdated_replies() {
    let mut panel = sample();
    let old = panel.revision;
    let _ = panel.update(Msg::Mode(0));
    let _ = panel.update(Msg::QrScanned(old, None, Ok("stale".into())));
    assert!(panel.reader.is_none() && panel.output.text.is_empty());
    assert_eq!(panel.inputs[0].content.text(), "保留的输入");
}

#[test]
fn screen_scan_from_any_generator_keeps_the_draft_and_drops_the_password() {
    let text = "https://example.org/local";
    let png = rtools_tools::qr_png(text).unwrap();
    for mode in 0..=2 {
        let mut panel = Panel::default();
        let _ = panel.open("qr-code", "draft");
        let _ = panel.update(Msg::Mode(mode));
        if mode == 1 {
            let _ = panel.update(Msg::Extra("demo-only".into()));
        }
        let _ = panel.captured(Ok(png.clone()));
        assert!(panel.busy && panel.reader.is_none());
        let _ = panel.update(Msg::QrScanned(
            panel.revision,
            None,
            rtools_tools::read_qr_png_or_jpeg(&png),
        ));
        assert_eq!(panel.recognized_qr(), Some(text));
        assert!(!panel.restore_screenshot());
        assert!(panel.extra.is_empty());
        let _ = panel.update(Msg::Mode(mode));
        assert_eq!(panel.inputs[0].content.text(), "draft");
    }
}

#[test]
fn cancelled_or_unreadable_scan_keeps_the_wifi_form_and_generated_image() {
    let mut panel = Panel::default();
    let _ = panel.smoke_wifi();
    let qr = Output::generate("qr-code", &panel.inputs[0].content.text(), &panel.extra, 1);
    let _ = panel.update(Msg::Ready(panel.revision, qr));
    let original = panel.output.image.as_ref().unwrap().1.clone();
    let _ = panel.captured(Err("取消".into()));
    assert!(panel.copy_ready() && panel.has_wifi_password());
    let _ = panel.captured(Ok(vec![]));
    assert!(!panel.copy_ready());
    let _ = panel.update(Msg::QrScanned(panel.revision, None, Err("无法识别".into())));
    assert!(panel.reader.is_none() && panel.copy_ready() && panel.has_wifi_password());
    assert!(Arc::ptr_eq(
        &original,
        &panel.output.image.as_ref().unwrap().1
    ));
    assert!(matches!(panel.feedback, Some(Err(_))));
}

#[test]
fn failed_rescan_preserves_the_previous_private_result_and_path() {
    let mut panel = sample();
    let fake = "WIFI:S:Sample;P:demo;;";
    let _ = panel.update(Msg::QrScanned(panel.revision, None, Ok(fake.into())));
    panel.reader.as_mut().unwrap().path = "previous.png".into();
    let _ = panel.captured(Ok(vec![]));
    let _ = panel.update(Msg::QrScanned(panel.revision, None, Err("无法识别".into())));
    assert_eq!(panel.reader.as_ref().unwrap().path, "previous.png");
    assert_eq!(panel.output.text, fake);
    assert!(panel.private_qr() && !panel.copy_ready() && panel.preview.is_empty());
    let _ = panel.captured(Ok(vec![]));
    let _ = panel.update(Msg::QrScanned(panel.revision, None, Ok("new".into())));
    assert_eq!(panel.recognized_qr(), Some("new"));
    assert!(panel.reader.as_ref().unwrap().path.is_empty());
}

#[test]
fn dropping_an_unreadable_image_keeps_the_previous_result_until_retry() {
    let mut panel = sample();
    let _ = panel.update(Msg::QrScanned(panel.revision, None, Ok("original".into())));
    let _ = panel.dropped("failed.png".into());
    assert!(panel.busy && panel.copy_action().is_none());
    assert_eq!(panel.output.text, "original");
    let _ = panel.update(Msg::QrScanned(
        panel.revision,
        Some("failed.png".into()),
        Err("无法识别".into()),
    ));
    assert_eq!(panel.recognized_qr(), Some("original"));
    assert!(panel.reader.as_ref().unwrap().path.is_empty());
    let _ = panel.dropped("good.png".into());
    let _ = panel.update(Msg::QrScanned(
        panel.revision,
        Some("good.png".into()),
        Ok("replacement".into()),
    ));
    assert_eq!(panel.recognized_qr(), Some("replacement"));
    assert_eq!(panel.reader.as_ref().unwrap().path, "good.png");
}

#[test]
fn toolbar_scan_only_accepts_an_image_and_preserves_it_for_escape() {
    let mut panel = Panel::default();
    let _ = panel.open("qr-code", "draft");
    assert!(panel.read_captured_qr(Output::default()).is_none());
    assert_eq!(panel.inputs[0].content.text(), "draft");
    let png = rtools_tools::qr_png("example").unwrap();
    let _ = panel
        .read_captured_qr(Output::png(png.clone(), true).unwrap())
        .unwrap();
    let _ = panel.update(Msg::QrRead(panel.revision, Ok("example".into())));
    assert_eq!(panel.recognized_qr(), Some("example"));
    assert!(panel.restore_screenshot());
    assert_eq!(*panel.screenshot_bytes().unwrap(), png);
}

#[test]
fn screenshot_to_qr_uses_original_bytes_without_clipboard_or_disk() {
    let mut panel = Panel::default();
    let _ = panel.open("screenshot", "");
    let text = "RTools · 测试";
    let png = rtools_tools::qr_png(text).unwrap();
    let output = Output::png(png, true);
    let _ = panel.update(Msg::Ready(panel.revision, output));
    let data = panel.screenshot_bytes().unwrap();
    let _ = panel.read_screenshot().unwrap();
    let ticket = panel.revision;
    let _ = panel.update(Msg::QrRead(
        ticket,
        rtools_tools::read_qr_png_or_jpeg(&data),
    ));
    assert_eq!(panel.output.text, text);
    assert!(panel.restore_screenshot());
    assert!(Arc::ptr_eq(&data, &panel.screenshot_bytes().unwrap()));
    let _ = panel.read_screenshot().unwrap();
    let _ = panel.update(Msg::QrRead(panel.revision, Err("无法识别".into())));
    assert!(panel.restore_screenshot());
    assert!(Arc::ptr_eq(&data, &panel.screenshot_bytes().unwrap()));
    let _ = panel.read_screenshot().unwrap();
    let ticket = panel.revision;
    assert!(panel.restore_screenshot());
    let _ = panel.update(Msg::QrRead(ticket, Ok("stale".into())));
    assert!(panel.output.image.is_some() && panel.reader.is_none());
}
