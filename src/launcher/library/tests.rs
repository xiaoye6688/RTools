use super::*;
#[cfg(target_os = "macos")]
#[test]
fn localized_app_keeps_filename_and_pinyin_search_and_refreshes_saved_labels() {
    let mut state = State::default();
    let old = Item {
        name: "WeChat".into(),
        target: "/Applications/WeChat.app".into(),
    };
    state.toggle_pin(old.clone());
    state.record(old.clone());
    let mut library = Library::default();
    assert_eq!(
        library.shelf(&state, Shelf::Pinned),
        std::slice::from_ref(&old)
    );
    library.apps = Entry::apps(
        vec![rtools_catalog::App {
            name: "微信".into(),
            target: old.target.clone(),
        }],
        Shelf::Apps,
    );
    let current = Item {
        name: "微信".into(),
        target: old.target.clone(),
    };
    for q in ["微信", "we", "WeChat", "weixin", "wx"] {
        let results = library.results(&state, q, None);
        let mut matched = results.iter().filter(|i| i.target == old.target);
        assert_eq!(matched.next(), Some(&current), "{q}");
        assert!(matched.next().is_none());
    }
    for shelf in [Shelf::Recent, Shelf::Pinned, Shelf::Apps] {
        assert_eq!(library.shelf(&state, shelf), std::slice::from_ref(&current));
    }
    assert_eq!(state.pins[0], old);
    assert_eq!(state.recent[0], old);
}

#[test]
fn home_pins_wrap_once_and_keep_older_overflow_in_the_shelf() {
    let library = Library::default();
    let mut state = State::default();
    state.record(tool_item("settings"));
    for count in [0, 1, 8, 9, 10, 17, 18, 19, 32] {
        state.pins = (0..count).map(|i| tool_item(&format!("pin-{i}"))).collect();
        let [recent, pins, tools] = library.home(&state);
        let items = library.results(&state, "", None);
        let shown = count.min(18);
        assert_eq!(recent.range, 0..1);
        assert_eq!(pins.range, 1..1 + shown);
        assert_eq!(items[pins.range], state.pins[..shown]);
        assert_eq!(tools.range, 1 + shown..items.len());
        assert_eq!(items[tools.range.start], tool_item("calculator"));
        assert_eq!(library.results(&state, "", Some(Shelf::Pinned)), state.pins);
    }
}

#[test]
fn navigation_skips_empty_grid_rows() {
    assert_eq!(step(&[9, 0, 4], 8, 1), 12);
    assert_eq!(step(&[9, 0, 4], 12, -1), 3);
    assert_eq!(step(&[0, 0], 0, 1), 0);
    assert_eq!(step(&[3, 4, 1], 0, -1), 7);
}
#[test]
fn recents_pins_and_search_share_ids() {
    let l = Library::default();
    let mut state = State::default();
    let item = tool_item("calculator");
    state.record(item.clone());
    state.toggle_pin(item.clone());
    let hits = l.results(&state, "jsq", None);
    assert_eq!(hits.iter().filter(|i| **i == item).count(), 1);
    assert_eq!(l.results(&state, "2+2", None)[0].target, "copy:4");
    assert_eq!(l.results(&state, "", None)[0], item);
}
