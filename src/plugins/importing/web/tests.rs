use super::*;
use rtools_plugins::extension::Kind;

/// 显式导出到新目录供离线审读，不运行脚本、不访问已安装插件。
#[test]
#[ignore = "需要 RTOOLS_UTOOLS_WEB_SOURCE 和全新隔离目录 RTOOLS_UTOOLS_WEB_EXPORT"]
fn export_web_snapshot_for_review() {
    use crate::plugins::importing::Import;
    let source = PathBuf::from(std::env::var_os("RTOOLS_UTOOLS_WEB_SOURCE").unwrap());
    let out = PathBuf::from(std::env::var_os("RTOOLS_UTOOLS_WEB_EXPORT").unwrap());
    assert!(source.is_absolute() && out.is_absolute());
    let Import::Web(web) = Import::preview(&source).unwrap() else {
        panic!("请选择网页插件");
    };
    fs::create_dir(&out).unwrap();
    let installed = web.install(&out).unwrap();
    assert!(installed.starts_with(&out));
    assert_eq!(rtools_plugins::discover(&out).len(), 1);
    println!("Web snapshot: {}", web.id);
}

fn web() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path();
    fs::write(
        source.join("plugin.json"),
        json!({
            "main": "/index.html",
            "pluginName": "统计字数",
            "permissions": ["native", "network", "files.read", "screenshot"],
            "origins": ["https://example.org"],
            "features": [{"code":"words","cmds":[{"type":"over","label":"统计字数"}]}]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        source.join("index.html"),
        r#"<!doctype html>
        <!-- <script src="missing.js"></script> -->
        <script TYPE="module" sRc = './main.js?v=1'></script>"#,
    )
    .unwrap();
    fs::write(source.join("main.js"), "window.ready = true").unwrap();
    dir
}

#[test]
fn webpage_import_is_an_offline_snapshot_not_a_permission_transfer() {
    let src = web();
    let root = tempfile::tempdir().unwrap();
    let private = src.path().join("node_modules");
    fs::create_dir(&private).unwrap();
    fs::write(private.join("ignored.js"), "ignored").unwrap();
    fs::write(src.path().join("unused.exe"), "ignored").unwrap();
    let p = preview(src.path()).unwrap();
    assert_eq!(p.id, preview(&src.path().join("plugin.json")).unwrap().id);
    assert_eq!(p.features[0].cmds, ["统计字数"]);
    fs::write(src.path().join("main.js"), "newer").unwrap();
    drop(src);
    let dir = p.install(root.path()).unwrap();
    assert!(!dir.join("node_modules").exists() && !dir.join("unused.exe").exists());
    assert_eq!(
        fs::read_to_string(dir.join("main.js")).unwrap(),
        "window.ready = true"
    );
    let index = fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(index.find("rtools-utools.js").unwrap() < index.find("main.js").unwrap());
    let plugins = rtools_plugins::discover(root.path());
    assert_eq!(plugins.len(), 1);
    let installed = &plugins[0];
    assert_eq!(installed.id, p.id);
    let ext = &installed.extension;
    assert_eq!(ext.kind, Kind::Webview);
    assert_eq!(ext.commands, ["统计字数"]);
    assert!(!ext.files && !ext.screenshot && ext.origins.is_empty() && ext.tools.is_empty());
    assert!(p.install(root.path()).is_err());
}

#[test]
fn missing_bundles_and_external_scripts_are_reported_before_install() {
    let dir = web();
    for src in [
        "missing.js",
        "https://example.org/index.js",
        "//example.org/index.js",
    ] {
        fs::write(
            dir.path().join("index.html"),
            format!("<script src='{src}'></script>"),
        )
        .unwrap();
        assert!(preview(dir.path()).unwrap_err().contains(src));
    }
    for key in [
        "",
        "C:/x.html",
        "//example.org",
        "..",
        "./../index.html",
        "main.js",
    ] {
        fs::write(
            dir.path().join("plugin.json"),
            json!({
                "main":key,"features":[{"code":"test","cmds":["test"]}]
            })
            .to_string(),
        )
        .unwrap();
        assert!(preview(dir.path()).is_err());
    }
}

#[test]
fn optional_preload_never_enables_node_or_runs_twice() {
    let dir = web();
    fs::write(
        dir.path().join("plugin.json"),
        json!({
            "main":"index.html","preload":"./pre.js","features":[{"code":"show","cmds":["test"]}]
        })
        .to_string(),
    )
    .unwrap();
    let pre = dir.path().join("pre.js");
    fs::write(&pre, "require('fs')").unwrap();
    assert!(preview(dir.path()).is_err());
    fs::write(&pre, "window.ready = true;").unwrap();
    for source in ["<head></head>", "<script src=pre.js></script>"] {
        fs::write(dir.path().join("index.html"), source).unwrap();
        let result = preview(dir.path()).unwrap();
        let html = std::str::from_utf8(&result.snapshot.files["index.html"]).unwrap();
        assert_eq!(html.matches("pre.js").count(), 1);
        assert!(html.find("rtools-utools.js").unwrap() < html.find("pre.js").unwrap());
    }
}

#[test]
fn strips_only_an_unused_electron_binding_from_an_offline_webpage() {
    let dir = web();
    fs::write(
        dir.path().join("plugin.json"),
        json!({
            "main":"index.html","preload":"pre.js","features":[{"code":"list","cmds":["list"]}]
        })
        .to_string(),
    )
    .unwrap();
    let script = dir.path().join("pre.js");
    fs::write(&script, "const electron = require('electron')").unwrap();
    let p = preview(dir.path()).unwrap();
    assert_eq!(p.snapshot.files["pre.js"], b"void 0;");
    fs::write(dir.path().join("main.js"), "electron.shell.openPath('.')").unwrap();
    assert!(preview(dir.path()).is_err());
    fs::write(dir.path().join("main.js"), "void 0;").unwrap();
    for source in [
        "const electron = require('electron'); electron.shell.openPath('.')",
        "const { shell } = require('electron')",
        "const electron = require('fs')",
    ] {
        fs::write(&script, source).unwrap();
        assert!(preview(dir.path()).is_err());
    }
}
