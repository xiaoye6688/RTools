use super::*;
use crate::utools::preview;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const MANIFEST: &str =
    r#"{"name":"Multi","preload":"src/pre.js","features":[{"code":"demo","cmds":["demo"]}]}"#;

#[test]
fn zip_import_installs_only_referenced_files_from_the_approved_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("sample.zip");
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("plugin.json", MANIFEST),
        ("src/pre.js", "require('../lib'); require('../plugin.json')"),
        ("lib/index.js", "module.exports = require('./number')"),
        ("lib/number.json", "{\"answer\":42}"),
        ("lib/unrelated.js", "require('fs')"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    fs::write(&src, zip.finish().unwrap().into_inner()).unwrap();
    let approved = preview(&src).unwrap();
    fs::write(&src, "not an archive anymore").unwrap();
    let installed = approved.install(&root.path().join("plugins")).unwrap();
    assert!(!installed.join("lib/unrelated.js").exists());
    let graph = local(&installed, "src/pre.js").unwrap();
    assert_eq!(graph.files.len(), 4);
    assert_eq!(graph.imports["src/pre.js"]["../lib"], "lib/index.js");
    assert_eq!(graph.files["lib/number.json"], "{\"answer\":42}");
}

#[test]
fn rejects_escaping_dangerous_or_dynamic_imports_before_reading_targets() {
    for bad in [
        "require(name)",
        "require('x' + 'y')",
        "require('node:fs')",
        "require('../outside')",
        "require('./.rtools/config')",
        "require('fs/promises')",
        "require('C:/outside')",
        "require('./NUL.js')",
        "require('//server/share')",
        "require('child_process')",
        "require('./x:stream')",
        "process.env.PATH",
    ] {
        let result = collect("pre.js", &mut |name, _| {
            assert_eq!(name, "pre.js", "{bad}");
            Ok(Some(bad.into()))
        });
        assert!(result.is_err(), "{bad}");
    }
}

#[test]
fn module_limit_and_total_size_include_json_dependencies() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let mut code = String::new();
    for n in 0..MAX_MODULES {
        fs::write(dir.join(format!("{n}.js")), "module.exports=1").unwrap();
        code.push_str(&format!("require('./{n}');"));
    }
    fs::write(dir.join("main.js"), code).unwrap();
    assert!(local(dir, "main.js").is_err());
    fs::write(dir.join("main.js"), "require('./large.json')").unwrap();
    fs::write(
        dir.join("large.json"),
        format!("\"{}\"", "a".repeat(MAX_SCRIPT_BYTES - 2)),
    )
    .unwrap();
    assert!(local(dir, "main.js").is_err());
    fs::write(dir.join("large.json"), "not json").unwrap();
    assert!(local(dir, "main.js").is_err());
}

#[cfg(unix)]
#[test]
fn dependency_folders_must_not_be_links() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("plugin");
    fs::create_dir(&dir).unwrap();
    fs::write(root.path().join("helper.js"), "module.exports = 2").unwrap();
    std::os::unix::fs::symlink(root.path(), dir.join("data")).unwrap();
    fs::write(dir.join("main.js"), "require('./data/helper')").unwrap();
    assert!(local(&dir, "main.js").is_err());
}
