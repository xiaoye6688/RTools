use super::*;

#[test]
fn sample_is_optional_and_never_overwrites_an_existing_directory() {
    let dir = tempfile::tempdir().unwrap();
    assert!(rtools_wasm::discover(dir.path()).is_empty());
    let plugin = dir.path().join(SAMPLE);
    fs::create_dir(&plugin).unwrap();
    let existing = plugin.join("plugin.json");
    fs::write(&existing, b"existing").unwrap();
    assert!(install_sample(dir.path()).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"existing");
    assert!(!plugin.join("plugin.wasm").exists());
}

#[test]
fn installed_sample_can_be_opened_from_pins_and_executed_offline() {
    let dir = tempfile::tempdir().unwrap();
    install_sample(dir.path()).unwrap();
    let plugins = rtools_wasm::discover(dir.path());
    assert_eq!(plugins.len(), 1);
    let mut panel = Panel::new(vec![]);
    let catalog = Msg::Catalog(Ok(plugins));
    assert!(catalog.changes_catalog());
    let _ = panel.update(catalog);
    let entries = panel.entries();
    assert_eq!(entries[0].target, "wasm:ascii-uppercase");
    let _ = panel.open(Some(&entries[0].target));
    assert_eq!(panel.active_item(), entries.first());
    assert_eq!(
        rtools_wasm::run(&panel.current().unwrap().dir, "aБ你好！").unwrap(),
        "AБ你好！"
    );
    assert!(panel.output.is_none());
    let _ = panel.open(Some("wasm:missing"));
    assert!(panel.active_item().is_none());
    assert!(panel.notice.is_some());
}

#[test]
fn refreshing_catalog_preserves_user_text_and_remaps_selection() {
    let dir = tempfile::tempdir().unwrap();
    install_sample(dir.path()).unwrap();
    let mut plugins = rtools_wasm::discover(dir.path());
    let mut panel = Panel::new(plugins.clone());
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    panel.input = text_editor::Content::with_text("中文\ninput");
    let mut other = plugins[0].clone();
    other.id = "a".to_owned();
    plugins.insert(0, other);
    let _ = panel.update(Msg::Catalog(Ok(plugins)));
    assert_eq!(panel.active_item().unwrap().target, "wasm:ascii-uppercase");
    assert_eq!(panel.input.text(), "中文\ninput");
}

#[test]
fn installation_requires_confirmation_and_running_checks_the_byte_limit() {
    let dir = tempfile::tempdir().unwrap();
    install_sample(dir.path()).unwrap();
    let mut panel = Panel::new(rtools_wasm::discover(dir.path()));
    let _ = panel.update(Msg::Confirm(true));
    let _ = panel.update(Msg::Confirm(false));
    let _ = panel.update(Msg::Install);
    assert!(!panel.refreshing);
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    panel.input = text_editor::Content::with_text(&"文".repeat(LIMIT / 3 + 1));
    let _ = panel.update(Msg::Run);
    assert!(!panel.running);
    assert!(panel.notice.unwrap().contains("64 KiB"));
}

#[test]
fn a_late_response_cannot_replace_a_new_session() {
    let dir = tempfile::tempdir().unwrap();
    install_sample(dir.path()).unwrap();
    let mut panel = Panel::new(rtools_wasm::discover(dir.path()));
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    let ticket = panel.revision;
    let _ = panel.open(None);
    let _ = panel.update(Msg::Completed(ticket, Ok("stale".into())));
    assert!(panel.output.is_none());
    assert!(panel.active_item().is_none());
}
