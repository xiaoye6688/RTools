mod migration;

use super::*;
use std::collections::BTreeMap;
use tempfile::tempdir;

#[test]
fn old_profiles_follow_system_and_language_choice_survives_restart() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join(STATE), br#"{"settings":{"theme":"dark"}}"#).unwrap();
    let mut state = load_from(dir.path(), None);
    assert_eq!(state.settings.language, "system");
    for language in ["zh-TW", "fr", "pt-BR", "system"] {
        state.settings.language = language.to_owned();
        save_to(dir.path(), &state).unwrap();
        state = load_from(dir.path(), None);
        assert_eq!(state.settings.language, language);
        assert_eq!(state.settings.theme, "dark");
    }
}

#[test]
fn backgrounds_are_separate_and_loading_prevents_invisible_windows() {
    let dir = tempdir().unwrap();
    let mut state = State::default();
    for (i, surface) in Surface::ALL.into_iter().enumerate() {
        let prefs = &mut state.settings.backgrounds[surface];
        prefs.image = Some(dir.path().join(format!("{i}.png")));
        prefs.window_opacity = 55 + i as u8;
        prefs.blur = 17 * i as u8;
    }
    save_to(dir.path(), &state).unwrap();
    assert_eq!(load_from(dir.path(), None).settings, state.settings);
    let json = r#"{"settings":{"backgrounds":{"main":{"window_opacity":0,"image_opacity":199,"blur":253,"image":"relative.jpg"}}}}"#;
    fs::write(dir.path().join(STATE), json).unwrap();
    let settings = load_from(dir.path(), None).settings;
    assert_eq!(settings.backgrounds[Surface::Search], Background::default());
    let main = &settings.backgrounds[Surface::Main];
    assert_eq!(
        (main.window_opacity, main.image_opacity, main.blur),
        (30, 100, 100)
    );
    assert!(main.image.is_none());
}

#[test]
fn color_scheme_survives_restart_without_changing_appearance() {
    let dir = tempdir().unwrap();
    for json in [
        r#"{"settings":{"theme":"dark","file_search":false}}"#,
        r#"{"settings":{"theme":"dark","color_scheme":"future","file_search":false}}"#,
    ] {
        fs::write(dir.path().join(STATE), json).unwrap();
        let mut state = load_from(dir.path(), None);
        assert_eq!(state.settings.color_scheme, ColorScheme::Iris);
        for scheme in ColorScheme::ALL {
            state.settings.color_scheme = scheme;
            save_to(dir.path(), &state).unwrap();
            let restored = load_from(dir.path(), None);
            assert_eq!(restored.settings.color_scheme, scheme);
            assert_eq!(restored.settings.theme, "dark");
            assert!(!restored.settings.file_search);
        }
    }
}

#[test]
fn app_update_checks_are_independent_of_plugin_installation() {
    let mut settings: Settings = serde_json::from_str(r#"{"plugin_auto_update":true}"#).unwrap();
    assert!(settings.check_app_updates);
    settings.check_app_updates = false;
    let saved = serde_json::to_string(&settings).unwrap();
    let reloaded: Settings = serde_json::from_str(&saved).unwrap();
    assert!(!reloaded.check_app_updates);
    assert!(reloaded.plugin_auto_update);
}

#[test]
fn app_update_reminders_survive_restarts_and_can_be_cleared() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join(STATE),
        br#"{"settings":{"check_app_updates":false,"plugin_auto_update":true}}"#,
    )
    .unwrap();
    let mut state = load_from(dir.path(), None);
    assert_eq!(state.settings.skipped_app_version, None);
    assert_eq!(state.settings.app_update_snoozed_until, 0);

    for (version, until) in [(Some("0.1.4"), 0), (None, 1_900_000_000), (None, 0)] {
        state.settings.skipped_app_version = version.map(String::from);
        state.settings.app_update_snoozed_until = until;
        save_to(dir.path(), &state).unwrap();
        state = load_from(dir.path(), None);
        assert_eq!(state.settings.skipped_app_version.as_deref(), version);
        assert_eq!(state.settings.app_update_snoozed_until, until);
        assert!(!state.settings.check_app_updates);
        assert!(state.settings.plugin_auto_update);
    }
}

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
    assert!(state.settings.file_search && !state.settings.double_alt);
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
    assert!(!state.settings.double_alt);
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
fn reload_updates_only_old_default_tool_titles() {
    let dir = tempdir().unwrap();
    let codec = Item {
        target: "tool:crypto-tool".into(),
        name: "编码与摘要".into(),
    };
    let mut state = State::default();
    state.toggle_pin(codec.clone());
    let previous = [
        ("json-format", "JSON 格式化"),
        ("qr-code", "二维码生成"),
        ("archive", "ZIP 压缩"),
    ];
    for (id, title) in previous {
        state.toggle_pin(Item {
            target: format!("tool:{id}"),
            name: title.into(),
        });
    }
    state.record(codec.clone());
    state.record(Item {
        target: "plugin:custom".into(),
        ..codec
    });
    save_to(dir.path(), &state).unwrap();
    let mut restored = load_from(dir.path(), None);
    assert_eq!(restored.pins[0].name, "编码与解码");
    for (index, (id, _)) in previous.into_iter().enumerate() {
        assert_eq!(
            restored.pins[index + 1].name,
            rtools_builtin::get(id).unwrap().name
        );
    }
    assert_eq!(restored.recent[0].name, "编码与摘要");
    assert_eq!(restored.recent[1].name, "编码与解码");
    restored.pins[0].name = "我的转换工具".into();
    save_to(dir.path(), &restored).unwrap();
    assert_eq!(load_from(dir.path(), None).pins[0].name, "我的转换工具");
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

#[test]
fn plugin_update_requires_opt_in_even_with_legacy_settings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join(STATE), br#"{"settings":{"theme":"dark"}}"#).unwrap();
    let mut old = load_from(dir.path(), None);
    assert!(!old.settings.plugin_auto_update);
    old.settings.plugin_auto_update = true;
    save_to(dir.path(), &old).unwrap();
    let restored = load_from(dir.path(), None);
    assert!(restored.settings.plugin_auto_update);
    assert_eq!(restored.settings.theme, "dark");
}
