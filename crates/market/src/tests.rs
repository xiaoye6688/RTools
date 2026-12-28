//! 安装测试仅使用内存构造的目录和插件包。

use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[test]
#[ignore = "需要网络，仅请求公开的官方市场 JSON，不下载插件包"]
fn live_catalog_only() {
    let rows = list().unwrap();
    let compatible = rows.iter().filter(|r| r.compatibility().is_ok()).count();
    println!("市场有效条目 {}，通过目录预检 {compatible}", rows.len());
    assert!(!rows.is_empty());
}

fn manifest() -> Value {
    json!({
        "id": "test-app", "name": "中文测试样例", "author":"本地样例",
        "version": "1.2.0", "entry": "dist/index.js", "permissions": ["clipboard"],
        "minAppVersion": "1.1.8.0", "nativeComponents": [],
        "targets":[{"platform": std::env::consts::OS, "arch": "any", "runtime": "electron"}]
    })
}

fn row(zip: &[u8]) -> Value {
    let mut item = manifest();
    item["pluginId"] = json!("test-app");
    item["downloadUrl"] =
        json!("https://cdn.ztools.cn/plugins-v2/sample/test-app/test-app-1.2.0.zip");
    item["sha256"] = json!(format!("{:x}", Sha256::digest(zip)));
    item["size"] = json!(zip.len());
    item["minZToolsVersion"] = json!("2.0.0");
    item["platforms"] = json!([std::env::consts::OS]);
    item
}

fn listings(source: &Value) -> Vec<Listing> {
    catalog::parse(&serde_json::to_vec(source).unwrap()).unwrap()
}

fn fixture(data: Value, extra: impl FnOnce(&mut ZipWriter<Cursor<Vec<u8>>>)) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default();
    zip.start_file("plugin.json", options).unwrap();
    zip.write_all(&serde_json::to_vec(&data).unwrap()).unwrap();
    zip.add_directory("dist/", options).unwrap();
    zip.start_file("dist/index.js", options).unwrap();
    zip.write_all(b"// No executable fixture.").unwrap();
    extra(&mut zip);
    zip.finish().unwrap().into_inner()
}

// 只有虚拟目录和它对应的包可访问，测试不调用 HTTP 客户端。
fn simulated_install(bytes: &[u8], root: &Path) -> Result<PathBuf, String> {
    let directory = json!({"plugins": [row(bytes)]});
    let item = listings(&directory).remove(0);
    install_with(&item, root, |url, limit| {
        if url == CATALOG {
            Ok(serde_json::to_vec(&directory).unwrap())
        } else {
            assert_eq!(Some(url), item.download_url());
            assert_eq!(Some(limit), item.download_size());
            Ok(bytes.to_vec())
        }
    })
}

#[test]
fn installs_only_manifest_and_js_without_overwriting_existing_plugins() {
    let bytes = fixture(manifest(), |zip| {
        zip.start_file("dist/helper.js", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"// fixture").unwrap();
        zip.start_file("icon.svg", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"<svg/>").unwrap();
    });
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    let installed = simulated_install(&bytes, &root).unwrap();
    assert_eq!(installed, root.canonicalize().unwrap().join("test-app"));
    assert!(installed.join("plugin.json").is_file());
    assert!(installed.join("dist/index.js").is_file());
    assert!(!installed.join("icon.svg").exists());
    let helper = installed.join("dist/helper.js");
    assert_eq!(fs::read_to_string(&helper).unwrap(), "// fixture");
    fs::write(&helper, "local").unwrap();
    assert!(simulated_install(&bytes, &root).is_err());
    assert_eq!(fs::read_to_string(helper).unwrap(), "local");
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
}

#[test]
fn ignores_bundled_sources_and_tests_without_installing_them() {
    let bytes = fixture(manifest(), |zip| {
        for name in [
            "src/helper.ts",
            "src/index.tsx",
            "tests/index.test.mjs",
            "tests/worker-harness.mjs",
            "tests/fixtures/decode-macos.swift",
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"// Unused development file").unwrap();
        }
    });
    let tmp = tempfile::tempdir().unwrap();
    let dir = simulated_install(&bytes, &tmp.path().join("plugins")).unwrap();
    assert!(dir.join("dist/index.js").is_file());
    assert!(!dir.join("src").exists());
    assert!(!dir.join("tests").exists());
}

#[test]
fn accepts_catalog_variants_and_removes_revoked_or_duplicate_ids() {
    let active = row(b"data");
    let mut revoked = active.clone();
    revoked["revoked"] = json!(true);
    let mut draft = active.clone();
    draft["draft"] = json!(true);
    for value in [
        json!([active]),
        json!({"plugins":[active]}),
        json!({"list":[active]}),
    ] {
        let list = listings(&value);
        assert_eq!(list.len(), 1);
        assert!(list[0].compatibility().is_ok());
        assert_eq!(list[0].permissions, ["clipboard"]);
    }
    assert!(listings(&json!([draft])).is_empty());
    assert!(listings(&json!([revoked])).is_empty());
    assert!(listings(&json!([active, revoked])).is_empty());
    revoked["id"] = json!("ambiguous");
    assert!(listings(&json!([active, revoked])).is_empty());
    assert!(listings(&json!([active, active])).is_empty());
    assert!(catalog::parse(b"{}").is_err());
}

#[test]
fn denies_untrusted_downloads_and_bad_integrity_metadata() {
    for url in [
        "http://cdn.ztools.cn/plugins-v2/sample/test-app/test-app-1.2.0.zip",
        "https://cdn.ztools.cn.evil.example/plugins-v2/sample/test-app/test-app-1.2.0.zip",
        "https://cdn.ztools.cn@evil.example/plugins-v2/sample/test-app/test-app-1.2.0.zip",
        "https://cdn.ztools.cn/plugins-v2/../test-app/test-app-1.2.0.zip",
        "https://cdn.ztools.cn/plugins-v2/%2f/test-app/test-app-1.2.0.zip",
        "https://cdn.ztools.cn/plugins-v2/sample/test-app/test-app-1.2.0.zip?token=foo",
        "https://cdn.ztools.cn/plugins-v2/sample/test-app/test-app-1.2.1.zip",
    ] {
        let mut item = row(b"sample");
        item["downloadUrl"] = json!(url);
        let listing = listings(&json!([item])).remove(0);
        assert!(listing.compatibility().is_err(), "{url}");
        assert!(listing.download_url().is_none());
    }
    for (key, value) in [
        ("size", json!(0)),
        ("size", json!(DOWNLOAD_LIMIT + 1)),
        ("sha256", json!("abcd")),
        ("sha256", json!("x".repeat(64))),
        ("checksum", json!("1".repeat(64))),
        ("file_size", json!(65536)),
    ] {
        let mut item = row(b"sample");
        item[key] = value;
        assert!(
            listings(&json!([item]))[0].compatibility().is_err(),
            "{key}"
        );
    }
}

#[test]
fn handles_permission_free_plugins_and_normalizes_relative_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let mut data = manifest();
    let fields = data.as_object_mut().unwrap();
    fields.remove("permissions");
    fields.remove("targets");
    data["entry"] = json!("./dist/index.js");
    let bytes = fixture(data, |_| {});
    let mut item = row(&bytes);
    item["permissions"] = json!([]);
    let source = json!([item]);
    let listing = listings(&source).remove(0);
    let installed = install_with(&listing, &tmp.path().join("plugins"), |url, _| {
        Ok(if url == CATALOG {
            serde_json::to_vec(&source).unwrap()
        } else {
            bytes.clone()
        })
    })
    .unwrap();
    assert!(installed.join("dist/index.js").is_file());
}

#[test]
fn blocks_unsupported_catalog_permissions_targets_and_host_requirements_before_fetch() {
    for (key, value) in [
        (
            "targets",
            json!([{"platform":"other","runtime":"electron"}]),
        ),
        (
            "targets",
            json!([{"platform":std::env::consts::OS,"runtime":"electron","arch":"unsupported"}]),
        ),
        ("targets", json!([])),
        ("platforms", json!(["other"])),
        ("requireAdmin", json!(true)),
        ("minAppVersion", json!("1.3.3.5")),
        ("minZToolsVersion", json!("3.0.0")),
        ("requiredCapabilities", json!(["net"])),
        ("nativeComponents", json!(["native.node"])),
        ("permissions", json!(["fs"])),
        ("permissions", json!(["clipboard", "clipboard"])),
        ("permissions", json!("clipboard")),
        ("permissions", json!(null)),
        ("entry", json!("../../other.js")),
    ] {
        let mut item = row(b"sample");
        item[key] = value;
        let listing = listings(&json!([item])).remove(0);
        assert!(listing.compatibility().is_err(), "{key}");
        assert!(install_with(&listing, Path::new("."), |_, _| panic!("unexpected fetch")).is_err());
    }
}

#[test]
fn refuses_removed_changed_or_corrupt_packages_before_any_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    let selected = listings(&json!([row(b"original")])).remove(0);
    for replacement in [json!([]), json!([row(b"replaced")])] {
        let err = install_with(&selected, &root, |url, _| {
            assert_eq!(url, CATALOG);
            Ok(serde_json::to_vec(&replacement).unwrap())
        })
        .unwrap_err();
        assert!(err.contains("变更"));
    }
    for (body, message) in [("wrong", "大小"), ("replaced", "SHA-256")] {
        let err = install_with(&selected, &root, |url, _| {
            if url == CATALOG {
                Ok(serde_json::to_vec(&json!([row(b"original")])).unwrap())
            } else {
                Ok(body.as_bytes().to_vec())
            }
        })
        .unwrap_err();
        assert!(err.contains(message), "{err}");
    }
    assert!(!root.exists());
}

#[test]
fn checks_identity_permissions_and_platform_again_inside_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    for (key, value) in [
        ("id", json!("other-app")),
        ("pluginId", json!("other-app")),
        ("version", json!("0.0.0")),
        ("name", json!("其他插件")),
        ("entry", json!("dist/other.js")),
        ("entry", json!("C:/dist/index.js")),
        ("permissions", json!([])),
        ("permissions", json!(["clipboard", "network"])),
        (
            "targets",
            json!([{"platform":"other","runtime":"electron"}]),
        ),
        ("requireAdmin", json!(true)),
        ("nativeComponents", json!([{"name":"abc"}])),
        ("revoked", json!(true)),
    ] {
        let mut altered = manifest();
        altered[key] = value;
        let bytes = fixture(altered, |_| {});
        assert!(simulated_install(&bytes, &root).is_err(), "{key}");
        assert!(!root.exists());
    }
}

#[test]
fn rejects_archive_traversal_native_files_case_collisions_and_symlinks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    for path in [
        "../outside.js",
        "dist/../outside.js",
        "dist/./index.js",
        "/dist/other.js",
        "dist//bad.js",
        "dist/CON.js",
        "dist/Lpt1.js",
        "dist/NUL.js",
        "dist/hidden:stream.js",
        "dist/bad./foo.js",
        "dist/a /x.js",
        "C:/temp/file.txt",
        r"dist\..\bad.js",
        "dist/INDEX.js",
        "native.node",
        "src/addon.node",
        "dist/worker.mjs",
        "tests/worker.swift",
        "tests/fixtures/helper.dylib",
        "dist/index.tsx",
        "dist/addon.dll",
        "addon.dylib",
        "dist/native.wasm",
        "outside.js",
        "dist/1/2/3/4/5/6/too-deep.js",
    ] {
        let bytes = fixture(manifest(), |zip| {
            zip.start_file(path, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"// fixture").unwrap();
        });
        assert!(simulated_install(&bytes, &root).is_err(), "{path}");
    }
    let bytes = fixture(manifest(), |zip| {
        zip.add_symlink("dist/link.js", "index.js", SimpleFileOptions::default())
            .unwrap();
    });
    assert!(simulated_install(&bytes, &root).is_err());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn limits_script_size_count_and_encoding() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plugins");
    for content in [vec![b'x'; 2 * 1024 * 1024], vec![0xff], vec![0_u8]] {
        let bytes = fixture(manifest(), |zip| {
            zip.start_file("dist/helper.js", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&content).unwrap();
        });
        assert!(simulated_install(&bytes, &root).is_err());
    }
    let bytes = fixture(manifest(), |zip| {
        for i in 0..64 {
            zip.start_file(format!("dist/script{i}.js"), SimpleFileOptions::default())
                .unwrap();
        }
    });
    assert!(simulated_install(&bytes, &root).is_err());
    assert!(!root.exists());
}
