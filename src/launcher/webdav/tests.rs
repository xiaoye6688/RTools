use super::*;

#[test]
fn closing_a_session_clears_password_and_rejects_pending_results() {
    let mut sync = Sync {
        expanded: true,
        password: "only in memory".into(),
        busy: true,
        ..Sync::default()
    };
    let seq = sync.seq;
    sync.leave_settings();
    assert!(!sync.expanded && !sync.busy);
    assert!(sync.password.is_empty());
    assert_ne!(sync.seq, seq);
}

use rtools_store::{ColorScheme, Settings, Surface};

fn snapshot(settings: &Settings) -> Snapshot {
    Snapshot::decode(&Snapshot::encode(Preferences::capture(settings)).unwrap()).unwrap()
}

#[test]
fn only_selected_preferences_cross_the_network_and_machine_fields_survive() {
    let mut prefs = Settings {
        theme: "dark".into(),
        color_scheme: ColorScheme::Mint,
        search_hotkey: "Ctrl+K".into(),
        launch_at_login: true,
        clipboard: true,
        file_search: false,
        file_plugins: vec!["private-plugin".into()],
        ..Settings::default()
    };
    prefs.backgrounds[Surface::Search].image = Some("secret-image.png".into());
    prefs.backgrounds[Surface::Search].window_opacity = 71;
    prefs.super_panel.translator.custom_url = "private-host".into();
    prefs.super_panel.tools.reverse();
    let data = Snapshot::encode(Preferences::capture(&prefs)).unwrap();
    let json = std::str::from_utf8(&data).unwrap();
    for excluded in [
        "private-",
        "secret-image",
        "Ctrl+K",
        "launch_at_login",
        "file_search",
        "clipboard\":",
        "file_plugins",
        "translator",
        "hotkey",
        "gesture",
        "password",
    ] {
        assert!(!json.contains(excluded));
    }
    let mut local = Settings::default();
    local.backgrounds[Surface::Search].image = Some("local.png".into());
    let before = Preferences::capture(&local);
    Snapshot::decode(&data).unwrap().prefs.apply(&mut local);
    assert_eq!(local.theme, "dark");
    assert_eq!(local.color_scheme, ColorScheme::Mint);
    assert_eq!(local.backgrounds[Surface::Search].window_opacity, 71);
    assert_eq!(local.super_panel.tools, prefs.super_panel.tools);
    assert!(!local.clipboard && local.file_search && !local.launch_at_login);
    assert!(local.file_plugins.is_empty() && local.search_hotkey.is_empty());
    assert!(local.super_panel.translator.custom_url.is_empty());
    before.apply(&mut local);
    assert_eq!(
        local.backgrounds[Surface::Search]
            .image
            .as_deref()
            .unwrap()
            .to_string_lossy(),
        "local.png"
    );
}

#[test]
fn rejects_unknown_fields_extra_permissions_bad_ranges_and_partial_documents() {
    let valid: serde_json::Value = serde_json::from_slice(
        &Snapshot::encode(Preferences::capture(&Settings::default())).unwrap(),
    )
    .unwrap();
    for (key, value) in [
        ("format", serde_json::json!("rtools.settings.v2")),
        ("prefs", serde_json::json!({"theme":"dark"})),
        ("prefs/file_search", serde_json::json!(false)),
        (
            "prefs/favorites",
            serde_json::json!(["screenshot", "screenshot"]),
        ),
        ("prefs/favorites", serde_json::json!(["../unknown"])),
        ("prefs/theme", serde_json::json!("oops")),
        ("prefs/effects/1/window_opacity", serde_json::json!(2)),
    ] {
        let mut sample = valid.clone();
        let (path, name) = key.rsplit_once('/').unwrap_or(("", key));
        let pointer = if path.is_empty() {
            String::new()
        } else {
            format!("/{path}")
        };
        sample.pointer_mut(&pointer).unwrap()[name] = value;
        assert!(
            Snapshot::decode(&serde_json::to_vec(&sample).unwrap()).is_err(),
            "{key}"
        );
    }
}

#[test]
fn profile_stores_only_address_and_account_and_never_overwrites_bad_data() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let account = Account {
        address: "https://webdav.example.org/".into(),
        user: "demo".into(),
    };
    drop(local::remember(root, &account).unwrap());
    assert!(local::profile(root).unwrap().is_none());
    local::remember(root, &account).unwrap().publish().unwrap();
    assert!(local::profile(root).unwrap().as_ref() == Some(&account));
    local::forget(root).unwrap();
    assert!(local::profile(root).unwrap().is_none());
    let path = root.join("webdav-account.json");
    std::fs::write(&path, b"bad").unwrap();
    assert!(local::remember(root, &account).is_err());
    assert!(local::forget(root).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"bad");
}

#[test]
fn cancelled_backup_keeps_previous_and_published_backup_is_restorable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let current = Preferences::capture(&Settings::default());
    assert!(matches!(
        Preview::prepare(Direction::Restore, current.clone(), None),
        Ok(Outcome::NoBackup)
    ));
    let data = Snapshot::encode(current.clone()).unwrap();
    let pending = PendingFile::backup(root, &data).unwrap();
    assert!(local::previous(root).unwrap().is_none());
    pending.publish().unwrap();
    let next = Settings {
        theme: "dark".into(),
        ..Settings::default()
    };
    let data = Snapshot::encode(Preferences::capture(&next)).unwrap();
    drop(PendingFile::backup(root, &data).unwrap());
    assert!(local::previous(root).unwrap().unwrap().prefs == current);
    std::fs::write(root.join("webdav-previous.json"), b"bad").unwrap();
    assert!(PendingFile::backup(root, &data).is_err());
}

#[test]
fn existing_server_settings_require_an_etag_and_second_confirmation() {
    let before = Preferences::capture(&Settings::default());
    let changed = Settings {
        theme: "dark".into(),
        ..Settings::default()
    };
    let remote = |etag| {
        Some(Remote {
            snapshot: snapshot(&changed),
            etag,
        })
    };
    assert!(matches!(
        Preview::prepare(Direction::Upload, before.clone(), None),
        Ok(Outcome::Preview(_))
    ));
    assert!(Preview::prepare(Direction::Upload, before.clone(), remote(None)).is_err());
    assert!(Preview::prepare(Direction::Download, before.clone(), None).is_err());
    assert!(matches!(
        Preview::prepare(Direction::Download, before.clone(), remote(None)),
        Ok(Outcome::Preview(_))
    ));
    let Ok(Outcome::Preview(preview)) =
        Preview::prepare(Direction::Upload, before, remote(Some("\"v1\"".into())))
    else {
        panic!()
    };
    let mut sync = Sync {
        preview: Some(preview),
        ..Sync::default()
    };
    let _ = sync.confirm(Preferences::capture(&changed));
    assert!(matches!(sync.report, Some(Err(_))) && !sync.busy);
}

#[test]
fn a_failed_restore_never_loses_the_original_backup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = Preferences::capture(&Settings::default());
    let initial = Snapshot::encode(original.clone()).unwrap();
    let fail = || Err("simulated state write failure".into());
    assert!(
        PendingFile::backup(root, &initial)
            .unwrap()
            .commit(fail)
            .is_err()
    );
    assert!(local::previous(root).unwrap().is_none());
    PendingFile::backup(root, &initial)
        .unwrap()
        .publish()
        .unwrap();
    let next = Settings {
        theme: "dark".into(),
        ..Settings::default()
    };
    let data = Snapshot::encode(Preferences::capture(&next)).unwrap();
    let result = PendingFile::backup(root, &data).unwrap().commit(|| {
        assert!(local::previous(root).unwrap().unwrap().prefs == Preferences::capture(&next));
        fail()
    });
    assert!(result.is_err());
    assert_eq!(
        std::fs::read(root.join("webdav-previous.json")).unwrap(),
        initial
    );
    assert!(local::previous(root).unwrap().unwrap().prefs == original);
}

fn transfer_dir() -> (tempfile::TempDir, std::path::PathBuf) {
    // 使用文件选择器会返回的绝对路径，排除系统临时目录别名与 Windows 扩展路径前缀。
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    #[cfg(windows)]
    let base = std::path::PathBuf::from(base.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
    (dir, base)
}

fn pending(path: &std::path::Path, settings: &Settings) -> transfer::PendingExport {
    let result = transfer::export(Some(path.into()), Preferences::capture(settings)).unwrap();
    let Outcome::Export(export) = result else {
        panic!("expected a pending export");
    };
    export
}

#[test]
fn cancelling_either_dialog_or_leaving_settings_never_exports_anything() {
    let (_dir, root) = transfer_dir();
    let prefs = Preferences::capture(&Settings::default());
    assert!(matches!(
        transfer::export(None, prefs.clone()),
        Ok(Outcome::Cancelled)
    ));
    assert!(matches!(
        transfer::import(None, prefs),
        Ok(Outcome::Cancelled)
    ));
    drop(pending(&root.join("用户设置.json"), &Settings::default()));
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn local_json_reuses_the_cloud_snapshot_and_imports_only_the_previewed_content() {
    let (_dir, root) = transfer_dir();
    let file = root.join("个人偏好.JSON");
    let exported = Settings {
        theme: "dark".into(),
        search_hotkey: "Ctrl+K".into(),
        ..Settings::default()
    };
    let current = Settings::default();
    let before = Preferences::capture(&current);
    pending(&file, &exported).publish(&exported).unwrap();
    let raw = std::fs::read(&file).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("Ctrl+K"));
    assert!(Snapshot::decode(&raw).unwrap().prefs == Preferences::capture(&exported));
    let result = transfer::import(Some(file.clone()), before.clone()).unwrap();
    let Outcome::Preview(preview) = result else {
        panic!("import must wait for confirmation");
    };
    assert!(preview.direction == Direction::Import && preview.before == before);
    assert_eq!(preview.file_name.as_deref(), Some("个人偏好.JSON"));
    assert!(local::previous(&root).unwrap().is_none());
    pending(&file, &current).publish(&current).unwrap();
    assert!(matches!(
        transfer::import(Some(file), before),
        Ok(Outcome::Identical)
    ));
    assert!(preview.other.as_ref().unwrap().prefs == Preferences::capture(&exported));
    let mut sync = Sync {
        preview: Some(preview),
        ..Sync::default()
    };
    let _ = sync.confirm(Preferences::capture(&exported));
    assert!(matches!(sync.report, Some(Err(_))) && !sync.busy);
}

#[test]
fn invalid_large_and_reserved_files_cannot_be_overwritten() {
    let (_dir, root) = transfer_dir();
    let prefs = Preferences::capture(&Settings::default());
    let file = root.join("broken.json");
    for bytes in [b"{}".to_vec(), vec![0; snapshot::MAX_BYTES as usize + 1]] {
        std::fs::write(&file, &bytes).unwrap();
        assert!(transfer::import(Some(file.clone()), prefs.clone()).is_err());
        assert!(transfer::export(Some(file.clone()), prefs.clone()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
    assert!(transfer::export(Some(root.join(local::BACKUP)), prefs).is_err());
}

#[test]
fn export_preserves_changed_destinations_and_rejects_stale_preferences() {
    let (_dir, root) = transfer_dir();
    let file = root.join("prefs.json");
    let current = Settings::default();
    let changed = Settings {
        theme: "dark".into(),
        ..Settings::default()
    };
    assert!(pending(&file, &current).publish(&changed).is_err());
    assert!(!file.exists());
    let first = pending(&file, &current);
    pending(&file, &changed).publish(&changed).unwrap();
    let original = std::fs::read(&file).unwrap();
    assert!(first.publish(&current).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), original);
    let replacement = pending(&file, &current);
    let concurrent = Snapshot::encode(Preferences::capture(&current)).unwrap();
    std::fs::write(&file, &concurrent).unwrap();
    assert!(replacement.publish(&current).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), concurrent);
}
