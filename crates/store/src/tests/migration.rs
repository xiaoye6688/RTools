//! 旧配置和 LevelDB 导入测试，在临时目录中对比迁移前后的源文件。

use super::*;
use serde_json::{Value, json};

fn old_profile(root: &Path, config: Value) {
    let dir = root.join("DataV2");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("user_settings.json"), config.to_string()).unwrap();
}

#[cfg(windows)]
#[test]
fn system_tool_ids_use_the_same_open_targets_as_the_catalog() {
    let root = tempdir().unwrap();
    old_profile(
        root.path(),
        json!({"super_panel":{"pinnedEntries":[
            {"kind":"system-tool","toolId":"control_panel"},
            {"kind":"system-tool","toolId":"settings"},
            {"kind":"file","path":"shell:AppsFolder\\Sample_8wekyb3d8bbwe!App","title":"应用"}
        ]}}),
    );
    let pins = legacy::import(root.path()).pins;
    assert_eq!(pins[0].target, "shell:ControlPanelFolder");
    assert_eq!(pins[1].target, "ms-settings:");
    assert_eq!(pins[2].name, "应用");
}

#[test]
fn malformed_legacy_database_does_not_hide_valid_settings() {
    let root = tempdir().unwrap();
    old_profile(root.path(), json!({"ui":{"theme":"light"}}));
    let dir = root.path().join("DataV2/LevelDB/memo");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("CURRENT"), b"../../MANIFEST-0001").unwrap();
    let before = files(&dir);
    let imported = legacy::import(root.path());
    assert_eq!(files(&dir), before);
    assert_eq!(imported.settings.theme, "light");
    assert!(imported.notes.is_empty());
}

#[test]
fn old_browser_values_work_without_plugin_databases() {
    let root = tempdir().unwrap();
    let chrome = root.path().join("ElectronProfile/Local Storage/leveldb");
    fixture(
        &chrome,
        &[
            (
                b"_ztools://web\0\x01raycast_memo.items.v1",
                b"\x01[{\"title\":\"caf\xe9\"}]",
            ),
            (
                b"_ztools://web\0\x01raycast_todo.items.v1",
                b"\x01[{\"title\":\"test\"}]",
            ),
        ],
    );
    let state = legacy::import(root.path());
    assert_eq!(state.notes[0].title, "café");
    assert_eq!(state.todos[0].title, "test");
    assert!(!state.todos[0].done);
}

#[test]
fn import_is_one_time_respects_existing_deletions_and_keeps_opt_ins_disabled() {
    let root = tempdir().unwrap();
    let tmp = tempdir().unwrap();
    let isolated = tempdir().unwrap();
    let panel = json!({"pinnedEntries":[
        {"kind":"plugin","pluginId":"todo"},
        {"kind":"plugin-feature","pluginId":"calculator","featureCode":"calc"},
        {"kind":"plugin","pluginId":"todo"},
        {"kind":"builtin","commandKey":"system-settings"},
        {"kind":"plugin","pluginId":"custom-tool"}
    ]});
    old_profile(
        root.path(),
        json!({
            "ui":{"theme":"dark"}, "system":{"autostart":true}, "hotkey":{"global":"DoubleAlt"},
            "super_panel":panel.to_string()
        }),
    );
    fs::write(
        root.path().join("DataV2/triggers.json"),
        json!({"triggers":[
            {"id":"global_wake_hotkey","enabled":true,"config":{"key":"Alt+Space"}}
        ]})
        .to_string(),
    )
    .unwrap();
    let before = files(&root.path().join("DataV2"));
    let mut state = load_from(tmp.path(), Some(root.path()));
    assert_eq!(files(&root.path().join("DataV2")), before);
    assert_eq!(state.settings.theme, "dark");
    assert!(!state.settings.double_alt);
    assert!(!state.settings.clipboard && !state.settings.launch_at_login);
    assert_eq!(
        state
            .pins
            .iter()
            .map(|p| p.target.as_str())
            .collect::<Vec<_>>(),
        [
            "tool:todo",
            "tool:calculator",
            "tool:settings",
            "plugin:custom-tool"
        ]
    );
    state.pins.clear();
    save_to(tmp.path(), &state).unwrap();
    assert_eq!(load_from(tmp.path(), Some(root.path())), state);
    assert_eq!(load_from(isolated.path(), None), State::default());
    assert!(files(isolated.path()).is_empty());
}

#[test]
fn legacy_plugin_flags_cannot_resurrect_disabled_or_unpinned_plugins() {
    let root = tempdir().unwrap();
    old_profile(
        root.path(),
        json!({"super_panel":{"pinnedEntries":[
            {"kind":"plugin","pluginId":"calculator"},
            {"kind":"plugin","pluginId":"revoked-tool"}
        ]}}),
    );
    fs::write(
        root.path().join("DataV2/plugin_state.json"),
        json!({
            "todo":{"pinned":true},
            "revoked-tool":{"pinned":true,"revoked":true},
            "disabled-tool":{"pinned":true,"enabled":false}
        })
        .to_string(),
    )
    .unwrap();
    let state = legacy::import(root.path());
    assert_eq!(
        state
            .pins
            .iter()
            .map(|p| p.target.as_str())
            .collect::<Vec<_>>(),
        ["tool:todo", "tool:calculator"]
    );
    old_profile(
        root.path(),
        json!({"super_panel":{"pinnedSchemaVersion":2,"pinnedEntries":[]}}),
    );
    assert!(legacy::import(root.path()).pins.is_empty());
}

#[test]
fn reject_unsupported_and_unsafe_legacy_targets() {
    let root = tempdir().unwrap();
    let local = if cfg!(windows) {
        r"C:\Program Files\Sample\app.exe"
    } else {
        "/Applications/Sample.app"
    };
    old_profile(
        root.path(),
        json!({"super_panel":{"pinnedEntries":[
            {"kind":"file","path":"cmd /c shutdown"},
            {"kind":"file","path":"https://example.org"},
            {"kind":"file","path":"file:///etc/passwd"},
            {"kind":"file","path":"../foo"},
            {"kind":"file","path":"shell:AppsFolder\\..\\bad!App"},
            {"kind":"file","path":"\\\\server\\share\\file"},
            {"kind":"file","path":"C:\\sample.exe:stream"},
            {"kind":"plugin","pluginId":"../plugin"},
            {"kind":"plugin","pluginId":"external:command"},
            {"kind":"builtin","commandKey":"run-command"},
            {"kind":"system-tool","toolId":"unknown-id"},
            {"kind":"command","command":"run"},
            {"kind":"file","name":"样例","path":local}
        ]}}),
    );
    assert_eq!(
        legacy::import(root.path()).pins,
        vec![Item {
            name: "样例".into(),
            target: local.into()
        }]
    );
}

fn fixture(dir: &Path, entries: &[(&[u8], &[u8])]) {
    let opts = rusty_leveldb::in_memory();
    let env = opts.env.clone();
    let db_name = Path::new("synthetic-ztools-db");
    {
        let mut db = rusty_leveldb::DB::open(db_name, opts).unwrap();
        for (key, value) in entries {
            db.put(key, value).unwrap();
        }
        db.flush().unwrap();
        db.close().unwrap();
    }
    fs::create_dir_all(dir).unwrap();
    for name in env.children(db_name).unwrap() {
        let mut bytes = Vec::new();
        env.open_sequential_file(&db_name.join(&name))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        fs::write(dir.join(&name), bytes).unwrap();
    }
    fs::write(dir.join("LOCK"), b"live profile").unwrap();
}

#[test]
fn leveldb_migration_preserves_chinese_notes_todos_and_recent_order() {
    let root = tempdir().unwrap();
    let db = root.path().join("DataV2/LevelDB");
    let memo = db.join("memo");
    let todo = db.join("todo");
    let chrome = root.path().join("ElectronProfile/Local Storage/leveldb");
    let local = if cfg!(windows) {
        r"C:\Sample.exe"
    } else {
        "/Applications/Sample.app"
    };
    let usage = json!({
        "todo":{"lastUsed":5},
        "calculator":{"lastUsed":9},
        (format!("file:{local}")):{"lastUsed":8,"meta":{"path":local,"name":"样例🚀"}},
        "file:fake":{"lastUsed":99,"meta":{"path":local,"name":"invalid"}},
        "unknown":{"lastUsed":10}
    });
    let mut utf16 = vec![0];
    utf16.extend(usage.to_string().encode_utf16().flat_map(u16::to_le_bytes));
    fixture(
        &chrome,
        &[
            (b"_ztools://web\0\x01ztools_command_frecency", &utf16),
            (
                b"_ztools://web\0\x01raycast_memo.items.v1",
                b"\x01[{\"title\":\"stale\"}]",
            ),
        ],
    );
    fixture(
        &memo,
        &[(
            b"ls:memo.items.v1",
            r#"[{"title":"标题","content":"中文😀"}]"#.as_bytes(),
        )],
    );
    fixture(
        &todo,
        &[(
            b"ls:todo.items.v1",
            r#"[{"title":"学习","completed":true}]"#.as_bytes(),
        )],
    );
    let before = [&chrome, &memo, &todo].map(|path| files(path));
    let state = legacy::import(root.path());
    assert_eq!([&chrome, &memo, &todo].map(|path| files(path)), before);
    assert_eq!(
        state.notes,
        vec![Note {
            title: "标题".into(),
            body: "中文😀".into()
        }]
    );
    assert_eq!(
        state.todos,
        vec![Todo {
            title: "学习".into(),
            done: true
        }]
    );
    assert_eq!(
        state
            .recent
            .iter()
            .map(|p| p.target.as_str())
            .collect::<Vec<_>>(),
        ["tool:calculator", local, "tool:todo"]
    );
    assert_eq!(state.recent[1].name, "样例🚀");
}
