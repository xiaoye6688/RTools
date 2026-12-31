use super::*;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

fn open_zip(paths: &[&str]) -> Result<Archive, String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.zip");
    let mut zip = ZipWriter::new(File::create_new(&path).unwrap());
    for &name in paths {
        let options = SimpleFileOptions::default();
        if name.ends_with('/') {
            zip.add_directory(name, options).unwrap();
        } else {
            zip.start_file(name, options).unwrap();
            zip.write_all(b"{}").unwrap();
        }
    }
    drop(zip.finish().unwrap());
    Archive::open(&path)
}

#[test]
fn nested_plugin_is_relative_to_its_only_manifest() {
    for dirs in [vec![], vec!["project/", "project/output/"]] {
        let mut paths = dirs;
        paths.extend([
            "project/output/plugin.json",
            "project/output/scripts/run.js",
            "project/output/scripts/items.json",
        ]);
        let mut archive = open_zip(&paths).unwrap();
        assert!(archive.contains("scripts/run.js"));
        assert!(!archive.contains("project/output/scripts/run.js"));
        assert!(!archive.contains("scripts/RUN.js"));
        assert!(!archive.contains("../plugin.json"));
        assert_eq!(archive.text("scripts/items.json", 2).unwrap(), "{}");
        assert!(archive.text("scripts/items.json", 1).is_err());
    }
}

#[test]
fn finder_sidecars_never_become_plugin_assets() {
    let archive = open_zip(&[
        "demo/plugin.json",
        "demo/js/preload.js",
        ".DS_Store",
        "__MACOSX/",
        "__MACOSX/._demo",
        "__MACOSX/demo/",
        "__MACOSX/demo/._plugin.json",
        "__MACOSX/demo/js/._preload.js",
    ])
    .unwrap();
    assert_eq!(archive.names(), ["js/preload.js", "plugin.json"]);
    let archive = open_zip(&[
        "folder/output/plugin.json",
        "folder/.DS_Store",
        "folder/output/.DS_Store",
        "__MACOSX/folder/._.DS_Store",
    ])
    .unwrap();
    assert_eq!(archive.names(), ["plugin.json"]);
}

#[test]
fn finder_names_do_not_exempt_unrelated_files_or_conflicting_paths() {
    for extra in [
        "demo/",
        "project/.DS_Store.js",
        "project/demo2/",
        "project/another.js",
        "project/plugin.json",
        "__MACOSX/second/plugin.json",
        "__MACOSX/project/demo/._PLUGIN.JSON",
        "__MACOSX/project/demo/._not-in-package.js",
        "__MACOSX/project/demo/../entry",
        "__MACOSX/project/demo/link.js",
        "__MACOSX/project/unrelated/",
    ] {
        assert!(
            open_zip(&["project/demo/plugin.json", extra]).is_err(),
            "{extra}"
        );
    }
    assert!(open_zip(&["a/b/c/d/e/f/g/h/i/j/plugin.json"]).is_err());
    assert!(open_zip(&["__MACOSX/plugin.json"]).is_err());
    assert!(open_zip(&["plugin.json", "__MACOSX/extra.js"]).is_err());
}

#[test]
fn asar_paths_are_not_treated_as_finder_metadata() {
    let mut index = Index::default();
    index.insert("demo/plugin.json", Some((0, 1))).unwrap();
    index.insert("__MACOSX/._demo", Some((1, 1))).unwrap();
    assert!(index.files(false).is_err());
}
