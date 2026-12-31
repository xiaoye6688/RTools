use super::*;
use std::collections::BTreeMap;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

#[derive(Default)]
struct Mock {
    registered: BTreeMap<i32, KeyChord>,
    occupied: Vec<KeyChord>,
    hook_blocked: bool,
    listening: bool,
    events: Vec<(bool, KeyChord)>,
}

impl Registrar for Mock {
    fn register(&mut self, id: i32, key: KeyChord) -> bool {
        if self.occupied.contains(&key) {
            return false;
        }
        assert!(!self.registered.values().any(|&existing| existing == key));
        assert!(self.registered.insert(id, key).is_none());
        self.events.push((true, key));
        true
    }

    fn unregister(&mut self, id: i32) {
        self.events
            .push((false, self.registered.remove(&id).unwrap()));
    }

    fn listen(&mut self) -> HHOOK {
        if self.hook_blocked {
            return null_mut();
        }
        assert!(!self.listening);
        self.listening = true;
        std::ptr::dangling_mut()
    }

    fn unhook(&mut self, hook: HHOOK) {
        assert_eq!(hook, std::ptr::dangling_mut());
        assert!(self.listening);
        self.listening = false;
    }
}

fn both() -> Hotkeys {
    Hotkeys {
        double_alt: true,
        ..Hotkeys::default()
    }
}

#[test]
fn hotkeys_match_ids_and_payloads_without_the_mouse_hook() {
    let keys = both();
    let mut mock = Mock::default();
    let active = Shortcut::install(keys, &mut mock);
    assert!(active.complete(keys) && mock.listening);
    let panel = active.panel.unwrap().id as usize;
    let search = active.search.unwrap().id as usize;
    let space = u32::from(b' ') << 16;
    let payload = space | MOD_ALT | MOD_SHIFT;
    assert_eq!(active.target(panel, payload as LPARAM), Some(Target::Panel));
    assert_eq!(active.target(search, payload as LPARAM), None);
    assert_eq!(active.target(panel, (payload & !MOD_SHIFT) as LPARAM), None);
    assert_eq!(
        active.target(panel, (payload | MOD_NOREPEAT) as LPARAM),
        Some(Target::Panel)
    );
    assert_eq!(
        active.target(search, (space | MOD_ALT) as LPARAM),
        Some(Target::Search)
    );
}

#[test]
fn new_registration_precedes_release_and_swapping_roles_reuses_both_ids() {
    let mut mock = Mock::default();
    let active = Shortcut::install(both(), &mut mock);
    mock.events.clear();
    let chord = "Ctrl+Alt+Shift+Meta+F1".parse().unwrap();
    assert_eq!(
        modifiers(chord),
        MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN
    );
    let next = Hotkeys {
        search: Some(chord),
        ..both()
    };
    let active = active.replace(next, &mut mock).unwrap();
    assert_eq!(mock.events, [(true, chord), (false, KeyChord::SEARCH)]);
    mock.events.clear();
    let swapped = Hotkeys {
        search: Some(next.panel),
        panel: chord,
        double_alt: false,
    };
    let changed = active.replace(swapped, &mut mock).unwrap();
    assert!(changed.complete(swapped));
    assert_eq!(changed.panel.unwrap().id, active.search.unwrap().id);
    assert!(mock.events.is_empty() && !mock.listening);
}

#[test]
fn occupied_second_key_rolls_back_every_candidate_and_keeps_old_bindings() {
    let mut mock = Mock::default();
    let original = Hotkeys {
        double_alt: false,
        ..both()
    };
    let active = Shortcut::install(original, &mut mock);
    let saved = mock.registered.clone();
    let panel = "Ctrl+K".parse().unwrap();
    let changed = Hotkeys {
        search: Some("Meta+9".parse().unwrap()),
        panel,
        double_alt: true,
    };
    mock.occupied.push(panel);
    assert!(active.replace(changed, &mut mock).is_none());
    assert!(!mock.listening);
    assert_eq!(mock.registered, saved);
    mock.occupied.clear();
    mock.hook_blocked = true;
    assert!(active.replace(changed, &mut mock).is_none());
    assert_eq!(mock.registered, saved);
    let duplicate = Hotkeys {
        search: Some(panel),
        panel,
        double_alt: false,
    };
    assert!(active.replace(duplicate, &mut mock).is_none());
    assert_eq!(mock.registered, saved);
}

#[test]
fn failed_startup_keeps_independent_actions_and_double_alt_fallback() {
    let mut mock = Mock {
        occupied: vec![KeyChord::PANEL],
        ..Mock::default()
    };
    let active = Shortcut::install(both(), &mut mock);
    assert!(active.observes_alt() && active.search.is_some());
    assert!(active.panel.is_none() && !active.complete(both()));
    active.release_except(Shortcut::default(), &mut mock);
    assert!(!mock.listening && mock.registered.is_empty());
    mock.occupied = vec![KeyChord::SEARCH];
    let active = Shortcut::install(both(), &mut mock);
    assert!(active.panel.is_some() && active.search.is_none());
    active.release_except(Shortcut::default(), &mut mock);
    mock.occupied.clear();
    mock.hook_blocked = true;
    let only_alt = Hotkeys {
        search: None,
        ..both()
    };
    let fallback = Shortcut::install(only_alt, &mut mock);
    assert!(fallback.has_search() && !fallback.observes_alt());
    assert_eq!(fallback.search.unwrap().key, KeyChord::SEARCH);
    let new_panel = Hotkeys {
        panel: "Ctrl+K".parse().unwrap(),
        ..only_alt
    };
    let updated = fallback.replace(new_panel, &mut mock).unwrap();
    assert_eq!(updated.search.unwrap().key, KeyChord::SEARCH);
}

#[test]
fn two_startup_conflicts_can_be_repaired_in_either_order() {
    let original = Hotkeys {
        double_alt: false,
        ..both()
    };
    let repaired = Hotkeys {
        search: Some("Ctrl+Alt+S".parse().unwrap()),
        panel: "Ctrl+Alt+P".parse().unwrap(),
        double_alt: false,
    };
    for first in [
        Hotkeys {
            panel: repaired.panel,
            ..original
        },
        Hotkeys {
            search: repaired.search,
            ..original
        },
    ] {
        let mut mock = Mock {
            occupied: vec![KeyChord::SEARCH, KeyChord::PANEL],
            ..Mock::default()
        };
        let active = Shortcut::install(original, &mut mock);
        assert!(mock.registered.is_empty());
        let partial = active.replace(first, &mut mock).unwrap();
        assert_eq!(mock.registered.len(), 1);
        assert!(!partial.complete(first));
        assert!(partial.replace(original, &mut mock).is_none());
        assert_eq!(mock.registered.len(), 1);
        assert!(
            partial
                .replace(repaired, &mut mock)
                .unwrap()
                .complete(repaired)
        );
        assert_eq!(mock.registered.len(), 2);
    }
}

#[test]
#[ignore = "临时在独立消息窗口注册四组组合键，仅手动验证，不模拟输入"]
fn native_hotkey_rollback_and_replacement() {
    use windows_sys::{
        Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
        core::w,
    };

    struct MessageWindow(HWND);
    impl MessageWindow {
        fn create() -> Self {
            // SAFETY: 使用系统窗口类，仅创建本线程的消息窗口，不显示、不激活。
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null());
            Self(hwnd)
        }
    }
    impl Drop for MessageWindow {
        fn drop(&mut self) {
            // SAFETY: 本线程始终独占此窗口，断言失败时也在原线程释放。
            unsafe { DestroyWindow(self.0) };
        }
    }

    let (owner, other) = (MessageWindow::create(), MessageWindow::create());
    let (mut broker, mut blocker) = (Broker(owner.0), Broker(other.0));
    let original = Hotkeys {
        search: Some("Ctrl+Alt+Shift+F7".parse().unwrap()),
        panel: "Ctrl+Alt+Shift+F8".parse().unwrap(),
        double_alt: false,
    };
    let replacement = Hotkeys {
        search: Some("Ctrl+Alt+Shift+F9".parse().unwrap()),
        panel: "Ctrl+Alt+Shift+F10".parse().unwrap(),
        double_alt: false,
    };
    let active = Shortcut::install(original, &mut broker);
    assert!(active.complete(original));
    assert!(blocker.register(1, replacement.panel));
    assert!(active.replace(replacement, &mut broker).is_none());
    assert!(!blocker.register(2, original.search.unwrap()));
    assert!(!blocker.register(3, original.panel));
    assert!(blocker.register(4, replacement.search.unwrap()));
    blocker.unregister(4);
    blocker.unregister(1);
    let changed = active.replace(replacement, &mut broker).unwrap();
    assert!(changed.complete(replacement));
    assert!(blocker.register(2, original.search.unwrap()));
    assert!(blocker.register(3, original.panel));
    blocker.unregister(3);
    blocker.unregister(2);
    changed.release(owner.0);
    assert!(blocker.register(1, replacement.panel));
    blocker.unregister(1);
}
