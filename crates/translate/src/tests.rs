use super::*;
use protocol::{prepare, read};
use serde_json::json;

pub(crate) mod network;

#[test]
fn service_address_cannot_override_builtins_or_mix_keys() {
    let addr = "https://reader.example/test";
    for (provider, url) in [(Provider::Google, GOOGLE), (Provider::MyMemory, MEMORY)] {
        assert_eq!(service_url(provider, addr).unwrap().as_str(), url);
        assert_eq!(
            account(provider, "").unwrap(),
            account(provider, addr).unwrap()
        );
    }
    let key = account(Provider::Custom, addr).unwrap();
    assert!(key.is_ascii() && key.len() < 128 && !key.contains("reader"));
    assert_ne!(key, account(Provider::LibreTranslate, addr).unwrap());
    for other in [
        "https://reader.example/test/",
        "https://reader.example:8443/test",
        "https://reader.example/v2",
        "https://other.example/test",
    ] {
        assert_ne!(key, account(Provider::Custom, other).unwrap());
    }
    assert_eq!(
        key,
        account(Provider::Custom, "HTTPS://READER.EXAMPLE:443/test").unwrap()
    );
}

#[test]
fn endpoint_validation_happens_before_accessing_credentials_or_network() {
    for invalid in [
        "",
        "file:///x",
        "https:",
        "http://example.org",
        "http://192.168.1.1",
        "http://localhost.example:80",
        "https://user:sensitive@host/",
        "https://@host",
        "https://host?token=sensitive",
        "https://host/#sensitive",
        "http://[::]",
        "http://0.0.0.0",
        "http://127.0.0.1:0",
        "http://localhost\\@host",
        "https:///host",
        "https://ho\nst/x",
        &format!("https://example.org/{}", "a".repeat(2048)),
    ] {
        let error = account(Provider::Custom, invalid).unwrap_err();
        assert!(!error.contains("sensitive"));
    }
    for local in [
        "http://localhost:5000/translate",
        "http://127.0.0.1",
        "http://[::1]",
    ] {
        assert!(account(Provider::Custom, local).is_ok());
    }
}

#[test]
fn google_text_post_uses_key_header_and_auto_detection() {
    let url = service_url(Provider::Google, "").unwrap();
    for key in [
        None,
        Some(""),
        Some(" \t"),
        Some("secret\r\nOther: redacted"),
    ] {
        assert!(prepare(Provider::Google, url.clone(), key, "hello", "zh-CN").is_err());
    }
    let req = prepare(Provider::Google, url, Some("sample"), "hello<&>", "zh-CN").unwrap();
    assert_eq!(req.url.as_str(), GOOGLE);
    assert_eq!(req.header, Some(("X-Goog-Api-Key", "sample".into())));
    assert_eq!(
        req.body.unwrap(),
        json!({"q":"hello<&>","target":"zh-CN","format":"text"})
    );
    let response = json!({"data":{"translations":[{"translatedText":"你好<&>"}]}});
    assert_eq!(
        read(Provider::Google, response.to_string().as_bytes()).unwrap(),
        "你好<&>"
    );
}

#[test]
fn smart_targets_match_memory_sources_for_mixed_scripts() {
    let url = service_url(Provider::MyMemory, "").unwrap();
    for (text, expected) in [
        ("这里有个 Rust 示例", "en"),
        ("Hello, 世界, from RTools", "zh-CN"),
        ("日本語を翻訳", "zh-CN"),
        ("한국어", "zh-CN"),
        ("RTools 推荐", "zh-CN"),
    ] {
        let target = smart_target(text);
        assert_eq!(target, expected);
        assert!(prepare(Provider::MyMemory, url.clone(), None, text, target).is_ok());
    }
}

#[test]
fn memory_encodes_text_once_guesses_source_and_limits_bytes() {
    let url = service_url(Provider::MyMemory, "").unwrap();
    for (text, language, target) in [
        ("hello + ? & # %", "en", "zh-CN"),
        ("你好", "zh-CN", "en"),
        ("日本語を", "ja", "de"),
        ("韓國 한국", "ko", "fr"),
        ("ｶﾀｶﾅ", "ja", "zh-CN"),
    ] {
        let req = prepare(
            Provider::MyMemory,
            url.clone(),
            Some("ignored"),
            text,
            target,
        )
        .unwrap();
        assert!(req.header.is_none() && req.body.is_none());
        let pairs: Vec<_> = req.url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs,
            [
                ("q".to_string(), text.to_string()),
                ("langpair".into(), format!("{language}|{target}")),
            ]
        );
    }
    let input = format!("{}ab", "好".repeat(166));
    assert!(prepare(Provider::MyMemory, url.clone(), None, &input, "en").is_ok());
    for text in [
        format!("{input}c"),
        "123!?".to_owned(),
        "same language".to_owned(),
    ] {
        assert!(prepare(Provider::MyMemory, url.clone(), None, &text, "en").is_err());
    }
}

#[test]
fn rejected_responses_never_expose_server_details() {
    for payload in [
        r#"{"responseStatus":403,"responseDetails":"secret"}"#,
        r#"{"responseStatus":"429","responseData":{"translatedText":"secret"}}"#,
        r#"{"responseStatus":200,"quotaFinished":true,"responseData":{"translatedText":"secret"}}"#,
        "secret",
    ] {
        assert!(
            !read(Provider::MyMemory, payload.as_bytes())
                .unwrap_err()
                .contains("secret")
        );
    }
    let success = br#"{"responseStatus":"200","responseData":{"translatedText":"hello"}}"#;
    assert_eq!(read(Provider::MyMemory, success).unwrap(), "hello");
}

#[test]
fn custom_fields_and_input_limits() {
    for name in ["translatedText", "translation", "text"] {
        let response = json!({name:"译文"}).to_string();
        assert_eq!(read(Provider::Custom, response.as_bytes()).unwrap(), "译文");
    }
    for bytes in [
        br#"{"text":" "}"#.as_slice(),
        br#"{"text":1}"#,
        br#"{"error":"rejected","text":"do not show"}"#,
        br#"{}"#,
    ] {
        assert!(read(Provider::Custom, bytes).is_err());
    }
    let long = json!({"text":"字".repeat(20001)}).to_string();
    assert!(read(Provider::Custom, long.as_bytes()).is_err());
    let url = Url::parse("https://example.org/").unwrap();
    for (text, target) in [
        ("hello", "unknown"),
        ("  ", "en"),
        (&"字".repeat(5001), "en"),
    ] {
        assert!(prepare(Provider::Custom, url.clone(), None, text, target).is_err());
    }
}
