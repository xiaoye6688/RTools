use super::*;
use serde_json::{Value, json};

pub(super) fn release() -> Value {
    let assets: Vec<_> = [
        "macos-x64.dmg",
        "macos-arm64.dmg",
        "windows-x64-setup.exe",
        "windows-x64.zip",
        "windows-arm64-setup.exe",
        "windows-arm64.zip",
    ]
    .map(|suffix| {
        let name = format!("RTools-0.10.2-{suffix}");
        json!({
            "name": name,
            "state": "uploaded",
            "size": 1024,
            "browser_download_url": format!("{RELEASES}/download/rust-v0.10.2/{name}")
        })
    })
    .into();
    json!({
        "tag_name": "rust-v0.10.2",
        "html_url": format!("{RELEASES}/tag/rust-v0.10.2"),
        "draft": false,
        "prerelease": false,
        "assets": assets
    })
}

fn mac(data: &Value, installed: &str) -> Result<Option<Release>, &'static str> {
    resolve(
        &serde_json::from_value(data.clone()).map_err(|_| INVALID)?,
        installed,
        "macos",
        "x86_64",
    )
}

#[test]
fn compares_stable_versions_numerically_without_downgrades() {
    let data = release();
    assert_eq!(mac(&data, "0.9.12").unwrap().unwrap().version, "0.10.2");
    for installed in ["0.10.2", "0.10.3", "1.0.0"] {
        assert_eq!(mac(&data, installed), Ok(None));
    }
    assert!(mac(&data, "invalid").is_err());
}

#[test]
fn rejects_unrelated_or_unpublished_releases_and_invalid_data() {
    for tag in [
        "v0.10.2",
        "rust-v0.10",
        "rust-v0.10.2-rc.1",
        "rust-v0.10.2+dev",
        "rust-v0.10.2/other",
    ] {
        let mut data = release();
        data["tag_name"] = json!(tag);
        data["html_url"] = json!(format!("{RELEASES}/tag/{tag}"));
        assert!(mac(&data, "0.1.0").is_err(), "{tag}");
    }
    for (field, value) in [
        ("draft", json!(true)),
        ("prerelease", json!(true)),
        (
            "html_url",
            json!("https://github.com/other/RTools/releases/tag/rust-v0.10.2"),
        ),
        ("assets", Value::Null),
    ] {
        let mut data = release();
        data[field] = value;
        assert!(mac(&data, "0.1.0").is_err(), "{field}");
    }
    assert!(serde_json::from_slice::<Metadata>(b"unexpected body").is_err());
}

#[test]
fn selects_only_the_matching_architecture_and_package_kind() {
    let data = serde_json::from_value(release()).unwrap();
    for (arch, target) in [("x86_64", "x64"), ("aarch64", "arm64")] {
        let get = |os| resolve(&data, "0.1.0", os, arch).unwrap().unwrap();
        let path = format!("{RELEASES}/download/rust-v0.10.2/RTools-0.10.2");
        let win = get("windows");
        assert_eq!(
            win.download,
            Some(format!("{path}-windows-{target}-setup.exe"))
        );
        assert_eq!(win.portable, Some(format!("{path}-windows-{target}.zip")));
        let mac = get("macos");
        assert_eq!(mac.download, Some(format!("{path}-macos-{target}.dmg")));
        assert_eq!(mac.portable, None);
    }
    for (os, arch) in [("windows", "x86"), ("linux", "x86_64")] {
        let unsupported = resolve(&data, "0.1.0", os, arch).unwrap().unwrap();
        assert_eq!((unsupported.download, unsupported.portable), (None, None));
    }
}

#[test]
fn invalid_or_missing_asset_only_offers_the_release_page() {
    for (field, value) in [
        ("name", json!("RTools-0.10.2-macos-arm64.dmg")),
        ("state", json!("starter")),
        ("size", json!(0)),
        (
            "browser_download_url",
            json!("https://example.org/RTools-0.10.2-macos-x64.dmg"),
        ),
        (
            "browser_download_url",
            json!(format!(
                "{RELEASES}/download/rust-v0.10.1/RTools-0.10.2-macos-x64.dmg"
            )),
        ),
    ] {
        let mut data = release();
        data["assets"][0][field] = value;
        let update = mac(&data, "0.1.0").unwrap().unwrap();
        assert_eq!(update.download, None, "{field}");
        assert_eq!(update.page, format!("{RELEASES}/tag/rust-v0.10.2"));
    }
    let mut data = release();
    data["assets"] = json!([]);
    assert_eq!(mac(&data, "0.1.0").unwrap().unwrap().download, None);
}

#[test]
#[ignore = "手动验证 GitHub 公开接口，默认测试不联网"]
fn github_latest() {
    let metadata = fetch(0).unwrap();
    for os in ["macos", "windows"] {
        for arch in ["x86_64", "aarch64"] {
            let latest = resolve(&metadata, "0.0.0", os, arch).unwrap().unwrap();
            assert!(latest.download.is_some());
            assert_eq!(latest.portable.is_some(), os == "windows");
            println!("{} {os} {arch} OK", latest.version);
        }
    }
}
