use super::*;
use crate::discover;
use serde_json::json;
use std::fs;

#[test]
fn webview_accepts_only_explicit_https_origins_and_complete_file_matches() {
    let permissions = ["files.read".into(), "network".into()];
    let mut raw = json!({
        "type":"webview", "fileTypes":[".PNG", "png", "Jpg"],
        "origins":["https://example.org"],"commands":["查图"]
    });
    let ext = Extension::parse(raw.clone(), "index.html", &permissions).unwrap();
    assert!(ext.matches_files(&["a.PnG".into(), "b.jpg".into()]));
    assert!(!ext.matches_files(&[]));
    assert!(!ext.matches_files(&["a.PnG".into(), "b.txt".into()]));
    assert!(Extension::parse(raw.clone(), "index.html", &[]).is_err());
    for address in [
        "https://*.org",
        "https://example.org/a",
        "http://example.org",
        "https://x@a.org",
    ] {
        raw["origins"] = json!([address]);
        assert!(Extension::parse(raw.clone(), "index.html", &permissions).is_err());
    }
}

#[test]
fn passing_original_paths_requires_both_native_and_read_access() {
    let node = json!({"type":"node"});
    let path_only = ["native".into(), "files.path".into()];
    let read_path = ["files.read".into(), "files.path".into()];
    assert!(Extension::parse(node.clone(), "main.js", &path_only).is_err());
    assert!(Extension::parse(json!({"type":"js"}), "main.js", &read_path).is_err());
    assert!(Extension::parse(json!({"type":"webview"}), "index.html", &read_path).is_err());
    let mut permissions = vec!["native".into(), "files.read".into()];
    let snapshot = Extension::parse(node.clone(), "main.js", &permissions).unwrap();
    assert!(!snapshot.file_paths);
    permissions.push("files.path".into());
    let original = Extension::parse(node, "main.js", &permissions).unwrap();
    assert!(original.file_paths);
}

#[test]
fn manifest_cannot_enable_an_unapproved_runtime_or_change_after_selection() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("photo");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("app.js"), "throw 'not run'").unwrap();
    fs::write(dir.join("app.html"), "").unwrap();
    let write = |m: serde_json::Value| fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
    let mut raw = json!({"id":"photo","name":"Photo","type":"node","entry":"app.js"});
    write(raw.clone());
    assert!(discover(temp.path()).is_empty());
    raw["permissions"] = json!(["native"]);
    write(raw);
    let plugin = discover(temp.path()).pop().unwrap();
    assert_eq!(plugin.extension.kind, Kind::Node);
    assert!(crate::package::load(&dir).is_err());
    plugin.extension.verify(&dir, "photo").unwrap();
    write(json!({"id":"photo","name":"Photo","type":"webview","main":"app.html"}));
    assert!(plugin.extension.verify(&dir, "photo").is_err());
    assert_eq!(discover(temp.path())[0].extension.kind, Kind::Webview);
}

#[test]
fn private_data_is_not_part_of_script_modules() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("plugin.json"),
        r#"{"id":"test","name":"测试","entry":"app.js"}"#,
    )
    .unwrap();
    fs::write(dir.join("app.js"), "").unwrap();
    fs::create_dir(dir.join(".rtools")).unwrap();
    fs::write(dir.join(".rtools/data.js"), "private").unwrap();
    assert_eq!(crate::package::load(dir).unwrap().modules.len(), 1);
}
