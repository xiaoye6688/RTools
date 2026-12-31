use super::*;
use crate::package::{MAX_MANIFEST, MAX_SCRIPT_BYTES};
use serde_json::json;
use std::fs;

const SENTINEL: &str = "throw Error('DO-NOT-RUN')";

fn manifest() -> Value {
    json!({
        "name": "示例",
        "id": "untrusted",
        "preload": "./dist/preload.js",
        "main": "index.html",
        "platform": ["darwin","win32","linux"],
        "features": [
            {"code":"one", "cmds":[{"type":"regex"}, " 首个 ", "备用", "备用"], "explain":"说明"},
            {"code":"two", "cmds":"第二个", "description":"描述", "platform":["darwin","win32","linux"]},
            {"code":"elsewhere", "cmds":["其他系统"], "platform":"unsupported"},
            {"code":"rule", "cmds":[{"type":"files","label":"只收文件"}]}
        ]
    })
}

fn fixture(dir: &Path) {
    fs::create_dir_all(dir.join("dist")).unwrap();
    fs::write(dir.join("dist/preload.js"), SENTINEL).unwrap();
    fs::write(dir.join("plugin.json"), manifest().to_string()).unwrap();
}

#[test]
fn filters_unsupported_features_and_keeps_stable_identity() {
    let mut data = manifest();
    let first = parse(Path::new("a"), &data.to_string()).unwrap();
    assert!(first.id.starts_with("utools-"));
    assert_eq!(first.features.len(), 2);
    assert_eq!(first.features[0].cmds, ["首个", "备用"]);
    assert_eq!(first.features[1].cmds, ["第二个"]);
    assert_eq!(first.features[1].explain, "描述");
    assert_eq!(first.description, "说明");
    assert_eq!(first.entry, "dist/preload.js");
    data["features"].as_array_mut().unwrap().reverse();
    data["id"] = json!("another");
    let second = parse(Path::new("moved"), &data.to_string()).unwrap();
    assert_eq!(first.id, second.id);
    data["features"][2]["code"] = json!("changed");
    let third = parse(Path::new("moved"), &data.to_string()).unwrap();
    assert_ne!(first.id, third.id);
}

#[test]
fn falls_back_to_plugin_name_or_first_text_command_without_a_main_page() {
    let mut data = manifest();
    data.as_object_mut().unwrap().remove("main");
    data.as_object_mut().unwrap().remove("name");
    let dir = Path::new(".");
    assert_eq!(parse(dir, &data.to_string()).unwrap().name, "首个");
    data["pluginName"] = json!("名字");
    assert_eq!(parse(dir, &data.to_string()).unwrap().name, "名字");
}

#[test]
fn adding_rules_keeps_legacy_ids_and_ignores_non_text_triggers() {
    let minimal = json!({"preload":"main.js","features":[{"code":"a","cmds":["title"]}]});
    let original = parse(Path::new("."), &minimal.to_string()).unwrap();
    let mut extra = minimal.clone();
    let entries = extra["features"].as_array_mut().unwrap();
    entries.insert(
        0,
        json!({"code":"b","cmds":[{"type":"over","label":"selection"}]}),
    );
    entries.push(json!({"code":"unsupported","cmds":[
        {"type":"files","label":"files"},{"type":"img","label":"img"},
        {"type":"regex","label":"broken","match":"not a regex"},
        {"type":"over","label":"wrong","minLength":4,"maxLength":3}
    ]}));
    let plugin = parse(Path::new("."), &extra.to_string()).unwrap();
    assert_eq!(plugin.name, original.name);
    assert_eq!(plugin.id, original.id);
    assert_eq!(plugin.features.len(), 2);
    assert_eq!(plugin.features[0].cmds, ["selection"]);
}

#[test]
fn refuses_non_text_only_plugins_invalid_platform_or_ambiguous_codes() {
    let mut data = manifest();
    data["platform"] = json!(["unsupported"]);
    assert!(parse(Path::new("."), &data.to_string()).is_err());
    let mut data = manifest();
    for features in [
        json!([]),
        json!([{"code":"empty", "cmds":[]}]),
        json!([{"code":"rule", "cmds":[{"type":"regex","label":"正则"}]}]),
        json!([{"cmds":["无标识"]}]),
        json!([{"code":"a","cmds":["甲"]},{"code":"a","cmds":["乙"]}]),
        json!([{"code":"a","cmds":["甲"],"platform":"unsupported"}]),
    ] {
        data["features"] = features;
        assert!(parse(Path::new("."), &data.to_string()).is_err());
    }
}

#[test]
fn reserves_space_for_many_text_commands_and_reports_overflow() {
    let mut commands: Vec<_> = (0..32).map(|i| format!("命令 {i}")).collect();
    let mut data = manifest();
    let dir = Path::new(".");
    data["features"][0]["cmds"] = json!(commands);
    let parsed = parse(dir, &data.to_string()).unwrap();
    assert_eq!(parsed.features[0].cmds, commands);
    commands.push("超限".into());
    data["features"][0]["cmds"] = json!(commands);
    assert!(parse(dir, &data.to_string()).err().unwrap().contains("32"));
    data["features"][0]["cmds"] = json!(["文".repeat(81)]);
    assert!(parse(dir, &data.to_string()).err().unwrap().contains("80"));
    let entries: Vec<_> = (0..160)
        .map(|i| json!({"code":i.to_string(),"cmds":["命令"]}))
        .collect();
    data["features"] = json!(entries);
    assert_eq!(parse(dir, &data.to_string()).unwrap().features.len(), 160);
    data["features"]
        .as_array_mut()
        .unwrap()
        .push(json!({"code":"more","cmds":"更多"}));
    assert!(parse(dir, &data.to_string()).err().unwrap().contains("160"));
}

#[test]
fn refuses_mixed_or_unexpected_entries_even_if_local_files_exist() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("source");
    fixture(&dir);
    fs::write(root.path().join("outside.js"), "1").unwrap();
    fs::write(dir.join("index.html"), "1").unwrap();
    let mut data = manifest();
    for preload in [
        json!(null),
        json!(["dist/preload.js"]),
        json!("index.html"),
        json!("../outside.js"),
        json!("/dist/preload.js"),
        json!(r"dist\preload.js"),
        json!("C:/dist/preload.js"),
        json!("file:///outside.js"),
        json!("./dist/../dist/preload.js"),
        json!("missing.js"),
    ] {
        data["preload"] = preload;
        fs::write(dir.join("plugin.json"), data.to_string()).unwrap();
        assert!(preview(&dir).is_err());
    }
    let mut mixed = manifest();
    mixed["entry"] = json!("dist/preload.js");
    fs::write(dir.join("plugin.json"), mixed.to_string()).unwrap();
    assert!(preview(&dir).is_err());
}

#[test]
fn checks_common_node_dependencies_without_rejecting_comments_or_examples() {
    for source in [
        "",
        "  ",
        "bad\0data",
        "require('fs')",
        "\u{feff}require('fs')",
        "const p = require /*comment*/ ('path')",
        "window.require('electron')",
        "process.env.HOME",
        "__dirname",
        "module.exports = {}",
        "if(typeof module !== 'undefined' && module.exports){module.exports = require('fs')}",
        "if(typeof module !== 'undefined' && module.exports){module.exports = {}}; process.exit()",
        "import x from 'file.js'",
        "import('file.js')",
    ] {
        assert!(check_script(source).is_err(), "{source}");
    }
    for source in [
        "// require('fs')\nwindow.exports = {}",
        "/* process.env */ const title = \"require('os')\";",
        "window.exports = { process: { mode: 'none' } };",
        "const required = true; const myrequire = () => 1; myrequire();",
        "if(typeof module !== 'undefined' && module.exports){module.exports = { calc }}",
    ] {
        check_script(source).unwrap();
    }
}

#[test]
fn installs_exactly_the_reviewed_snapshot_without_running_or_copying_extras() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("project");
    fixture(&dir);
    let original = format!("\u{feff}{}\n", manifest());
    fs::write(dir.join("plugin.json"), &original).unwrap();
    fs::write(dir.join("index.html"), "unknown").unwrap();
    fs::write(dir.join("dist/extra.js"), "require('fs')").unwrap();
    fs::create_dir(dir.join(".rtools-market-v1")).unwrap();
    let snapshot = preview(&dir.join("plugin.json")).unwrap();
    assert_eq!(snapshot.id, preview(&dir).unwrap().id);
    assert!(!format!("{snapshot:?}").contains("DO-NOT-RUN"));
    fs::write(dir.join("dist/preload.js"), "require('fs')").unwrap();
    assert!(preview(&dir).is_err());
    fs::write(dir.join("plugin.json"), "{}").unwrap();
    let plugins = root.path().join("plugins");
    let copied = snapshot.install(&plugins).unwrap();
    assert_eq!(copied, plugins.join(&snapshot.id));
    assert_eq!(fs::read_dir(&copied).unwrap().count(), 2);
    assert_eq!(fs::read_dir(copied.join("dist")).unwrap().count(), 1);
    assert_eq!(
        fs::read_to_string(copied.join("plugin.json")).unwrap(),
        original
    );
    assert_eq!(
        fs::read_to_string(copied.join("dist/preload.js")).unwrap(),
        SENTINEL
    );
    assert_eq!(preview(&copied).unwrap().id, snapshot.id);
    let installed = crate::discover(&plugins);
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].dir, copied);
    assert_eq!(installed[0].id, snapshot.id);
    assert_eq!(installed[0].commands, ["首个", "备用", "第二个"]);
    fs::write(copied.join("dist/extra.js"), "require('fs')").unwrap();
    let bundle = crate::package::load(&copied).unwrap();
    assert_eq!(bundle.features, snapshot.features);
    assert_eq!(bundle.modules.len(), 1);
    assert_eq!(bundle.modules[&bundle.entry], SENTINEL);
    assert!(snapshot.install(&plugins).is_err());
}

#[test]
fn protects_existing_directories_and_rejects_preview_tampering() {
    let root = tempfile::tempdir().unwrap();
    fixture(root.path());
    let mut snapshot = preview(root.path()).unwrap();
    let plugins = root.path().join("plugins");
    let target = plugins.join(&snapshot.id);
    fs::create_dir_all(&target).unwrap();
    assert!(snapshot.install(&plugins).is_err());
    fs::write(target.join("plugin.json"), "local").unwrap();
    assert!(snapshot.install(&plugins).is_err());
    assert_eq!(
        fs::read_to_string(target.join("plugin.json")).unwrap(),
        "local"
    );
    snapshot.id = "../other".into();
    assert!(snapshot.install(&plugins).is_err());
    assert!(!root.path().join("other").exists());
}

#[test]
fn enforces_the_same_file_limits_as_the_host() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fixture(dir);
    fs::write(
        dir.join("dist/preload.js"),
        "a".repeat(MAX_SCRIPT_BYTES + 1),
    )
    .unwrap();
    assert!(preview(dir).unwrap_err().contains("大小"));
    fs::write(dir.join("plugin.json"), "a".repeat(MAX_MANIFEST + 1)).unwrap();
    assert!(preview(dir).unwrap_err().contains("大小"));
}

#[cfg(unix)]
#[test]
fn refuses_links_for_sources_nested_entries_and_destinations() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("source");
    fixture(&dir);
    let snapshot = preview(&dir).unwrap();
    let linked = root.path().join("linked");
    symlink(&dir, &linked).unwrap();
    assert!(preview(&linked).is_err());
    assert!(snapshot.install(&linked).is_err());
    let plugins = root.path().join("plugins");
    fs::create_dir(&plugins).unwrap();
    symlink(root.path().join("missing"), plugins.join(&snapshot.id)).unwrap();
    assert!(snapshot.install(&plugins).is_err());
    for path in ["dist/preload.js", "dist", "plugin.json"] {
        let file = dir.join(path);
        let moved = file.with_extension("moved");
        fs::rename(&file, &moved).unwrap();
        symlink(&moved, &file).unwrap();
        assert!(preview(&dir).is_err(), "{path}");
        fs::remove_file(&file).unwrap();
        fs::rename(&moved, &file).unwrap();
    }
}
