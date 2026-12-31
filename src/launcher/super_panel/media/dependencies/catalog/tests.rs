use super::*;

fn repository() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository {
        root: dir.path().join("data/ffmpeg"),
        tool: Tool::Ffmpeg,
        bundled: None,
        system: None,
    };
    repo.prepare().unwrap();
    (dir, repo)
}

fn package(repo: &Repository, data: &[u8]) -> (tempfile::TempDir, Installation) {
    let stage = tempfile::tempdir_in(&repo.root).unwrap();
    let path = stage.path().join(repo.tool.filename());
    fs::write(&path, data).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let install = Installation {
        tag: "1".into(),
        version: "1".into(),
        sha256: digest(&path).unwrap(),
    };
    (stage, install)
}

fn publish(repo: &Repository, bytes: &[u8]) -> PathBuf {
    let (stage, new) = package(repo, bytes);
    repo.publish(repo.load().unwrap(), stage, new, &Progress::default())
        .unwrap();
    repo.resolve().unwrap()
}

#[test]
fn changed_program_is_preserved_during_repair() {
    let (_dir, repo) = repository();
    let path = publish(&repo, b"demo");
    fs::write(&path, b"changed").unwrap();
    assert!(repo.verify_managed().is_err());
    assert_eq!(publish(&repo, b"demo"), path);
    repo.verify_managed().unwrap();
    let backup = fs::read_dir(&repo.root)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with(".damaged-"))
        .unwrap();
    assert_eq!(
        fs::read(backup.path().join(repo.tool.filename())).unwrap(),
        b"changed"
    );
}

#[test]
fn batch_path_survives_repeated_updates_and_cleanup_only_removes_known_files() {
    let (_dir, repo) = repository();
    let batch = publish(&repo, b"first");
    let extra = batch.with_file_name("user-data");
    fs::write(&extra, b"user").unwrap();
    let modified = publish(&repo, b"second");
    let latest = publish(&repo, b"third");
    fs::write(&modified, b"edited").unwrap();
    repo.scan().unwrap();
    assert_eq!(fs::read(&batch).unwrap(), b"first");
    assert_eq!(repo.resolve().unwrap(), latest);
    let mut record = repo.load().unwrap();
    assert_eq!(record.retired.len(), 2);
    // 模拟下次进程首次扫描。现用副本损坏时先保留全部旧版本。
    fs::write(&latest, b"damaged").unwrap();
    repo.clean_retired(&mut record);
    assert!(batch.exists());
    fs::write(&latest, b"third").unwrap();
    repo.clean_retired(&mut record);
    assert!(!batch.exists());
    assert_eq!(fs::read(extra).unwrap(), b"user");
    assert_eq!(fs::read(modified).unwrap(), b"edited");
    assert_eq!(repo.resolve().unwrap(), latest);
    assert!(repo.load().unwrap().retired.is_empty());
}

#[test]
fn rollback_to_an_earlier_build_keeps_reactivated_binary() {
    let (_dir, repo) = repository();
    let first = publish(&repo, b"first");
    let second = publish(&repo, b"second");
    assert_eq!(publish(&repo, b"first"), first);
    repo.clean_retired(&mut repo.load().unwrap());
    assert_eq!(repo.resolve().unwrap(), first);
    assert!(!second.exists());
}

#[test]
fn cleanup_defers_when_system_path_refers_to_the_retired_build() {
    let (_dir, mut repo) = repository();
    let first = publish(&repo, b"first");
    publish(&repo, b"second");
    repo.system = Some(first.clone());
    repo.clean_retired(&mut repo.load().unwrap());
    assert!(first.exists());
    assert_eq!(repo.load().unwrap().retired.len(), 1);
    repo.system = None;
    repo.clean_retired(&mut repo.load().unwrap());
    assert!(!first.exists());
}

#[test]
fn failed_manifest_commit_removes_only_new_files_and_restores_original() {
    let (_dir, repo) = repository();
    let first = publish(&repo, b"first");
    let manifest = repo.root.join("version.json");
    let original = fs::read(&manifest).unwrap();
    let fail = |contents: &[u8]| {
        let (stage, mut new) = package(&repo, contents);
        let directory = repo.root.join(&new.sha256);
        new.tag = "x".repeat(16385);
        assert!(
            repo.publish(repo.load().unwrap(), stage, new, &Progress::default())
                .is_err()
        );
        assert_eq!(fs::read(&manifest).unwrap(), original);
        directory
    };
    assert!(!fail(b"next").exists());
    assert_eq!(repo.resolve().unwrap(), first);
    fs::write(&first, b"customized").unwrap();
    fail(b"first");
    assert_eq!(fs::read(&first).unwrap(), b"customized");
    assert_eq!(fs::read_dir(&repo.root).unwrap().count(), 2);
}

#[test]
fn cancellation_or_missing_stage_leaves_old_binary_and_record_untouched() {
    let (_dir, repo) = repository();
    let first = publish(&repo, b"first");
    let manifest = repo.root.join("version.json");
    let original = fs::read(&manifest).unwrap();
    let cancelled = Progress::default();
    cancelled
        .cancel
        .store(true, std::sync::atomic::Ordering::Release);
    let (stage, new) = package(&repo, b"second");
    assert!(
        repo.publish(repo.load().unwrap(), stage, new, &cancelled)
            .is_err()
    );
    assert!(repo.save(&Record::default(), Some(&cancelled)).is_err());
    assert_eq!(repo.resolve().unwrap(), first);
    fs::write(&first, b"customized").unwrap();
    let (stage, new) = package(&repo, b"first");
    fs::remove_file(stage.path().join(repo.tool.filename())).unwrap();
    assert!(
        repo.publish(repo.load().unwrap(), stage, new, &Progress::default())
            .is_err()
    );
    assert_eq!(fs::read(first).unwrap(), b"customized");
    assert_eq!(fs::read(manifest).unwrap(), original);
    assert_eq!(fs::read_dir(&repo.root).unwrap().count(), 2);
}

#[test]
fn invalid_or_unbounded_retired_entries_are_rejected_without_modifying_manifest() {
    let (_dir, repo) = repository();
    let manifest = repo.root.join("version.json");
    for retired in [vec!["../user".to_owned()], vec!["1".repeat(64); 33]] {
        let input = serde_json::json!({"retired": retired}).to_string();
        fs::write(&manifest, &input).unwrap();
        assert!(repo.scan().is_err());
        assert_eq!(fs::read_to_string(&manifest).unwrap(), input);
    }
}

#[cfg(unix)]
#[test]
fn missing_owner_execute_bit_requires_repair_even_when_digest_matches() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, repo) = repository();
    let binary = publish(&repo, b"first");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(repo.resolve().is_err());
    assert!(repo.verify_managed().is_err());
    assert!(repo.scan().unwrap().tag.is_none());
    assert_eq!(publish(&repo, b"first"), binary);
    assert!(executable(&binary));
}
