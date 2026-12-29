use super::*;
use crate::ai::Config;
use serde_json::json;

#[test]
fn listing_and_translation_use_original_account_and_gateway_prefix() {
    for (format, address, expected) in [
        (Format::Chat, "", "/v1/models"),
        (Format::Chat, "/gateway", "/gateway/v1/models"),
        (Format::Chat, "/openai/v3/", "/openai/v3/models"),
        (Format::Chat, "/gateway/chat/completions", "/gateway/models"),
        (
            Format::Responses,
            "/a/%E4%B8%AD/v1/responses/",
            "/a/%E4%B8%AD/v1/models",
        ),
        (Format::Claude, "/v1/messages", "/v1/models"),
        (Format::Gemini, "/google/v1beta", "/google/v1beta/models"),
        (Format::Gemini, "/models/flash:generateContent/", "/models"),
    ] {
        let endpoint = format!("https://example.org{address}");
        let config = Config {
            format,
            endpoint: &endpoint,
            model: "flash",
            instruction: "",
        };
        let id = model_account(format, &endpoint).unwrap();
        assert_eq!(config.account().unwrap(), id);
        let url = Endpoint::new(format, &endpoint).unwrap().models();
        assert_eq!(url.path(), expected);
        assert_eq!(url.host_str(), Some("example.org"));
    }
    let base = "https://example.org/v1";
    assert_ne!(
        model_account(Format::Chat, base),
        model_account(Format::Responses, base)
    );
    assert_ne!(
        model_account(Format::Chat, base),
        model_account(Format::Chat, &format!("{base}/chat/completions"))
    );
}

#[test]
fn invalid_or_mismatched_endpoints_keys_and_cancellation_fail_before_network() {
    for (format, address) in [
        (Format::Responses, "https://example.org/v1/chat/completions"),
        (Format::Gemini, "https://example.org/v1/messages"),
        (
            Format::Gemini,
            "https://example.org/models/a/b:generateContent",
        ),
        (
            Format::Claude,
            "https://example.org/models/flash:generateContent",
        ),
        (Format::Chat, "https://example.org?key=secret"),
        (Format::Chat, "http://example.org"),
    ] {
        assert!(model_account(format, address).is_err());
    }
    let url = "http://127.0.0.1:1";
    let bad = list_models(
        Format::Chat,
        url,
        Some("demo\r\nx: injected"),
        &AtomicBool::new(false),
    );
    assert!(bad.unwrap_err().contains("密钥"));
    assert_eq!(
        list_models(Format::Chat, url, None, &AtomicBool::new(true)),
        Err("已取消".into())
    );
    assert!(remaining(Instant::now(), &AtomicBool::new(false)).is_err());
}

#[test]
fn invalid_duplicate_and_unsupported_models_are_omitted() {
    let mut ids = BTreeSet::new();
    let chat = json!({"data":[
        {"id":"provider/model-v1"},{"id":"test:7b"},{"id":"test:7b"},{"id":" "},
        {"id":"bad\nid"},{"id":false},{"id":"a".repeat(257)},{}
    ]});
    assert_eq!(
        parse_page(Format::Chat, &serde_json::to_vec(&chat).unwrap(), &mut ids),
        Ok(None)
    );
    let gemini = json!({"models":[
        {"name":"models/flash","supportedGenerationMethods":["generateContent"]},
        {"name":"models/bad/path","supportedGenerationMethods":["generateContent"]},
        {"name":"models/embedding","supportedGenerationMethods":["embedContent"]},
        {"name":"models/unknown"}
    ]});
    assert_eq!(
        parse_page(
            Format::Gemini,
            &serde_json::to_vec(&gemini).unwrap(),
            &mut ids
        ),
        Ok(None)
    );
    assert_eq!(
        ids.into_iter().collect::<Vec<_>>(),
        ["flash", "provider/model-v1", "test:7b"]
    );
}

#[test]
fn malformed_cursors_and_oversized_lists_do_not_return_partial_results() {
    for data in [
        json!({"data":[],"has_more":true}),
        json!({"data":[],"has_more":"false"}),
        json!({"data":[],"has_more":true,"last_id":"".to_owned()}),
        json!({"data":[],"has_more":true,"last_id":"a".repeat(1025)}),
        json!({"data":[{"id":"valid"}],"error":{"message":"private"}}),
    ] {
        let bytes = serde_json::to_vec(&data).unwrap();
        assert!(parse_page(Format::Chat, &bytes, &mut BTreeSet::new()).is_err());
    }
    let mut full = (0..MAX_MODELS).map(|n| n.to_string()).collect();
    assert_eq!(
        parse_page(Format::Chat, br#"{"data":[{"id":"new"}]}"#, &mut full),
        Err(EXCESS.into())
    );
}
