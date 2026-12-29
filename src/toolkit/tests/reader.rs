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
    let _ = panel.update(Msg::QrRead(panel.revision, Ok(text.into())));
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
    let result = Msg::QrRead(panel.revision, Ok(fake.into()));
    assert!(!format!("{result:?}").contains("demo-only"));
    let _ = panel.update(result);
    assert!(panel.private_qr() && !panel.copy_ready() && panel.preview.is_empty());
    let _ = panel.update(Msg::RevealQr);
    assert!(panel.copy_ready());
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
    let _ = panel.update(Msg::QrRead(ticket, Ok("WIFI:S:Sample;P:demo;;".into())));
    assert!(panel.private_qr());
    panel.close();
    let _ = panel.update(Msg::QrRead(ticket, Ok("late".into())));
    assert!(panel.reader.is_none() && panel.output.text.is_empty() && !panel.private_qr());
}

#[test]
fn leaving_reader_restores_draft_and_rejects_outdated_replies() {
    let mut panel = sample();
    let old = panel.revision;
    let _ = panel.update(Msg::Mode(0));
    let _ = panel.update(Msg::QrRead(old, Ok("stale".into())));
    assert!(panel.reader.is_none() && panel.output.text.is_empty());
    assert_eq!(panel.inputs[0].content.text(), "保留的输入");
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
