use super::*;
use crate::toolkit::Output;

// Construct but never poll the OS tasks. Test replies below use synthetic values only.
fn qr(name: &str, mode: usize) -> Panel {
    let mut panel = Panel::default();
    let _ = panel.open("qr-code", name);
    let _ = panel.update(Msg::Mode(mode));
    panel
}

fn respond(panel: &mut Panel, result: Result<&str, &str>) {
    let ticket = panel.revision;
    let _ = panel.update(Msg::WifiReady(
        ticket,
        result.map(str::to_owned).map_err(str::to_owned),
    ));
}

#[test]
fn entering_wifi_auto_fills_only_a_blank_name_and_never_reads_the_password() {
    for mode in [1, 2] {
        let mut panel = qr("", mode);
        assert!(panel.wifi.pending == Some(Read::Automatic));
        respond(&mut panel, Ok(" Guest Wi-Fi "));
        assert_eq!(panel.inputs[0].content.text(), " Guest Wi-Fi ");
        assert!(!panel.wifi_pending() && panel.extra.is_empty());
        assert_eq!(panel.busy, mode == 2);
        assert_eq!(panel.can_read_wifi(Read::Password), mode == 1);
        let _ = panel.update(Msg::Mode(0));
        assert!(panel.inputs[0].vacant());

        let manual = qr("Guest", mode);
        assert!(!manual.wifi_pending());
        assert_eq!(manual.inputs[0].content.text(), "Guest");
    }
}

#[test]
fn manual_edits_beat_late_system_replies_and_never_get_overwritten_by_password_lookup() {
    let mut panel = qr("", 1);
    let ticket = panel.revision;
    let _ = panel.update(Msg::NetworkName("手动名称".into()));
    let _ = panel.update(Msg::WifiReady(ticket, Ok("迟到的网络".into())));
    assert_eq!(panel.inputs[0].content.text(), "手动名称");
    let _ = panel.update(Msg::ReadPassword);
    assert!(panel.wifi.pending == Some(Read::Password));
    let ticket = panel.revision;
    let _ = panel.update(Msg::Extra("manual".into()));
    let _ = panel.update(Msg::WifiReady(ticket, Ok("late".into())));
    let _ = panel.update(Msg::ReadPassword);
    assert!(!panel.wifi_pending());
    assert_eq!(panel.extra, "manual");
}

#[test]
fn lookup_failure_allows_explicit_retry_and_manual_password_entry() {
    let mut panel = qr("", 1);
    respond(&mut panel, Err("未授权"));
    assert_eq!(panel.feedback, Some(Err("未授权".into())));
    let _ = panel.update(Msg::ReadNetwork);
    assert!(panel.wifi.pending == Some(Read::Network));
    respond(&mut panel, Ok("示例网络"));
    let _ = panel.update(Msg::ReadPassword);
    respond(&mut panel, Err("无可用密码"));
    assert!(panel.extra.is_empty());
    assert_eq!(panel.inputs[0].content.text(), "示例网络");
    let _ = panel.update(Msg::Extra("typed".into()));
    let _ = panel.update(Msg::Run);
    assert!(panel.busy && panel.feedback.is_none());
}

#[test]
fn changing_network_discards_system_password_and_previous_qr() {
    let mut panel = qr("Guest", 1);
    let _ = panel.update(Msg::ReadPassword);
    respond(&mut panel, Ok("sample-only"));
    assert!(panel.busy && panel.wifi.system_password);
    let ticket = panel.revision;
    let output = Output::generate("qr-code", "Guest", &panel.extra, 1).unwrap();
    let _ = panel.update(Msg::Ready(ticket, Ok(output.clone())));
    assert!(panel.output.image.is_some());
    let _ = panel.update(Msg::NetworkName("Guest 2".into()));
    let _ = panel.update(Msg::Ready(ticket, Ok(output)));
    assert!(panel.extra.is_empty() && panel.output.image.is_none());
}

#[test]
fn failed_network_refresh_drops_the_previous_system_password_and_preview() {
    let mut panel = qr("Guest", 1);
    let _ = panel.update(Msg::ReadPassword);
    respond(&mut panel, Ok("test-only"));
    assert!(panel.has_wifi_password());
    let output = Output::generate("qr-code", "Guest", &panel.extra, 1).unwrap();
    let _ = panel.update(Msg::Ready(panel.revision, Ok(output)));
    let _ = panel.update(Msg::ReadNetwork);
    respond(&mut panel, Err("未连接"));
    assert!(!panel.has_wifi_password() && !panel.wifi.system_password);
    assert!(panel.output.image.is_none());
}

#[test]
fn switching_clearing_and_closing_discard_pending_secrets() {
    for msg in [Some(Msg::Mode(2)), Some(Msg::Clear), None] {
        let mut panel = qr("Guest", 1);
        let _ = panel.update(Msg::ReadPassword);
        let reply = Msg::WifiReady(panel.revision, Ok("fake-password".into()));
        assert!(!format!("{reply:?}").contains("fake-password"));
        if let Some(msg) = msg {
            let _ = panel.update(msg);
        } else {
            panel.close();
        }
        let _ = panel.update(reply);
        assert!(panel.extra.is_empty() && !panel.wifi_pending());
    }
}
