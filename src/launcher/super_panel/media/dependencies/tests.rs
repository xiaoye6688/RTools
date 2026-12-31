use super::*;

#[test]
fn reads_actual_version_lines_without_accepting_other_output() {
    assert_eq!(
        catalog::parse(Tool::Ffmpeg, b"ffmpeg version 7.1-full_build Copyright\n").as_deref(),
        Some("7.1-full_build")
    );
    assert_eq!(
        catalog::parse(Tool::YtDlp, b"2026.12.12\r\n").as_deref(),
        Some("2026.12.12")
    );
    assert!(catalog::parse(Tool::Ffmpeg, b"unknown program").is_none());
    assert!(catalog::parse(Tool::YtDlp, b"Failed to load 3 plugins").is_none());
    assert!(find_tool("../ffmpeg").is_none());
}

#[test]
fn bounded_configuration_and_managed_integrity() {
    let root = tempfile::tempdir().unwrap();
    let repo = catalog::Repository {
        root: root.path().join("data/ffmpeg"),
        tool: Tool::Ffmpeg,
        bundled: Some(root.path().join("bundled")),
        system: Some(root.path().join("system")),
    };
    assert_eq!(repo.resolve().unwrap(), root.path().join("bundled"));
    std::fs::create_dir_all(&repo.root).unwrap();
    let manifest = repo.root.join("version.json");
    std::fs::write(&manifest, r#"{"source":"System"}"#).unwrap();
    assert_eq!(repo.resolve().unwrap(), root.path().join("system"));
    let saved = |hash: &str| {
        serde_json::json!({"source":"Managed", "installed":{
            "tag":"1","version":"1","sha256":hash
        }})
        .to_string()
    };
    std::fs::write(&manifest, saved("../system")).unwrap();
    assert!(repo.resolve().is_err());
    use sha2::Digest;
    let hash = format!("{:x}", sha2::Sha256::digest(b"demo"));
    let binary = repo.root.join(&hash).join(Tool::Ffmpeg.filename());
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::write(&binary, b"demo").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::write(&manifest, saved(&hash)).unwrap();
    assert_eq!(repo.resolve().unwrap(), binary);
    std::fs::write(&binary, b"changed").unwrap();
    assert!(repo.resolve().is_err());
    assert!(repo.verify_managed().is_err());
    std::fs::write(&manifest, vec![b' '; 17000]).unwrap();
    assert!(repo.scan().is_err());
}

#[test]
fn original_update_requires_the_exact_confirmation_shown() {
    let tool = Tool::YtDlp;
    let mut entry = Entry {
        seq: 10,
        release: Some(Release::sample(tool, "2026.1", 12)),
        ..Default::default()
    };
    let _ = entry.update(tool, Command::Confirm(10));
    let _ = entry.update(tool, Command::Start(Job::UpdateOriginal));
    assert!(entry.job.is_none());
    entry.plan = Some(Original::sample(tool));
    let _ = entry.update(tool, Command::Confirm(9));
    assert!(entry.job.is_none());
    let _ = entry.update(tool, Command::Dismiss(10));
    let _ = entry.update(tool, Command::Confirm(10));
    assert!(entry.job.is_none() && entry.plan.is_none());
}

#[test]
fn stale_transfer_never_replaces_a_newer_scan() {
    let mut entry = Entry {
        seq: 7,
        job: Some(Job::Install),
        ..Default::default()
    };
    let _ = entry.update(Tool::YtDlp, Command::Done(6, Err("stale".into())));
    assert!(entry.job == Some(Job::Install) && entry.error.is_none());
    let _ = entry.update(Tool::YtDlp, Command::Cancel);
    assert!(entry.progress.cancelled());
}

#[test]
#[ignore = "reads versions from installed tools in PATH, saves to a temp directory"]
fn installed_tool_versions() {
    let root = tempfile::tempdir().unwrap();
    for tool in Tool::ALL {
        let mut repo = catalog::Repository::new(tool);
        repo.root = root.path().join(tool.name());
        repo.detect(Some(Source::System), &Progress::default())
            .unwrap();
        let first = repo.scan().unwrap();
        assert_eq!(first.active, Some(Source::System));
        println!("{} system {}", tool.name(), first.version.unwrap());
        assert_eq!(repo.resolve().unwrap(), repo.system.unwrap());
    }
}

fn install_private_copy(tool: Tool) {
    let root = tempfile::tempdir().unwrap();
    let mut repo = catalog::Repository::new(tool);
    repo.root = root.path().join(tool.name());
    let latest = release::check(tool).unwrap();
    println!(
        "{} release {} ({} bytes)",
        tool.name(),
        latest.version,
        latest.size
    );
    repo.install(&latest, &Progress::default()).unwrap();
    let local = repo.scan().unwrap();
    assert_eq!(local.active, Some(Source::Managed));
    assert_eq!(local.tag.as_deref(), Some(latest.version.as_str()));
    let path = repo.resolve().unwrap();
    assert!(path.starts_with(root.path()));
    println!("{} installed {}", tool.name(), local.version.unwrap());
    let cancel = Progress::default();
    cancel.cancel.store(true, Ordering::Release);
    assert!(repo.install(&latest, &cancel).is_err());
    assert_eq!(repo.resolve().unwrap(), path);
    if repo.system.is_some() {
        repo.detect(Some(Source::System), &Progress::default())
            .unwrap();
        assert_eq!(repo.resolve().ok(), repo.system);
        repo.detect(Some(Source::Managed), &Progress::default())
            .unwrap();
        assert_eq!(repo.resolve().unwrap(), path);
    }
}

#[test]
#[ignore = "downloads the verified public yt-dlp binary to an isolated temp folder and reads its version"]
fn install_private_ytdlp() {
    install_private_copy(Tool::YtDlp);
}

#[test]
#[ignore = "downloads the verified public FFmpeg binary to an isolated temp folder and reads its version"]
fn install_private_ffmpeg() {
    install_private_copy(Tool::Ffmpeg);
}
