use super::*;
use crate::plugins::catalog::discover_in;
use rtools_market::Runtime;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

fn fixture() -> (TempDir, Panel, Vec<Listing>) {
    let profile = tempdir().unwrap();
    let js = profile.path().join("plugins");
    let wasm = profile.path().join("wasm-plugins");
    for item in rtools_market::bundled().unwrap() {
        rtools_market::install(
            &item,
            if item.runtime == Runtime::Js {
                &js
            } else {
                &wasm
            },
        )
        .unwrap();
    }
    let panel = Panel::with_plugins(discover_in(&js, &wasm));
    let mut catalog: Value =
        serde_json::from_slice(include_bytes!("../../../crates/market/seed/catalog.json")).unwrap();
    for record in catalog["plugins"].as_array_mut().unwrap() {
        record["version"] = json!("1.1.0");
        if record["id"] == "text-stats" {
            record["permissions"] = json!(["clipboard"]);
        }
    }
    let items = rtools_market::parse_catalog(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    (profile, panel, items)
}

#[test]
fn scheduler_skips_disabled_and_active_plugins_and_new_rights() {
    let (_profile, mut panel, items) = fixture();
    let _ = panel.update(Msg::Scheduled);
    assert!(!panel.checking);
    let _ = panel.update(Msg::AutoUpdate(true));
    assert!(panel.auto_update && panel.checking);
    let jobs = panel.candidates(&items);
    assert_eq!(jobs.len(), 2);
    assert!(jobs.iter().all(|j| j.item.id != "text-stats"));
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    assert!(panel.active_item().is_some());
    let jobs = panel.candidates(&items);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].item.id, "tag-dedupe");
    for p in &mut panel.local {
        p.state = State::Disabled;
    }
    let _ = panel.update(Msg::Available(Ok(items)));
    assert!(!panel.checking && panel.updating.is_empty());
    let _ = panel.update(Msg::Scheduled);
    assert!(!panel.checking);
}

#[test]
fn failed_plugin_does_not_stop_other_updates() {
    let (_profile, mut panel, items) = fixture();
    let jobs = panel.candidates(&items);
    let mut calls = 0;
    let result = run_batch(&jobs, |_| {
        calls += 1;
        if calls == 1 {
            Err("本地文件有变更".into())
        } else {
            Ok(())
        }
    });
    assert_eq!(calls, 2);
    assert!(result.contains("自动更新 1") && result.contains("有变更"));
    panel.auto_update = true;
    panel.checking = true;
    let _ = panel.update(Msg::Available(Ok(items)));
    assert_eq!(panel.updating.len(), 2);
    let _ = panel.open(Some("plugin:tag-dedupe"));
    assert!(panel.active_item().is_none());
    let _ = panel.open(Some("plugin:text-stats"));
    assert!(panel.active_item().is_some());
    let _ = panel.update(Msg::Checked(Err("超时".into())));
    assert!(panel.updating.is_empty() && !panel.checking);
    assert_eq!(panel.entries().len(), 3);
}

#[test]
fn manual_check_shows_permission_change_and_never_installs_in_background() {
    let (_profile, mut panel, items) = fixture();
    let item = items.iter().find(|i| i.id == "text-stats").unwrap();
    let dir = panel.local_plugin(item).unwrap().dir.clone();
    let before = managed::inspect(&dir).unwrap().unwrap();
    let _ = panel.update(Msg::ShowUpdate(dir.clone()));
    assert!(panel.checking && panel.updating.is_empty());
    let report = check_versions(items.clone(), panel.local.clone());
    let _ = panel.update(Msg::Checked(Ok(report)));
    let Page::Details(index) = panel.page else {
        panic!("未打开升级详情")
    };
    assert_eq!(panel.listing(index), Some(item));
    assert!(panel.permission_change(item) && panel.can_install(item));
    assert_eq!(managed::inspect(&dir).unwrap(), Some(before));
    let _ = panel.view();
}

#[test]
fn late_check_never_replaces_an_open_detail() {
    let (_profile, mut panel, items) = fixture();
    let _ = panel.update(Msg::CheckUpdates);
    panel.market = Some(rtools_market::bundled().unwrap());
    let _ = panel.update(Msg::Market);
    let _ = panel.update(Msg::Details(0));
    let before = panel.listing(0).unwrap().clone();
    let report = check_versions(items, panel.local.clone());
    let _ = panel.update(Msg::Checked(Ok(report)));
    assert!(matches!(panel.page, Page::Details(0)));
    assert_eq!(panel.listing(0).unwrap(), &before);
}
