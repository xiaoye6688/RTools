//! 模拟下载后已通过目录和 ZIP 校验的文件；不运行插件、不读用户数据。
use super::*;

fn listing(v: &str) -> Listing {
    Listing {
        source: Source::RTools,
        runtime: Runtime::Js,
        id: "demo".into(),
        name: "示例".into(),
        description: "演示".into(),
        version: v.into(),
        author: "作者".into(),
        category: "文本".into(),
        changelog: "测试".into(),
        permissions: vec!["clipboard".into()],
        featured: false,
        package: Err("测试不下载".into()),
    }
}

fn files() -> Files {
    Files::from([
        ("plugin.json".into(), b"{}".to_vec()),
        ("dist/main.js".into(), b"// first".to_vec()),
    ])
}

fn first(root: &Path) -> (PathBuf, Receipt) {
    let dir = commit(root, &listing("1.2.3"), files(), None).unwrap();
    let old = inspect(&dir).unwrap().unwrap();
    (dir, old)
}

#[test]
fn installs_updates_and_uninstalls_without_touching_storage_or_enabling_plugins() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("plugin-data");
    fs::write(&data, b"keep").unwrap();
    let root = tmp.path().join("plugins");
    let (dir, old) = first(&root);
    let disabled = dir.join(MARKER).join("disabled");
    fs::create_dir(&disabled).unwrap();
    assert_eq!(old.permissions, ["clipboard"]);
    assert_eq!(old.runtime, Runtime::Js);
    assert_eq!(old.version, "1.2.3");
    let mut next = files();
    next.insert("dist/main.js".into(), b"// second".to_vec());
    let mut listing = listing("1.10.0");
    listing.permissions.clear();
    assert_eq!(commit(&root, &listing, next, Some(&old)).unwrap(), dir);
    assert!(disabled.is_dir());
    assert_eq!(fs::read(dir.join("dist/main.js")).unwrap(), b"// second");
    let new = inspect(&dir).unwrap().unwrap();
    assert_eq!(new.version, "1.10.0");
    assert!(new.permissions.is_empty());
    assert!(uninstall(&dir, &old).is_err());
    uninstall(&dir, &new).unwrap();
    recover(&root).unwrap();
    assert!(!dir.exists());
    assert_eq!(fs::read(data).unwrap(), b"keep");
}

#[test]
fn wasm_binary_also_tracks_local_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let mut item = listing("1.0.0");
    item.runtime = Runtime::Wasm;
    item.permissions.clear();
    let files = Files::from([
        ("plugin.json".into(), b"{}".to_vec()),
        ("plugin.wasm".into(), vec![0, 255, 1]),
    ]);
    let dir = commit(tmp.path(), &item, files, None).unwrap();
    let old = inspect(&dir).unwrap().unwrap();
    assert_eq!(old.runtime, Runtime::Wasm);
    fs::write(dir.join("plugin.wasm"), [0, 255, 2]).unwrap();
    assert!(uninstall(&dir, &old).is_err());
}

#[test]
fn edits_removal_extras_or_damaged_receipts_stop_both_update_and_uninstall() {
    for change in [
        "edit", "missing", "extra", "folder", "marker", "disabled", "receipt", "version",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, old) = first(tmp.path());
        let marker = dir.join(MARKER);
        let path = marker.join(RECORD);
        match change {
            "edit" => fs::write(dir.join("dist/main.js"), b"// local").unwrap(),
            "missing" => fs::remove_file(dir.join("plugin.json")).unwrap(),
            "extra" => fs::write(dir.join("local.txt"), b"notes").unwrap(),
            "folder" => fs::create_dir(dir.join("notes")).unwrap(),
            "marker" => fs::write(marker.join("local"), b"notes").unwrap(),
            "disabled" => fs::write(marker.join("disabled"), b"notes").unwrap(),
            "receipt" => fs::write(path, b"invalid").unwrap(),
            "version" => {
                let mut wrong = old.clone();
                wrong.version = "1.0.0".into();
                fs::write(path, wrong.encode()).unwrap();
            }
            _ => unreachable!(),
        }
        assert!(inspect(&dir).is_err(), "{change}");
        assert!(commit(tmp.path(), &listing("1.3.0"), files(), Some(&old)).is_err());
        assert!(uninstall(&dir, &old).is_err());
        assert!(dir.is_dir());
    }
}

#[test]
fn rejects_manual_directories_and_mismatched_upgrade_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, old) = first(root);
    assert!(commit(root, &listing("1.2.3"), files(), None).is_err());
    for v in ["1.2.3", "1.0.0", "x.y.z"] {
        assert!(commit(root, &listing(v), files(), Some(&old)).is_err());
    }
    let mut wrong = listing("2.0.0");
    wrong.source = Source::ZTools;
    assert!(commit(root, &wrong, files(), Some(&old)).is_err());
    wrong.source = Source::RTools;
    wrong.runtime = Runtime::Wasm;
    assert!(commit(root, &wrong, files(), Some(&old)).is_err());
    wrong.runtime = Runtime::Js;
    wrong.id = "other".into();
    assert!(commit(root, &wrong, files(), Some(&old)).is_err());
    wrong.id = "../demo".into();
    assert!(commit(root, &wrong, files(), None).is_err());
    fs::remove_dir_all(dir.join(MARKER)).unwrap();
    assert_eq!(inspect(&dir).unwrap(), None);
    assert!(uninstall(&dir, &old).is_err());
    assert!(commit(root, &listing("2.0.0"), files(), Some(&old)).is_err());
    assert!(commit(root, &listing("2.0.0"), files(), None).is_err());
    assert_eq!(fs::read(dir.join("dist/main.js")).unwrap(), b"// first");
}

#[test]
fn transaction_lock_and_failed_swap_leave_old_installation_usable() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, old) = first(root);
    let tx = transaction::Session::open(root).unwrap();
    assert!(commit(root, &listing("2.0.0"), files(), Some(&old)).is_err());
    assert!(recover(root).is_err());
    assert!(
        tx.activate(&root.join("missing"), &dir, Some(&old), false)
            .is_err()
    );
    assert!(
        tx.activate(&root.join("missing"), &dir, Some(&old), true)
            .is_err()
    );
    assert_eq!(inspect(&dir).unwrap().as_ref(), Some(&old));
    drop(tx);
    recover(root).unwrap();
}

#[test]
fn restores_or_retires_backups_after_interruption_and_preserves_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    recover(&root).unwrap();
    assert!(!root.exists());
    let (dir, old) = first(&root);
    let workspace = root.join(".rtools-transactions-v1");
    let backup = workspace.join("rollback/demo");
    fs::rename(&dir, &backup).unwrap();
    recover(&root).unwrap();
    assert_eq!(inspect(&dir).unwrap(), Some(old));

    fs::rename(&dir, &backup).unwrap();
    fs::create_dir(&dir).unwrap();
    assert!(recover(&root).is_err());
    assert!(dir.exists() && backup.exists());
    fs::remove_dir(&dir).unwrap();
    let next = commit(&tmp.path().join("other"), &listing("1.3.0"), files(), None).unwrap();
    fs::rename(next, &dir).unwrap();
    recover(&root).unwrap();
    assert!(!backup.exists());
    assert_eq!(inspect(&dir).unwrap().unwrap().version, "1.3.0");

    let retired = workspace.join(".retired-interrupted");
    fs::create_dir(&retired).unwrap();
    fs::rename(&dir, retired.join("demo")).unwrap();
    fs::remove_file(retired.join("demo/plugin.json")).unwrap();
    recover(&root).unwrap();
    assert!(!dir.exists());
    assert!(commit(&root, &listing("2.0.0"), files(), None).is_ok());
}

#[test]
fn never_claims_an_existing_unmarked_transaction_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let workspace = tmp.path().join(".rtools-transactions-v1");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("manual.txt"), b"mine").unwrap();
    assert!(recover(tmp.path()).is_err());
    assert!(commit(tmp.path(), &listing("1.2.3"), files(), None).is_err());
    assert_eq!(fs::read_dir(&workspace).unwrap().count(), 1);
    assert_eq!(fs::read(workspace.join("manual.txt")).unwrap(), b"mine");
}

#[cfg(unix)]
#[test]
fn rejects_links_in_root_transaction_installed_files_and_marker() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    let (dir, old) = first(&root);
    let link = tmp.path().join("link");
    symlink(&root, &link).unwrap();
    assert!(recover(&link).is_err());
    assert!(commit(&link, &listing("2.0.0"), files(), Some(&old)).is_err());
    assert!(uninstall(&link.join("demo"), &old).is_err());

    let outside = tmp.path().join("outside");
    for path in [
        dir.join("dist"),
        dir.join(MARKER),
        root.join(".rtools-transactions-v1"),
    ] {
        fs::rename(&path, &outside).unwrap();
        symlink(&outside, &path).unwrap();
        assert!(uninstall(&dir, &old).is_err());
        assert!(commit(&root, &listing("2.0.0"), files(), Some(&old)).is_err());
        assert!(outside.is_dir() && dir.is_dir());
        fs::remove_file(&path).unwrap();
        fs::rename(&outside, path).unwrap();
    }
}
