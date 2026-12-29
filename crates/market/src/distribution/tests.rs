use super::*;
use crate::{Runtime, version};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn seed() -> Value {
    serde_json::from_slice(SEED).unwrap()
}

fn online(item: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"schema":1,"plugins":[item]})).unwrap()
}

fn revised_js(version: &str, rights: &[&str]) -> (Value, Vec<u8>) {
    let mut row = seed()["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "text-stats")
        .unwrap()
        .clone();
    row["version"] = json!(version);
    row["permissions"] = json!(rights);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let manifest = json!({"id":row["id"],"name":row["name"],"permissions":rights,
        "entry":"index.js","version":version,"description":row["description"]});
    for (name, content) in [
        ("plugin.json", manifest.to_string()),
        ("index.js", format!("// version {version}")),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    row["sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
    row["size"] = json!(bytes.len());
    (row, bytes)
}

fn fetch<'a>(
    row: &'a Value,
    bytes: &'a [u8],
) -> impl FnMut(&str, u64) -> Result<Vec<u8>, String> + 'a {
    move |url, limit| {
        assert!(url.starts_with(registry::SITE));
        if url.ends_with("/catalog.json") {
            return Ok(online(row));
        }
        assert_eq!(
            url,
            format!(
                "{}/packages/{}/{}.zip",
                registry::SITE,
                row["id"].as_str().unwrap(),
                row["version"].as_str().unwrap()
            )
        );
        assert_eq!(limit, row["size"].as_u64().unwrap());
        Ok(bytes.to_vec())
    }
}

fn from_row(row: &Value) -> Listing {
    registry::parse(&online(row), false).unwrap().remove(0)
}

#[test]
fn stable_releases_have_unambiguous_numeric_order() {
    assert!(version("1.10.0") > version("1.9.99"));
    for invalid in [
        "1.0",
        "1.0.0-beta",
        "-1.0.0",
        "1.0.0.1",
        "1.0.01",
        "4294967296.1.1",
        "+1.0.0",
        "",
    ] {
        assert!(version(invalid).is_none());
    }
}

#[test]
fn rejects_invalid_catalog_sources_and_dangerous_paths() {
    let mut index = seed();
    let row = index["plugins"][0].clone();
    index["plugins"].as_array_mut().unwrap().push(row.clone());
    assert!(registry::parse(&serde_json::to_vec(&index).unwrap(), false).is_err());
    for (key, val) in [
        ("id", json!("..")),
        ("id", json!("CON")),
        ("id", json!("nul")),
        ("entry", json!("../index.js")),
        ("sha256", json!("bad")),
        ("size", json!(0)),
        ("version", json!("1..0")),
        ("downloadUrl", json!("https://invalid.example/script")),
    ] {
        let mut item = row.clone();
        item[key] = val;
        assert!(registry::parse(&online(&item), false).is_err(), "{key}");
    }
    let mut item = row;
    item["permissions"] = json!(["network"]);
    assert!(from_row(&item).compatibility().is_err());
}

#[test]
fn embedded_packages_install_offline_and_never_replace_existing_folders() {
    let dir = tempfile::tempdir().unwrap();
    let listings = bundled().unwrap();
    assert_eq!(listings.len(), 3);
    for item in listings {
        let current = apply_with(&item, dir.path(), None, |_, _| panic!("no network")).unwrap();
        let receipt = managed::inspect(&current).unwrap().unwrap();
        assert_eq!(receipt.id, item.id);
        assert_eq!(receipt.permissions, item.permissions);
        assert_eq!(receipt.runtime, item.runtime);
        assert!(!item.updates(&receipt));
        assert!(install(&item, dir.path()).is_err());
        managed::uninstall(&current, &receipt).unwrap();
        assert!(!current.exists());
    }
}

#[test]
fn reviewed_upgrade_is_automatic_until_new_permissions_require_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let first = bundled()
        .unwrap()
        .into_iter()
        .find(|i| i.id == "text-stats")
        .unwrap();
    let path = install(&first, root).unwrap();
    let old = managed::inspect(&path).unwrap().unwrap();
    let (row, bytes) = revised_js("1.9.0", &[]);
    let item = from_row(&row);
    let auto = Some((&old, UpdateMode::Automatic));
    let flag = path.join(managed::MARKER).join("disabled");
    fs::create_dir(&flag).unwrap();
    assert!(apply_with(&item, root, auto, |_, _| panic!()).is_err());
    fs::remove_dir(&flag).unwrap();
    apply_with(&item, root, auto, fetch(&row, &bytes)).unwrap();
    let new = managed::inspect(&path).unwrap().unwrap();
    assert_eq!(new.version, "1.9.0");
    assert_eq!(
        fs::read_to_string(path.join("index.js")).unwrap(),
        "// version 1.9.0"
    );
    assert!(!item.updates(&new));
    assert!(!first.updates(&new));
    let (row, bytes) = revised_js("1.10.0", &["clipboard"]);
    let item = from_row(&row);
    assert!(item.requests_more(&new));
    assert!(
        apply_with(
            &item,
            root,
            Some((&new, UpdateMode::Automatic)),
            |_, _| panic!()
        )
        .is_err()
    );
    assert_eq!(managed::inspect(&path).unwrap(), Some(new.clone()));
    apply_with(
        &item,
        root,
        Some((&new, UpdateMode::Confirmed)),
        fetch(&row, &bytes),
    )
    .unwrap();
    assert_eq!(managed::inspect(&path).unwrap().unwrap().version, "1.10.0");
}

#[test]
fn rechecks_withdrawals_hash_and_manifest_before_installing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("plugins");
    let (mut row, bytes) = revised_js("2.0.1", &[]);
    let item = from_row(&row);
    let withdrawn = br#"{"schema":1,"plugins":[]}"#;
    assert!(apply_with(&item, &root, None, |_, _| Ok(withdrawn.to_vec())).is_err());
    let mut corrupt = bytes.clone();
    corrupt[0] ^= 1;
    assert!(
        apply_with(&item, &root, None, fetch(&row, &corrupt))
            .unwrap_err()
            .contains("SHA")
    );
    let mut wrong_id = item.clone();
    wrong_id.id = "../other".into();
    assert!(apply_with(&wrong_id, &root, None, |_, _| panic!()).is_err());
    let mut short = bytes.clone();
    short.pop();
    assert!(
        apply_with(&item, &root, None, fetch(&row, &short))
            .unwrap_err()
            .contains("大小")
    );
    row["name"] = json!("替换名称");
    assert!(
        apply_with(&item, &root, None, fetch(&row, &bytes))
            .unwrap_err()
            .contains("变更")
    );
    assert!(apply_with(&from_row(&row), &root, None, fetch(&row, &bytes)).is_err());
    let mut wrong_runtime = item;
    wrong_runtime.runtime = Runtime::Wasm;
    assert!(apply_with(&wrong_runtime, &root, None, fetch(&row, &bytes)).is_err());
    assert!(!root.exists());
}
