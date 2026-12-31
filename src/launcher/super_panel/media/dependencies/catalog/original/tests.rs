use super::*;

use std::fs;

fn fixture(root: &Path) -> (Repository, Original, PathBuf) {
    let tool = Tool::Ffmpeg;
    let path = root.join(tool.filename());
    // 仅测试发布事务，夹具只含平台识别头，永远不执行。
    #[cfg(windows)]
    let magic = b"MZ00";
    #[cfg(target_os = "macos")]
    let magic = b"\xcf\xfa\xed\xfe";
    #[cfg(not(any(windows, target_os = "macos")))]
    let magic = b"\x7fELF";
    fs::write(&path, magic).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let repo = Repository {
        tool,
        root: root.join("data/ffmpeg"),
        system: Some(path.clone()),
        bundled: None,
    };
    let plan = Original {
        source: Source::System,
        version: "1.0".into(),
        canonical: path.canonicalize().unwrap(),
        sha256: digest(&path).unwrap(),
        package: None,
        path,
    };
    let dir = root.join("stage");
    fs::create_dir(&dir).unwrap();
    let staged = dir.join(tool.filename());
    fs::copy(&plan.path, &staged).unwrap();
    use std::io::Write;
    fs::OpenOptions::new()
        .append(true)
        .open(&staged)
        .unwrap()
        .write_all(b"new version")
        .unwrap();
    (repo, plan, staged)
}

#[test]
fn original_is_replaced_only_after_confirmation_and_old_bytes_remain() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, plan, staged) = fixture(&dir.path().canonicalize().unwrap());
    let hash = digest(&staged).unwrap();
    let previous = plan.path.with_extension("bak");
    fs::write(&previous, b"earlier backup").unwrap();
    let backup = replace::commit(
        &repo,
        &plan,
        &staged,
        &hash,
        &Progress::default(),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(backup.parent(), plan.path.parent());
    assert_eq!(digest(&backup).unwrap(), plan.sha256);
    assert_eq!(fs::read(previous).unwrap(), b"earlier backup");
    assert_eq!(digest(&plan.path).unwrap(), hash);
    assert!(plan.verify(&repo).is_err());
}

#[test]
fn metadata_error_rolls_back_and_cancelled_or_changed_sources_are_not_touched() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let (repo, plan, staged) = fixture(&dir.path().canonicalize().unwrap());
    let hash = digest(&staged).unwrap();
    let cancel = Progress::default();
    cancel.cancel.store(true, Ordering::Release);
    assert!(replace::commit(&repo, &plan, &staged, &hash, &cancel, || panic!()).is_err());
    let alias = plan.path.with_extension("alias");
    fs::hard_link(&plan.path, &alias).unwrap();
    assert!(plan.verify(&repo).is_err());
    fs::remove_file(alias).unwrap();
    let error = replace::commit(&repo, &plan, &staged, &hash, &Progress::default(), || {
        Err("save".into())
    })
    .unwrap_err();
    assert_eq!(error, "save");
    assert_eq!(digest(&plan.path).unwrap(), plan.sha256);
    fs::write(&plan.path, b"user change").unwrap();
    assert!(plan.verify(&repo).is_err());
    assert_eq!(fs::read(&plan.path).unwrap(), b"user change");
}

#[test]
#[ignore = "仅在临时目录更新已安装 FFmpeg 的副本，需要网络和较新的发行版"]
fn update_isolated_ffmpeg_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let tool = Tool::Ffmpeg;
    let path = root.join(tool.filename());
    let original = super::super::installed::find_on_path(tool.name()).unwrap();
    fs::copy(&original, &path).unwrap();
    let mut repo = Repository {
        tool,
        root: root.join("data/ffmpeg"),
        system: Some(path.clone()),
        bundled: None,
    };
    let progress = Progress::default();
    let before = repo.review(&repo.scan().unwrap(), &progress).unwrap();
    assert!(before.channel().is_none());
    assert_eq!(before.path, path);
    let release = super::super::release::check(tool).unwrap();
    repo.update_original(&before, &release, &progress).unwrap();
    let after = repo.scan().unwrap();
    assert_eq!(after.active, Some(Source::System));
    assert_eq!(repo.resolve().unwrap(), path);
    assert_eq!(digest(&original).unwrap(), before.sha256);
    assert!(numeric(after.version.as_deref().unwrap()) > numeric(&before.version));
    let backup = fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|file| file.extension().is_some_and(|ext| ext == "bak"))
        .unwrap();
    assert_eq!(digest(&backup).unwrap(), before.sha256);
    println!(
        "{} -> {}, source and backup verified",
        before.version,
        after.version.unwrap()
    );
}

#[test]
fn actual_program_versions_are_compared_numerically() {
    assert!(numeric("9.1-essentials") > numeric("7.1.1-full_build"));
    assert!(numeric("2026.12.01") > numeric("2026.9.30"));
    assert_eq!(numeric("6.0"), numeric("6.0.0"));
    assert!(numeric("N-8158").is_none());
}
