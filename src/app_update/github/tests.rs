use super::*;

fn redirect(to: &str) -> Response<()> {
    Response::builder()
        .status(302)
        .header("location", to)
        .body(())
        .unwrap()
}

#[test]
fn release_link_must_point_to_our_exact_stable_tag() {
    for url in [
        "/xiaoye6688/RTools/releases/tag/rust-v1.2.3",
        "https://github.com/xiaoye6688/RTools/releases/tag/rust-v1.2.3",
    ] {
        let metadata = published(&redirect(url)).unwrap();
        assert!(
            resolve(&metadata, "1.2.3", "windows", "aarch64")
                .unwrap()
                .is_none()
        );
        let release = resolve(&metadata, "1.2.0", "windows", "aarch64")
            .unwrap()
            .unwrap();
        assert!(release.download.is_none());
        assert_eq!(release.version, "1.2.3");
    }
    for url in [
        "https://example.org/xiaoye6688/RTools/releases/tag/rust-v1.2.3",
        "https://github.com/other/RTools/releases/tag/rust-v1.2.3",
        "/xiaoye6688/RTools/releases/tag/rust-v1.2.3-rc.1",
        "/xiaoye6688/RTools/releases/tag/rust-v1.2.3?next=example.org",
        "/xiaoye6688/RTools/releases/tag/rust-v1.2.3/other",
    ] {
        assert!(
            published(&redirect(url))
                .and_then(|data| { Ok(resolve(&data, "0.0.1", "macos", "x86_64")?) })
                .is_err()
        );
    }
}

#[test]
fn checksum_requires_one_exact_name_and_valid_sha256() {
    let hash = "ef".repeat(32);
    let entry = format!("{hash}  file.zip");
    assert_eq!(checksum(&format!("{entry}\r\n"), "file.zip").unwrap(), hash);
    for bad in [
        format!("{entry}\n{entry}"),
        format!("{entry}.exe"),
        format!("{hash}  ../file.zip"),
        format!("{}  file.zip", "gh".repeat(32)),
        "aff  file.zip".into(),
    ] {
        assert!(checksum(&bad, "file.zip").is_err());
    }
}

fn valid() -> Result<Metadata, Failure> {
    published(&redirect("/xiaoye6688/RTools/releases/tag/rust-v1.2.3"))
}

fn skipped() -> Result<Metadata, Failure> {
    panic!("unexpected request")
}

#[test]
fn public_link_and_rest_keep_independent_cooldowns() {
    let mut limits = Cooldowns::default();
    assert!(limits.query(1, valid, skipped).is_ok());
    assert!(
        limits
            .query(2, || Err(INVALID.into()), || Err(Failure::RetryAt(50)))
            .is_err()
    );
    assert!(limits.query(3, valid, skipped).is_ok());
    assert!(matches!(
        limits.query(4, || Err(Failure::RetryAt(60)), skipped),
        Err(Failure::RetryAt(50))
    ));
    assert!(limits.query(49, skipped, skipped).is_err());
    assert!(limits.query(50, skipped, valid).is_ok());
    assert!(limits.query(60, valid, skipped).is_ok());
}

#[test]
#[ignore = "联网读取 GitHub 正式发布信息，不使用 REST 配额或下载更新包"]
fn github_with_api_blocked() {
    let mut limits = Cooldowns {
        api: MAX_DEADLINE,
        web: 0,
    };
    let latest = fetch("0.0.0", "windows", "x86_64", &mut limits).unwrap();
    let release = resolve(&latest, "0.0.0", "windows", "x86_64")
        .unwrap()
        .unwrap();
    for package in [release.download.unwrap(), release.portable.unwrap()] {
        println!("{} {} {}", package.name, package.size, package.sha256);
    }
    let same = fetch(&release.version, "windows", "x86_64", &mut limits).unwrap();
    assert_eq!(same.tag_name, latest.tag_name);
    assert!(same.assets.is_empty());
    assert_eq!(limits.api, MAX_DEADLINE);
    println!("{} 已是最新版本，API 保持冷却", release.version);
}
