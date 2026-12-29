use super::*;
use rtools_translate::ai::{Format, model_account};

fn ai_draft(service: Service) -> Draft {
    let saved = Translator::default();
    let mut draft = Draft::new(&saved);
    draft.update(Change::Provider(service), &saved);
    draft
}

fn apply(draft: &mut Draft, action: Action) {
    let _ = draft.model_action(action, &Translator::default());
}

#[test]
fn model_id_is_optional_for_lookup_and_required_for_translation() {
    for service in [
        Service::Chat,
        Service::Responses,
        Service::Claude,
        Service::Gemini,
        Service::Ollama,
    ] {
        let mut draft = ai_draft(service);
        let account = model_account(service.format().unwrap(), draft.endpoint()).unwrap();
        draft.config.accounts.push(account.clone());
        assert!(draft.has_key());
        assert!(draft.checked().is_err());
        let _ = draft.sample_models();
        assert!(draft.config.ai[service.id()].model.is_empty());
        apply(&mut draft, Action::Pick("demo-translator".into()));
        assert_eq!(translation::account(&draft.config).unwrap(), account);
        assert!(draft.checked().is_ok());
        assert!(!draft.models.open);
        let json = serde_json::to_string(&draft.config).unwrap();
        assert!(!json.contains("demo-vision"));
    }
}

#[test]
fn current_model_survives_empty_failed_and_canceled_requests() {
    let saved = Translator::default();
    let mut draft = ai_draft(Service::Chat);
    draft.update(Change::Model("manual".into()), &saved);
    let _ = draft.sample_models();
    for result in [Ok(Vec::new()), Err("模拟错误".into())] {
        let token = draft.models.start();
        apply(&mut draft, Action::Loaded(token, result));
        assert!(draft.models.error.is_some());
        assert!(!draft.models.loading());
        assert_eq!(draft.config.ai["chat"].model, "manual");
    }
    let token = draft.models.start();
    apply(&mut draft, Action::Cancel);
    assert!(token.load(Ordering::Acquire));
    let current = draft.models.start();
    apply(&mut draft, Action::Loaded(token, Ok(vec!["stale".into()])));
    assert!(draft.models.loading());
    apply(&mut draft, Action::Loaded(current, Ok(vec!["new".into()])));
    assert_eq!(draft.models.matches(), ["new"]);
    assert_eq!(draft.config.ai["chat"].model, "manual");
}

#[test]
fn search_filters_without_mutating_the_model_until_user_picks_it() {
    let mut draft = ai_draft(Service::Chat);
    let _ = draft.sample_models();
    apply(&mut draft, Action::Page(1));
    apply(&mut draft, Action::Page(usize::MAX));
    assert_eq!(draft.models.page, 1);
    apply(&mut draft, Action::Filter(" MINI ".into()));
    assert_eq!(draft.models.page, 0);
    assert_eq!(
        draft.models.matches(),
        ["demo-translator-mini", "example-mini"]
    );
    apply(&mut draft, Action::Filter("not-found".into()));
    assert!(draft.models.matches().is_empty());
    apply(&mut draft, Action::Pick("not-found".into()));
    assert!(draft.config.ai["chat"].model.is_empty());
    apply(&mut draft, Action::Toggle);
    assert!(!draft.models.open);
    apply(&mut draft, Action::Toggle);
    assert_eq!(draft.models.matches().len(), 7);
    apply(&mut draft, Action::Pick("example-mini".into()));
    assert_eq!(draft.config.ai["chat"].model, "example-mini");
    assert!(!draft.models.open);
    assert_eq!(draft.models.items.len(), 7);
}

#[test]
fn edits_cancel_pending_discovery_and_drop_catalog_for_new_credentials() {
    for change in [
        Change::Endpoint("https://example.org/v1".into()),
        Change::Provider(Service::Gemini),
        Change::Secret("replacement".into()),
        Change::Forget(true),
    ] {
        let mut draft = ai_draft(Service::Chat);
        let _ = draft.sample_models();
        let token = draft.models.start();
        draft.update(change, &Translator::default());
        assert!(token.load(Ordering::Acquire));
        apply(&mut draft, Action::Loaded(token, Ok(vec!["stale".into()])));
        assert!(!draft.models.open && draft.models.items.is_empty());
    }
    let mut draft = ai_draft(Service::Chat);
    let token = draft.models.start();
    draft.update(Change::Model("manual".into()), &Translator::default());
    assert!(token.load(Ordering::Acquire));
    assert_eq!(draft.config.ai["chat"].model, "manual");
}

#[test]
fn gemini_full_endpoint_does_not_silently_move_a_key() {
    let mut draft = ai_draft(Service::Gemini);
    let url = "https://example.org/v1beta/models/demo-vision:generateContent";
    draft.update(Change::Endpoint(url.into()), &Translator::default());
    draft.update(Change::Secret("sample".into()), &Translator::default());
    let _ = draft.sample_models();
    apply(&mut draft, Action::Pick("example-mini".into()));
    assert!(draft.models.error.is_some() && draft.models.open);
    assert_eq!(draft.endpoint(), url);
    assert!(draft.config.ai["gemini"].model.is_empty());
    apply(&mut draft, Action::Pick("demo-vision".into()));
    assert_eq!(draft.checked().unwrap().1, "sample");
    assert_eq!(
        translation::account(&draft.config),
        model_account(Format::Gemini, url)
    );
}

#[test]
fn invalid_api_keys_are_rejected_and_draft_reset_cancels_lookup() {
    let mut draft = ai_draft(Service::Responses);
    draft.update(Change::Secret("invalid key".into()), &Translator::default());
    apply(&mut draft, Action::Fetch);
    assert!(!draft.models.loading() && draft.models.error.is_some());
    let cancel = draft.models.start();
    drop(draft);
    assert!(cancel.load(Ordering::Acquire));
}
