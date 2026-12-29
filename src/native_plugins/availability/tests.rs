use super::*;
use crate::native_plugins::{Msg, Panel, SAMPLE, install_sample};

fn record(version: &str) -> String {
    serde_json::json!({
        "digest": "a".repeat(64),
        "id": SAMPLE,
        "permissions": [],
        "runtime": "wasm",
        "source": "rtools-v1",
        "version": version,
    })
    .to_string()
}

#[test]
fn disabling_a_market_plugin_blocks_cached_runs_pins_and_refreshed_entries() {
    let root = tempfile::tempdir().unwrap();
    install_sample(root.path()).unwrap();
    let dir = root.path().join(SAMPLE);
    let marker = dir.join(MARKER);
    fs::create_dir(&marker).unwrap();
    fs::write(marker.join(RECEIPT), record("1.0.0")).unwrap();
    let mut panel = Panel::new(rtools_wasm::discover(root.path()));
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    let cached = panel.current().unwrap().availability.clone();
    assert_eq!(cached.run(&dir, "hello").unwrap(), "HELLO");

    let disabled = marker.join("disabled");
    fs::create_dir(&disabled).unwrap();
    assert!(cached.run(&dir, "hello").is_err());
    let _ = panel.update(Msg::Catalog(Ok(rtools_wasm::discover(root.path()))));
    assert!(panel.entries().is_empty());
    assert!(panel.current().is_none());
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    assert!(panel.current().is_none());
    assert!(panel.notice.unwrap().contains("停用"));

    fs::remove_dir(&disabled).unwrap();
    assert_eq!(cached.run(&dir, "ok").unwrap(), "OK");
    fs::write(&disabled, b"invalid").unwrap();
    assert!(Availability::read(&dir).is_none());
}

#[test]
fn invalid_or_replaced_market_records_never_fall_back_to_a_cached_plugin() {
    let root = tempfile::tempdir().unwrap();
    install_sample(root.path()).unwrap();
    let dir = root.path().join(SAMPLE);
    let manual = Availability::read(&dir).unwrap();
    let marker = dir.join(MARKER);
    fs::create_dir(&marker).unwrap();
    assert!(Availability::read(&dir).is_none());
    let receipt = marker.join(RECEIPT);
    let valid = record("1.0.0");
    for invalid in [
        "{}".into(),
        valid.replace(SAMPLE, "other-id"),
        valid.replace("wasm", "js"),
        valid.replace("[]", r#"["clipboard"]"#),
        record("1.0"),
        "x".repeat(MAX_RECORD as usize + 1),
    ] {
        fs::write(&receipt, invalid).unwrap();
        assert!(Availability::read(&dir).is_none());
    }
    fs::write(&receipt, valid).unwrap();
    assert!(manual.run(&dir, "").is_err());
    let enabled = Availability::read(&dir).unwrap();
    fs::write(&receipt, record("1.0.1")).unwrap();
    assert!(enabled.run(&dir, "").is_err());
    fs::remove_file(&receipt).unwrap();
    fs::remove_dir(&marker).unwrap();
    assert!(enabled.run(&dir, "").is_err());
}

#[test]
fn interrupted_transaction_is_not_a_plugin() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join(".rtools-transactions-v1");
    install_sample(&workspace).unwrap();
    assert!(
        Panel::new(rtools_wasm::discover(root.path()))
            .entries()
            .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn linked_state_is_not_trusted_even_when_the_target_is_missing() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    install_sample(root.path()).unwrap();
    let dir = root.path().join(SAMPLE);
    let marker = dir.join(MARKER);
    symlink("missing", &marker).unwrap();
    assert!(Availability::read(&dir).is_none());
    fs::remove_file(&marker).unwrap();
    fs::create_dir(&marker).unwrap();
    let receipt = marker.join(RECEIPT);
    let outside = root.path().join("outside");
    fs::write(&outside, record("1.0.0")).unwrap();
    symlink(&outside, &receipt).unwrap();
    assert!(Availability::read(&dir).is_none());
    fs::remove_file(&receipt).unwrap();
    fs::write(&receipt, record("1.0.0")).unwrap();
    symlink("missing", marker.join("disabled")).unwrap();
    assert!(Availability::read(&dir).is_none());
}
