use super::*;
use global_hotkey::hotkey::{Code, Modifiers};

#[test]
fn shared_keys_preserve_command_and_function_keys() {
    let cmd = native_key("Ctrl+Alt+Shift+Meta+9".parse().unwrap()).unwrap();
    assert!(cmd.matches(
        Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::SUPER,
        Code::Digit9
    ));
    for key in (b'A'..=b'Z').chain(b'0'..=b'9').chain(0x70..=0x7b) {
        assert!(
            native_key(KeyChord {
                key,
                ..KeyChord::PANEL
            })
            .is_ok()
        );
    }
    let f12 = native_key("F12".parse().unwrap()).unwrap();
    assert!(f12.matches(Modifiers::empty(), Code::F12));
    assert!(
        Bindings::requested(Hotkeys {
            search: Some(KeyChord::PANEL),
            ..Hotkeys::default()
        })
        .is_err()
    );
}

#[test]
fn swapping_roles_keeps_registrations_and_only_dispatches_presses() {
    let mut active = Bindings::requested(Hotkeys::default()).unwrap();
    let search = active.search.unwrap().id();
    let panel = active.panel.unwrap().id();
    assert_eq!(
        active.command(panel, HotKeyState::Pressed),
        Some(Event::SuperPanel)
    );
    assert_eq!(
        active.command(search, HotKeyState::Pressed),
        Some(Event::Toggle)
    );
    let swapped = Bindings {
        search: active.panel,
        panel: active.search,
    };
    active
        .replace(swapped, |_| panic!("重复注册"), |_| panic!("错误注销"))
        .unwrap();
    assert_eq!(
        active.command(search, HotKeyState::Pressed),
        Some(Event::SuperPanel)
    );
    assert_eq!(
        active.command(panel, HotKeyState::Pressed),
        Some(Event::Toggle)
    );
    assert_eq!(active.command(search, HotKeyState::Released), None);
    assert_eq!(active.command(0, HotKeyState::Pressed), None);
}

#[test]
fn second_conflict_rolls_back_only_new_keys() {
    let original = Bindings::requested(Hotkeys::default()).unwrap();
    let mut active = original;
    let next = Bindings::requested(Hotkeys {
        search: Some("Meta+K".parse().unwrap()),
        panel: "Alt+F8".parse().unwrap(),
        double_alt: false,
    })
    .unwrap();
    let mut released = Vec::new();
    assert!(
        active
            .replace(
                next,
                |key| Some(key) != next.panel,
                |key| released.push(key)
            )
            .is_err()
    );
    assert_eq!(released, [next.search.unwrap()]);
    assert_eq!(active, original);
}

#[test]
fn double_option_only_releases_search_and_ignores_old_events() {
    let mut active = Bindings::requested(Hotkeys::default()).unwrap();
    let search = active.search.unwrap();
    let next = Bindings::requested(Hotkeys {
        search: None,
        double_alt: true,
        ..Hotkeys::default()
    })
    .unwrap();
    let mut released = Vec::new();
    active
        .replace(next, |_| panic!("重复注册"), |key| released.push(key))
        .unwrap();
    assert_eq!(released, [search]);
    assert_eq!(active.command(search.id(), HotKeyState::Pressed), None);
    assert!(active.panel.is_some());
}

#[test]
fn two_conflicts_can_be_fixed_in_either_order() {
    let original = Hotkeys::default();
    let updated = Hotkeys {
        search: Some("Meta+K".parse().unwrap()),
        panel: "Alt+F8".parse().unwrap(),
        ..original
    };
    for first in [
        Hotkeys {
            search: updated.search,
            ..original
        },
        Hotkeys {
            panel: updated.panel,
            ..original
        },
    ] {
        let mut active = Bindings::default();
        let target = active.for_change(original, first).unwrap();
        let mut registered = Vec::new();
        active
            .replace(
                target,
                |key| {
                    registered.push(key);
                    true
                },
                |_| panic!("错误注销"),
            )
            .unwrap();
        assert_eq!(registered.len(), 1);
        let both = active.for_change(first, updated).unwrap();
        active
            .replace(
                both,
                |key| {
                    registered.push(key);
                    true
                },
                |_| panic!("错误注销"),
            )
            .unwrap();
        assert_eq!(registered.len(), 2);
        assert_eq!(active, Bindings::requested(updated).unwrap());
    }
}

#[test]
fn disabling_option_requires_a_working_search_shortcut() {
    let original = Hotkeys {
        double_alt: true,
        ..Hotkeys::default()
    };
    let active = Bindings::default();
    let disabled = Hotkeys {
        double_alt: false,
        ..original
    };
    let next = active.for_change(original, disabled).unwrap();
    assert_eq!(next.search, Some(native_key(KeyChord::SEARCH).unwrap()));
    assert!(
        Bindings::requested(Hotkeys {
            search: None,
            ..disabled
        })
        .is_err()
    );
}
