use super::*;
use tempfile::tempdir;

fn package() -> Package {
    let name = "RTools-1.0.0-windows-x64-setup.exe".to_owned();
    Package {
        url: format!(
            "{}/download/rust-v1.0.0/{name}",
            crate::app_update::RELEASES
        ),
        name,
        size: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
    }
}

#[test]
fn redirects_allow_only_known_https_hosts_without_credentials() {
    let base = Url::parse(&package().url).unwrap();
    for target in [
        "/xiaoye6688/RTools/releases/download/other",
        "https://release-assets.githubusercontent.com/id?sig=example",
        "https://objects.githubusercontent.com/some-asset",
    ] {
        assert!(trusted(base.join(target).unwrap()).is_ok());
    }
    for target in [
        "http://github.com/file",
        "https://github.com:8443/file",
        "https://user:pass@github.com/file",
        "https://github.com@example.com/file",
        "//release-assets.githubusercontent.com.example.com/file",
        "https://untrusted.githubusercontent.com/file",
        "file:///download",
        "#fragment",
    ] {
        assert_eq!(
            trusted(base.join(target).unwrap()).unwrap_err(),
            INVALID_URL
        );
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn verified_download_never_overwrites_existing_files() {
    let dir = tempdir().unwrap();
    let package = package();
    let original = dir.path().join(&package.name);
    fs::write(&original, b"existing").unwrap();
    let progress = AtomicU64::default();
    let path = save(
        &package,
        dir.path(),
        &b"abc"[..],
        &progress,
        &AtomicBool::default(),
    )
    .unwrap();
    assert_eq!(progress.load(Ordering::Relaxed), 3);
    assert_eq!(
        path,
        dir.path().join("RTools-1.0.0-windows-x64-setup (1).exe")
    );
    assert_eq!(fs::read(original).unwrap(), b"existing");
    verify(&package, &path).unwrap();
    fs::write(&path, b"abd").unwrap();
    assert!(verify(&package, &path).unwrap_err().contains("SHA-256"));
    fs::write(&path, b"ab").unwrap();
    assert!(verify(&package, &path).is_err());
    fs::remove_file(&path).unwrap();
    assert!(verify(&package, &path).is_err());
    assert!(verify(&package, dir.path()).is_err());
}

#[cfg(unix)]
#[test]
fn opening_rejects_symbolic_links_even_with_a_matching_hash() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("real");
    let link = dir.path().join("link");
    fs::write(&path, b"abc").unwrap();
    std::os::unix::fs::symlink(path, &link).unwrap();
    assert!(verify(&package(), &link).is_err());
}

#[test]
fn invalid_data_never_leaves_a_partial_file() {
    let dir = tempdir().unwrap();
    for bytes in ["ab", "abd", "abcd"] {
        let result = save(
            &package(),
            dir.path(),
            bytes.as_bytes(),
            &AtomicU64::default(),
            &AtomicBool::default(),
        );
        assert!(result.is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn cancelled_download_stops_before_network_or_during_copy() {
    let dir = tempdir().unwrap();
    let progress = AtomicU64::default();
    let cancelled = AtomicBool::new(true);
    let result = fetch(&package(), dir.path(), &progress, &cancelled);
    assert_eq!(result.unwrap_err(), "已取消下载");

    // 第一个分片已写入，第二次读取时用户发起取消。
    struct Cancel<'a>(&'a AtomicBool);
    impl Read for Cancel<'_> {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            self.0.store(true, Ordering::Relaxed);
            bytes[0] = b'c';
            Ok(1)
        }
    }
    cancelled.store(false, Ordering::Relaxed);
    let stream = (&b"ab"[..]).chain(Cancel(&cancelled));
    let result = save(&package(), dir.path(), stream, &progress, &cancelled);
    assert_eq!(result.unwrap_err(), "已取消下载");
    assert_eq!(progress.load(Ordering::Relaxed), 2);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn invalid_metadata_and_redirect_errors_do_not_expose_urls() {
    let dir = tempdir().unwrap();
    let mut invalid = package();
    invalid.url = "https://invalid.example/file?sig=secret".into();
    let run = |p: &Package| fetch(p, dir.path(), &AtomicU64::default(), &AtomicBool::default());
    assert_eq!(run(&invalid).unwrap_err(), INVALID_URL);
    for size in [0, MAX_BYTES + 1] {
        invalid.size = size;
        assert_eq!(run(&invalid).unwrap_err(), WRONG_SIZE);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
