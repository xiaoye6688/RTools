use super::*;
use crate::launcher::super_panel::trigger;
use desktop::PanelTrigger;

// 不注册系统热键。核对实际传给平台的组合、设置页读取结果和序列化后的启动配置。
fn next_bindings(
    settings: &Settings,
    editor: Option<Editor>,
    event: Event,
) -> Result<Hotkeys, String> {
    let mut saved = settings.clone();
    let mut registered = None;
    let result = apply_bindings(&mut saved, editor, event, |keys| {
        registered = Some(keys);
        Ok(())
    });
    if let Err(reason) = result {
        assert!(registered.is_none());
        assert_eq!(&saved, settings);
        return Err(reason);
    }
    let keys = registered.expect("应注册完整快捷键配置");
    assert_eq!(keys, configured(&saved));
    let restarted = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(keys, configured(&restarted));
    Ok(keys)
}

fn legacy_clipboard_settings() -> Settings {
    Settings {
        search_hotkey: if cfg!(target_os = "macos") {
            "Meta+C"
        } else {
            "Ctrl+C"
        }
        .into(),
        panel_hotkey: "Alt+Space".into(),
        ..Settings::default()
    }
}

#[test]
fn replacing_reserved_search_restores_the_saved_panel_on_registration() {
    let legacy = legacy_clipboard_settings();
    assert_eq!(configured(&legacy), Hotkeys::default());
    let edit = Editor {
        target: Target::Search,
        chord: "Ctrl+K".parse().unwrap(),
    };
    let keys = next_bindings(&legacy, Some(edit), Event::Save).unwrap();
    assert_eq!(keys.search, Some(edit.chord));
    assert_eq!(keys.panel.to_string(), legacy.panel_hotkey);
    let toggle = next_bindings(&legacy, None, Event::ToggleDouble).unwrap();
    assert_eq!(
        toggle,
        Hotkeys {
            double_alt: true,
            ..Hotkeys::default()
        }
    );
    let conflict = Editor {
        chord: KeyChord::SEARCH,
        ..edit
    };
    assert!(next_bindings(&legacy, Some(conflict), Event::Save).is_err());
}

#[test]
fn failed_registration_does_not_overwrite_either_saved_binding() {
    let mut settings = legacy_clipboard_settings();
    let before = settings.clone();
    let edit = Editor {
        target: Target::Search,
        chord: "Ctrl+K".parse().unwrap(),
    };
    let result = apply_bindings(&mut settings, Some(edit), Event::Save, |keys| {
        assert_eq!(keys.panel, KeyChord::SEARCH);
        Err("occupied".into())
    });
    assert_eq!(result, Err("occupied".into()));
    assert_eq!(settings, before);
}

#[test]
fn old_preferences_keep_platform_defaults_and_gesture() {
    let settings: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
    assert_eq!(configured(&settings), Hotkeys::default());
    let old = Settings {
        double_alt: false,
        ..settings
    };
    assert_eq!(configured(&old).search, Some(KeyChord::SEARCH));
    assert_eq!(trigger("middle"), PanelTrigger::Middle);
    assert_eq!(trigger("hold"), PanelTrigger::RightHold);
    assert_eq!(trigger("middle-hold"), PanelTrigger::MiddleHold);
    assert_eq!(trigger("off"), PanelTrigger::Off);
    assert_eq!(trigger("unknown"), PanelTrigger::Off);
}

#[test]
fn space_is_independent_from_optional_double_tap() {
    let default = Settings::default();
    let keys = configured(&default);
    assert_eq!(keys.search.unwrap().to_string(), "Alt+Space");
    assert!(!keys.double_alt);
    let enabled = next_bindings(&default, None, Event::ToggleDouble).unwrap();
    assert!(enabled.double_alt);
    assert_eq!(enabled.search, keys.search);
    let legacy = Settings {
        panel_hotkey: "Alt+Space".into(),
        double_alt: true,
        ..default
    };
    let old = configured(&legacy);
    assert_eq!(old.panel.to_string(), "Alt+Space");
    assert_eq!(old.search.unwrap().to_string(), "Ctrl+Space");
    assert!(old.double_alt);
    let unchanged = Editor {
        target: Target::Panel,
        chord: old.panel,
    };
    assert_eq!(
        next_bindings(&legacy, Some(unchanged), Event::Save).unwrap(),
        old
    );
    assert!(next_bindings(&legacy, None, Event::Reset(Target::Search)).is_err());
    let reset = next_bindings(&legacy, None, Event::Reset(Target::Panel)).unwrap();
    assert_eq!(reset.search, keys.search);
    let edit = Editor {
        target: Target::Panel,
        chord: old.search.unwrap(),
    };
    let changed = next_bindings(&legacy, Some(edit), Event::Save).unwrap();
    assert_eq!(changed.search, keys.search);
    assert_eq!(changed.panel, edit.chord);
}

#[test]
fn independent_keys_survive_toggling_and_resetting() {
    let state = Settings {
        search_hotkey: "Alt+K".into(),
        panel_hotkey: "Ctrl+P".into(),
        ..Settings::default()
    };
    let keys = configured(&state);
    assert_eq!(keys.search.unwrap().to_string(), "Alt+K");
    assert_eq!(keys.panel.to_string(), "Ctrl+P");
    assert_eq!(
        next_bindings(&state, None, Event::ToggleDouble).unwrap(),
        Hotkeys {
            double_alt: true,
            ..keys
        }
    );
    assert_eq!(
        next_bindings(&state, None, Event::Reset(Target::Search))
            .unwrap()
            .search,
        Hotkeys::default().search
    );
    assert_eq!(
        next_bindings(&state, None, Event::Reset(Target::Panel))
            .unwrap()
            .panel,
        KeyChord::PANEL
    );
}

#[test]
fn duplicate_and_unsafe_bindings_are_rejected_before_registration() {
    let settings = Settings {
        double_alt: false,
        ..Settings::default()
    };
    let proposal =
        |target, chord| next_bindings(&settings, Some(Editor { target, chord }), Event::Save);
    assert!(proposal(Target::Panel, KeyChord::SEARCH).is_err());
    assert!(proposal(Target::Search, KeyChord::PANEL).is_err());
    assert!(
        proposal(
            Target::Search,
            KeyChord {
                ctrl: false,
                alt: false,
                ..KeyChord::SEARCH
            }
        )
        .is_err()
    );
    assert!(proposal(Target::Search, "Alt+K".parse().unwrap()).is_ok());
    let corrupt = Settings {
        search_hotkey: "oops".into(),
        panel_hotkey: "Shift+Space".into(),
        ..Settings::default()
    };
    assert_eq!(configured(&corrupt), Hotkeys::default());
}
