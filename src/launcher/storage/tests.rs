use super::*;

#[test]
fn groups_nested_files_without_counting_external_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("数据 路径");
    for f in [
        "state.previous.json",
        "state.json",
        "plugins/demo/state.json",
        "plugin-data/app/files-v1.cache",
        "media-tools/ffmpeg/version.json",
        "clipboard/history",
        "wasm-plugins/a/plugin.wasm",
        "files-v1.cache",
        "github-release.json",
        "other/sub/file",
    ] {
        let path = root.join(f);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"abc").unwrap();
    }
    fs::write(tmp.path().join("unrelated"), [0u8; 1024]).unwrap();
    let result = usage::scan(root.clone(), &AtomicBool::new(false)).unwrap();
    assert!(!result.partial);
    assert_eq!(result.total(), 30);
    for group in Group::ALL {
        let bytes = if matches!(group, Group::Settings | Group::Cache) {
            6
        } else {
            3
        };
        assert_eq!(result.sizes[&group], bytes);
        let dest = data_target(&root, Some(group)).unwrap();
        match dest {
            Target::File(path) => {
                let name = if group == Group::Settings {
                    "state.json"
                } else {
                    "files-v1.cache"
                };
                assert_eq!(path, root.join(name));
            }
            Target::Folder(path) => assert_eq!(path, root.join(group.folder().unwrap_or(""))),
        }
    }
}

#[test]
fn missing_folders_are_not_created_by_scanning_or_opening_a_category() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty");
    assert_eq!(
        usage::scan(path.clone(), &AtomicBool::new(false))
            .unwrap()
            .total(),
        0
    );
    assert!(!path.exists());
    assert!(data_target(&path, Some(Group::Plugins)).is_err());
    assert!(matches!(data_target(&path, None), Ok(Target::Folder(p)) if p == path));
    assert!(path.is_dir());
    assert!(!path.join("plugins").exists());
    fs::write(path.join("plugins"), b"file").unwrap();
    assert!(data_target(&path, Some(Group::Plugins)).is_err());
    assert!(usage::scan(path, &AtomicBool::new(true)).unwrap().partial);
}

#[test]
fn only_shows_existing_known_files_and_reports_depth_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("github-release.json"), b"abc").unwrap();
    let nested = root.join("plugins").join("x/".repeat(33));
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("state.json"), b"ignored").unwrap();
    let report = usage::scan(root.into(), &AtomicBool::new(false)).unwrap();
    assert!(report.partial);
    assert_eq!(report.total(), 3);
    assert_eq!(report.detail(Group::Cache), "github-release.json");
    assert_eq!(report.detail(Group::Settings), "");
    assert!(
        matches!(data_target(root, Some(Group::Cache)), Ok(Target::File(p)) if p == root.join("github-release.json"))
    );
}

#[test]
fn closing_cancels_work_and_invalidates_late_results() {
    let token = Arc::new(AtomicBool::new(false));
    let mut panel = Panel {
        visible: true,
        scan: Some(token.clone()),
        report: Some(Arc::new(sample_report())),
        ..Default::default()
    };
    let revision = panel.revision;
    panel.close();
    assert!(token.load(Ordering::Relaxed));
    assert_ne!(panel.revision, revision);
    assert!(!panel.visible && panel.report.is_none() && panel.scan.is_none());
}

#[cfg(unix)]
#[test]
fn linked_plugin_tree_is_skipped_and_never_opened() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    fs::create_dir(&root).unwrap();
    std::os::unix::fs::symlink(tmp.path(), root.join("plugins")).unwrap();
    let report = usage::scan(root.clone(), &AtomicBool::new(false)).unwrap();
    assert!(report.partial && report.total() == 0);
    assert!(data_target(&root, Some(Group::Plugins)).is_err());
}
