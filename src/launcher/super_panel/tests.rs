use super::{dispatch, preferences::Change, translation, *};

#[test]
fn older_settings_are_private_by_default() {
    let settings: rtools_store::Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
    let c = settings.super_panel.translator;
    assert_eq!(settings.theme, "dark");
    assert_eq!(settings.super_panel.gesture, "middle");
    assert_eq!(settings.super_panel.tools.len(), MAX_TOOLS);
    assert!(Service::Google.web(&c));
    assert!(!c.automatic && c.accounts.is_empty());
    assert_eq!(Language::from_code(&c.target).target("hello"), "zh-CN");
    assert_eq!(Language::from_code("unknown").target("你好"), "en");
    assert_eq!(Language::from_code("de").target("你好"), "de");
}

#[test]
fn only_requested_external_nonempty_text_can_trigger_automatic_translation() {
    let should_translate = |config: &Translator, external, selected: &Result<Selection, String>| {
        automatic::plan(config, external, selected) == automatic::Plan::Translate
    };
    let mut c = Translator::default();
    let text = Ok(Selection::Text("example".into()));
    assert!(!should_translate(&c, true, &text));
    c.automatic = true;
    assert!(!should_translate(&c, true, &text));
    c.service = Service::Memory.id().into();
    assert!(should_translate(&c, true, &text));
    assert!(!should_translate(&c, false, &text));
    for selected in [
        Ok(Selection::Text(" \n".into())),
        Ok(Selection::Text("a".repeat(MAX_TEXT + 1))),
        Ok(Selection::Text(" HtTpS://example.org/demo ".into())),
        Ok(Selection::Empty),
        Ok(Selection::WithFolder(vec!["folder".into()])),
        Ok(Selection::Files(vec!["test.txt".into()])),
        Err("no permission".into()),
    ] {
        assert!(!should_translate(&c, true, &selected));
    }
}

#[test]
fn automatic_result_fits_one_row_until_expanded_and_clears_with_selection() {
    let mut panel = Panel::new(&Translator::default());
    panel.replace(Ok(Selection::Text("sample".into())), Language::Smart);
    let base = panel.body_height(4);
    panel.begin_translation(TranslationMode::Automatic);
    let compact = panel.body_height(4);
    assert_eq!(compact, base + desktop::PANEL_HEADER_HEIGHT);
    panel.toggle_result();
    assert!(panel.session.result_view == ResultView::Summary);
    let output = "长译文。\n".repeat(100);
    panel.finish(panel.revision, Ok(output.clone()));
    assert_eq!(panel.body_height(4), compact);
    assert_eq!(panel.session.copy_value(true), output);
    panel.toggle_result();
    assert!(panel.body_height(4) > compact);
    panel.toggle_result();
    assert_eq!(panel.body_height(4), compact);
    panel.begin_translation(TranslationMode::Automatic);
    let revision = panel.revision;
    panel.replace(
        Ok(Selection::Files(vec!["photo.jpg".into()])),
        Language::Smart,
    );
    panel.finish(revision, Ok("late".into()));
    assert!(panel.session.output.is_none());
    let file_height = panel.body_height(4);
    panel.finish(revision, Ok("late again".into()));
    assert_eq!(panel.body_height(4), file_height);
}

#[test]
fn input_changes_discard_delayed_translations_and_pending_selections() {
    let mut panel = Panel::new(&Translator::default());
    panel.replace(Ok(Selection::Text("text".into())), Language::Smart);
    let revision = panel.revision;
    let cancel = panel.session.cancelled.clone();
    panel.session.translating = true;
    assert!(panel.paste(Ok("text!".into())));
    assert!(cancel.load(Ordering::Acquire));
    assert_eq!(panel.input(), "text!");
    panel.session.translating = true;
    panel.finish(revision, Ok("obsolete".into()));
    assert!(panel.session.output.is_none() && panel.session.translating);
    panel.finish(panel.revision, Ok("new".into()));
    assert_eq!(panel.session.output.as_deref(), Some("new"));
    panel.session.reading = true;
    panel.invalidate();
    assert!(!panel.session.reading);
    panel.clear();
    assert!(panel.input().is_empty() && panel.session.output.is_none());
}

#[test]
fn large_selections_and_pastes_are_bounded() {
    let mut panel = Panel::new(&Translator::default());
    let large = "文".repeat(MAX_TEXT / 3 + 1);
    panel.replace(Ok(Selection::Text(large.clone())), Language::Smart);
    assert!(panel.input().is_empty() && panel.session.notice.is_some());
    panel.replace(Ok(Selection::Text("initial".into())), Language::Smart);
    assert!(!panel.paste(Ok(large)));
    assert_eq!(panel.input(), "initial");
    assert!(panel.session.notice.is_some());
}

#[test]
fn urls_and_command_arguments_preserve_user_text() {
    let text = "hello &=#% 中文\nworld";
    let url = translation::web_url(text, Language::Smart).unwrap();
    let url = url::Url::parse(&url).unwrap();
    let args: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(args["text"], text);
    assert_eq!(args["tl"], "zh-CN");
    assert!(translation::web_url(&"文".repeat(1000), Language::Smart).is_err());
    assert_eq!(
        translation::after_command(" 翻译   hello\nworld "),
        Some("hello\nworld")
    );
    assert_eq!(translation::after_command("TRANSLATE\t你好"), Some("你好"));
    assert_eq!(translation::after_command("translateX hello"), None);
    assert_eq!(dispatch::suggested(" 2 + 2 "), "calculator");
    assert_eq!(dispatch::suggested("{\"x\":1}"), "json-format");
    assert_eq!(dispatch::suggested("hi"), "qr-code");
}

#[test]
fn canceled_requests_stop_before_loading_keys_and_messages_hide_secrets() {
    let mut c = Translator::default();
    c.accounts.push(translation::account(&c).unwrap());
    let result = translation::request(&c, "sample", "", &AtomicBool::new(true));
    assert_eq!(result, Err("已取消".into()));
    let secret = "sample-private-data";
    let event = Event::Configure(Change::Secret(secret.into()));
    assert!(!format!("{event:?}").contains(secret));
    assert!(!format!("{:?}", Msg::Super(event)).contains(secret));
    assert!(!format!("{:?}", Msg::Query(secret.into())).contains(secret));
}

fn with_translation(input: &str, target: &str, output: &str) -> Panel {
    let mut panel = Panel::new(&Translator::default());
    panel.replace(
        Ok(Selection::Text(input.into())),
        Language::from_code(target),
    );
    panel.session.translating = true;
    panel.finish(panel.revision, Ok(output.into()));
    panel
}

#[test]
fn menu_separates_localized_copy_actions_from_user_content() {
    let config = Translator::default();
    let mut panel = Panel::new(&config);
    let copy_action = |panel: &Panel| {
        panel
            .choices(&config, vec![])
            .into_iter()
            .find(|choice| matches!(choice.event, Event::Copy(false)))
            .unwrap()
            .label
    };
    // 输入可能刚好等于语言包里的键，复制时仍必须逐字保留。
    panel.replace(
        Ok(Selection::Text("复制原文".into())),
        Language::from_code("de"),
    );
    assert_eq!(copy_action(&panel), rtools_i18n::tr("复制文字"));
    assert_eq!(panel.session.copy_value(false), "复制原文");
    panel.session.translating = true;
    panel.finish(panel.revision, Ok("编辑".into()));
    assert_eq!(copy_action(&panel), rtools_i18n::tr("复制原文"));
    panel.use_translation();
    assert_eq!(copy_action(&panel), rtools_i18n::tr("复制译文"));
    assert_eq!(panel.session.copy_value(false), "编辑");
    assert_eq!(panel.session.copy_value(true), "复制原文");
}

#[test]
fn reuse_is_local_uses_the_original_language_and_can_be_undone() {
    let original = "  你好 🌿\n第二行\n";
    let translation = "  Hello 🌿\r\nLine two\n";
    let mut panel = with_translation(original, "en", translation);
    let height =
        |panel: &Panel| panel.body_height(panel.choices(&Translator::default(), vec![]).len());
    let before = height(&panel);
    let revision = panel.revision;
    assert_eq!(panel.session.copy_label(false), "复制原文");
    assert_eq!(panel.session.copy_value(false), original);
    assert_eq!(panel.session.copy_label(true), "复制译文");
    assert_eq!(panel.session.copy_value(true), translation);
    panel.use_translation();
    assert_eq!(panel.input(), translation);
    assert_eq!(panel.session.language.code(), "zh-CN");
    assert_eq!(panel.session.secondary_text(), Some(original));
    assert_eq!(panel.session.copy_label(false), "复制译文");
    assert_eq!(panel.session.copy_value(false), translation);
    assert_eq!(panel.session.copy_label(true), "复制原文");
    assert_eq!(panel.session.copy_value(true), original);
    assert_eq!(height(&panel), before);
    assert!(panel.session.output.is_none() && !panel.session.translating);
    assert_ne!(panel.revision, revision);
    panel.finish(revision, Ok("obsolete".into()));
    panel.change_language(Language::from_code("fr"));
    assert!(panel.restore_original());
    assert_eq!(panel.input(), original);
    assert!(!panel.session.is_empty());
    assert_eq!(panel.session.language.code(), "en");
    assert_eq!(panel.session.output.as_deref(), Some(translation));
    assert!(!panel.restore_original());
}

#[test]
fn language_hints_are_local_and_weak_guesses_do_not_override_explicit_choices() {
    for (original, initial, expected) in [
        ("日本語を翻訳", "smart", "ja"),
        ("한국어", "en", "ko"),
        ("Bonjour", "de", "de"),
        ("123", "fr", "fr"),
        ("Hello", "smart", "smart"),
    ] {
        let mut panel = with_translation(original, initial, "示例");
        panel.use_translation();
        assert_eq!(panel.session.language.code(), expected);
        assert!(!panel.session.translating);
        assert!(panel.paste(Ok("示例!".into())));
        assert!(!panel.restore_original());
        assert_eq!(panel.input(), "示例!");
        assert!(panel.session.secondary_text().is_none());
    }
}

#[test]
fn failed_paste_or_oversized_result_never_erases_data() {
    let oversized = "字".repeat(MAX_TEXT / 3 + 1);
    let mut panel = with_translation("original", "smart", &oversized);
    panel.use_translation();
    assert_eq!(panel.input(), "original");
    assert!(panel.session.notice.is_some());
    for failure in [Err("empty".into()), Ok(oversized.clone()), Ok("  ".into())] {
        assert!(!panel.paste(failure));
        assert_eq!(panel.input(), "original");
        assert_eq!(panel.session.secondary_text(), Some(oversized.as_str()));
    }
    assert!(panel.paste(Ok("new".into())));
    assert_eq!(panel.input(), "new");
    assert!(panel.session.secondary_text().is_none() && panel.session.notice.is_none());
}

#[test]
fn selecting_the_current_language_preserves_results_but_switching_discards_them() {
    let mut panel = with_translation("source", "ja", "結果");
    panel.change_language(Language::from_code("ja"));
    assert_eq!(panel.session.secondary_text(), Some("結果"));
    panel.change_language(Language::Smart);
    assert!(panel.session.secondary_text().is_none());
    panel.use_translation();
    assert_eq!(panel.input(), "source");
    let mut panel = with_translation("original", "smart", "sample");
    panel.use_translation();
    panel.clear();
    assert!(!panel.restore_original());
    assert!(panel.input().is_empty() && panel.session.secondary_text().is_none());
}
