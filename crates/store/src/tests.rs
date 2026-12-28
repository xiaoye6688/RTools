use super::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tempfile::tempdir;

fn item(target: &str) -> Item {
    Item {
        name: target.into(),
        target: target.into(),
    }
}

#[test]
fn rebrand_keeps_the_preview_profile_but_prefers_an_existing_rtools_profile() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let preview = root.join("ZTools-Rust");
    let current = root.join("RTools");
    assert_eq!(profile_dir(root), current);
    let mut state = State::default();
    state.settings.theme = "dark".into();
    save_to(&preview, &state).unwrap();
    assert_eq!(profile_dir(root), preview);
    assert_eq!(load_from(&profile_dir(root), None).settings.theme, "dark");
    save_to(&current, &State::default()).unwrap();
    assert_eq!(profile_dir(root), current);
    assert_eq!(load_from(&profile_dir(root), None).settings.theme, "system");
    assert_eq!(load_from(&preview, None).settings.theme, "dark");
}

#[test]
fn safe_defaults_and_old_partial_profiles() {
    let state = State::default();
    assert_eq!(state.settings.theme, "system");
    assert!(state.settings.file_search && state.settings.double_alt);
    assert!(!state.settings.clipboard && !state.settings.launch_at_login);
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join(STATE),
        br#"{"settings":{"theme":"obsolete","file_search":false}}"#,
    )
    .unwrap();
    let state = load_from(dir.path(), None);
    assert_eq!(state.settings.theme, "system");
    assert!(!state.settings.file_search);
    assert!(state.settings.double_alt);
}

#[test]
fn history_is_bounded_and_refreshes_the_most_recent_name() {
    let mut state = State::default();
    for n in 0..MAX_RECENT + 5 {
        state.record(item(&n.to_string()));
    }
    assert_eq!(state.recent.len(), MAX_RECENT);
    assert_eq!(state.recent.last().unwrap().target, "5");
    let renamed = Item {
        target: "5".into(),
        name: "新名字".into(),
    };
    state.record(renamed.clone());
    state.record(Item::default());
    assert_eq!(state.recent.first(), Some(&renamed));
    assert_eq!(state.recent.iter().filter(|v| v.target == "5").count(), 1);
}

#[test]
fn pins_keep_order_across_reload_and_reject_invalid_moves() {
    let dir = tempdir().unwrap();
    let mut state = State::default();
    for id in ["a", "b", "c"] {
        state.toggle_pin(item(id));
    }
    assert!(!state.move_pin(2, 2));
    assert!(!state.move_pin(3, 0));
    assert!(!state.move_pin(0, 3));
    assert!(state.move_pin(0, 2));
    assert_eq!(state.pins, vec![item("b"), item("c"), item("a")]);
    state.toggle_pin(item("c"));
    assert!(state.is_pinned("a"));
    assert!(!state.is_pinned("c"));
    state.notes.push(Note {
        title: "临时笔记".into(),
        body: "中文\n😀".into(),
    });
    state.todos.push(Todo {
        title: "测试".into(),
        done: true,
    });
    save_to(dir.path(), &state).unwrap();
    assert_eq!(load_from(dir.path(), None), state);
}

#[cfg(windows)]
#[test]
fn windows_pins_match_other_path_spelling_but_leave_plugin_ids_alone() {
    let mut state = State::default();
    state.toggle_pin(item(r"D:\测试\File.EXE"));
    state.toggle_pin(item("plugin:App"));
    assert!(state.is_pinned("d:/测试/file.exe"));
    assert!(state.is_pinned("D:/测试//file.exe/"));
    assert!(!state.is_pinned("plugin:app"));
    state.toggle_pin(item("D:/测试//file.exe/"));
    assert_eq!(state.pins, [item("plugin:App")]);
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
fn corrupt_profile_uses_previous_snapshot_and_preserves_damaged_bytes() {
    let dir = tempdir().unwrap();
    let mut state = State::default();
    state.toggle_pin(item("tool:calculator"));
    save_to(dir.path(), &state).unwrap();
    let good = state.clone();
    state.settings.theme = "dark".into();
    save_to(dir.path(), &state).unwrap();
    save_to(dir.path(), &state).unwrap();
    fs::write(dir.path().join(STATE), b"{broken").unwrap();
    assert_eq!(load_from(dir.path(), None), good);
    save_to(dir.path(), &state).unwrap();
    assert_eq!(load_from(dir.path(), None), state);
    assert_eq!(
        files(dir.path())
            .iter()
            .find(|(name, _)| name.starts_with("state.corrupt."))
            .unwrap()
            .1,
        b"{broken"
    );
    assert_eq!(
        serde_json::from_slice::<State>(&fs::read(dir.path().join(LAST_GOOD)).unwrap()).unwrap(),
        good
    );
}

#[test]
fn failed_snapshot_write_does_not_replace_existing_data() {
    let dir = tempdir().unwrap();
    let mut state = State::default();
    save_to(dir.path(), &state).unwrap();
    fs::create_dir(dir.path().join(LAST_GOOD)).unwrap();
    state.record(item("tool:todo"));
    assert!(save_to(dir.path(), &state).is_err());
    assert_eq!(load_from(dir.path(), None), State::default());
}

fn old_profile(root: &Path, config: Value) {
    let dir = root.join("DataV2");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("user_settings.json"), config.to_string()).unwrap();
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

fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(path).unwrap(),
            )
        })
        .collect()
}

// Construct real LevelDB data in memory and write it only to the test fixture.
// The migration must leave every byte of the fixture (including LOCK) intact.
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
