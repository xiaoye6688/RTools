use super::{dispatch, preferences::Change, translation, *};
use iced::widget::text_editor::{Action, Edit};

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
        Ok(Selection::Empty),
        Ok(Selection::Files(vec!["test.txt".into()])),
        Err("no permission".into()),
    ] {
        assert!(!should_translate(&c, true, &selected));
    }
}

#[test]
fn input_changes_discard_delayed_translations_and_pending_selections() {
    let mut panel = Panel::new(&Translator::default());
    panel.replace(Ok(Selection::Text("text".into())), Language::Smart);
    let revision = panel.revision;
    let cancel = panel.session.cancelled.clone();
    panel.session.translating = true;
    panel.edit(Action::Edit(Edit::Insert('!')));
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
    panel.edit(Action::Edit(Edit::Paste(Arc::new(large))));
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
