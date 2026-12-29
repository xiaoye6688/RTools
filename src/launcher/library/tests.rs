use super::*;

#[test]
fn builtin_icons_render_in_the_panel_and_workspace() {
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg::{Options, Tree},
    };

    for tool in rtools_builtin::TOOLS {
        let svg = Tree::from_data(tool.icon, &Options::default()).expect(tool.id);
        for size in [19, 36] {
            let mut frame = Pixmap::new(size, size).unwrap();
            let scale = size as f32 / svg.size().width();
            resvg::render(
                &svg,
                Transform::from_scale(scale, scale),
                &mut frame.as_mut(),
            );
            // 缺失字形时彩色底板仍能渲染。小尺寸抗锯齿会让白色笔画混入底色。
            let (pixels, _) = frame.data().as_chunks::<4>();
            assert!(
                pixels.iter().any(|p| p.iter().all(|&c| c >= 230)),
                "{} @ {size}",
                tool.id
            );
            assert!(pixels.iter().any(|p| p[3] == 0), "{} @ {size}", tool.id);
        }
    }
}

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
fn search_tiles_keep_direct_results_and_context_actions_on_separate_rows() {
    let mut library = Library::default();
    // 隔离本机的系统快捷方式，按跨平台名称与入口模拟匹配。
    library.system.clear();
    library.tools.clear();
    library.apps = Entry::apps(
        ["QQ影音", "QQ", "其他"]
            .map(|name| rtools_catalog::App {
                name: name.into(),
                target: format!("test-{name}"),
            })
            .into(),
        Shelf::Apps,
    );
    let items = library.results(&State::default(), "qq", None);
    assert_eq!(items[0].name, "QQ");
    assert_eq!(items[1].name, "QQ影音");
    assert_eq!(result_lengths(&items), [2, 6]);
    for item in &items[2..] {
        assert!(Match::parse(&item.target).is_some());
        assert!(!is_external(&item.target));
        assert!(!item.target.contains("qq"));
        assert!(!item.name.contains("qq"));
    }
    assert_eq!(step(&result_lengths(&items), 1, 1), 3);
    assert_eq!(step(&result_lengths(&items), 7, -1), 1);
}

#[test]
fn async_files_fill_first_page_then_page_by_whole_grid_rows() {
    let mut items = vec![tool_item("clipboard")];
    Match::insert(&mut items, "sample", true);
    let first_action = items[1].clone();
    let files = (0..48)
        .map(|i| {
            std::env::temp_dir()
                .join(format!("sample-{i}"))
                .join("sample.txt")
        })
        .collect::<Vec<_>>();
    add_files(&mut items, files.clone());
    add_files(&mut items, files);
    assert_eq!(items.len(), 1 + 48 + 6);
    assert_eq!(items[16], first_action);
    assert_eq!(result_lengths(&items), [8, 8, 6, 8, 8, 8, 8, 1]);
    let first = Pages::search(&items, 0);
    assert_eq!(first.total, 3);
    assert_eq!(first.range, 0..22);
    assert_eq!(first.turn(-1), None);
    assert_eq!(first.turn(1), Some(22));
    let second = Pages::search(&items, 45);
    assert_eq!(second.range, 22..46);
    assert_eq!(second.turn(-1), Some(0));
    assert_eq!(second.turn(1), Some(46));
    let last = Pages::search(&items, 54);
    assert_eq!(last.range, 46..55);
    assert_eq!(last.turn(1), None);
    assert_eq!(last.turn(-1), Some(22));
}

#[test]
fn file_filters_direct_links_and_calculations_keep_their_own_actions() {
    let library = Library::default();
    for query in [
        "ext:pdf",
        "file: sample",
        "QQ EXT:PNG",
        "gh example",
        "https://example.org",
        "=1+2",
    ] {
        let items = library.results(&State::default(), query, None);
        assert!(items.iter().all(|i| Match::parse(&i.target).is_none()));
    }
    let actions = library.results(&State::default(), "test__no__local__hit", None);
    assert_eq!(result_lengths(&actions), [6]);
    assert_eq!(Pages::search(&[], 0).range, 0..0);
}

#[test]
fn disabled_index_omits_file_search_and_keeps_next_page_aligned() {
    let mut results = (0..20).map(|n| tool_item(&n.to_string())).collect();
    Match::insert(&mut results, "QQ", false);
    assert!(
        results
            .iter()
            .all(|i| Match::parse(&i.target) != Some(Match::Files))
    );
    assert_eq!(result_lengths(&results), [8, 8, 5, 4]);
    assert_eq!(Pages::search(&results, 20).turn(1), Some(21));
    assert_eq!(Pages::search(&results, 21).range, 21..25);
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

#[test]
fn text_commands_match_whole_aliases_without_storing_the_query() {
    let mut lib = Library::default();
    let plugin = Item {
        name: "文本小助手".into(),
        target: "plugin:utools-demo".into(),
    };
    lib.plugins.push(Entry::new(
        plugin.clone(),
        Shelf::Plugins,
        "文本转换 convert",
    ));
    lib.commands.insert(
        plugin.target.clone(),
        vec![
            "文本转换".into(),
            "convert".into(),
            "Écho".into(),
            "K".into(),
        ],
    );
    let state = State::default();
    for query in [
        "CONVERT",
        "convert Hello 世界",
        " 文本转换　ABC ",
        "文本转换",
        "écho hello",
        "k hello",
        &format!("convert {}", "测试".repeat(500)),
    ] {
        let results = lib.results(&state, query, None);
        assert_eq!(results.first(), Some(&plugin));
        assert_eq!(
            results.iter().filter(|p| p.target == plugin.target).count(),
            1
        );
    }
    for query in [
        "con",
        "convertible",
        "文本转换器",
        "文本小助手",
        "输入任意文字",
    ] {
        assert!(!lib.matches_command(&plugin.target, query));
    }
}

#[test]
fn translation_command_does_not_attach_the_text_to_saved_items() {
    let lib = Library::default();
    let state = State::default();
    for input in [
        "翻译 hello",
        "translate   hello",
        "TRANSLATE\t你好",
        "翻译   hello\nworld",
    ] {
        let items = lib.results(&state, input, None);
        assert_eq!(items.first(), Some(&tool_item("super-panel")));
        assert_eq!(
            items
                .iter()
                .filter(|i| i.target == "tool:super-panel")
                .count(),
            1
        );
    }
}

#[test]
fn web_search_preserves_plugins_with_the_same_command() {
    let mut lib = Library::default();
    let plugin = Item {
        name: "本地搜索".into(),
        target: "plugin:utools-search".into(),
    };
    lib.plugins
        .push(Entry::new(plugin.clone(), Shelf::Plugins, "gh g bd"));
    lib.commands.insert(
        plugin.target.clone(),
        vec!["gh".into(), "g".into(), "bd".into()],
    );
    let state = State::default();
    for input in ["gh hello", "g hello", "bd hello"] {
        let web = crate::launcher::links::link(input).unwrap();
        assert_eq!(lib.results(&state, input, None), [web, plugin.clone()]);
    }
    assert_eq!(lib.results(&state, "https://example.org", None).len(), 1);
}
