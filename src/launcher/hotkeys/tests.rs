use super::*;
use crate::launcher::super_panel::trigger;
use desktop::PanelTrigger;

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
