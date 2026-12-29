//! 仅监听回环地址。记录每页实际收到的 GET，包括不应发出的额外请求。

use crate::ai::{Format, list_models};
use std::{
    io::{BufRead, BufReader, ErrorKind, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const KEY: &str = "sample-api-key";
const FIRST: &str = r#"{"data":[{"id":"second"}],"has_more":true,"last_id":"cursor/+&="}"#;
const FINAL: &str = r#"{"data":[{"id":"first"},{"id":"second"}],"has_more":false}"#;
type Page = (&'static str, &'static str);

fn capture(socket: &TcpStream) -> String {
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(headers.len() < 8192 && reader.read_line(&mut headers).unwrap() > 0);
    }
    assert!(headers.starts_with("GET "));
    assert!(!headers.lines().next().unwrap().contains(KEY));
    headers
}

fn exchange(
    format: Format,
    path: &str,
    key: Option<&str>,
    pages: &[Page],
    cancel_on_first: bool,
) -> (Result<Vec<String>, String>, Vec<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}{path}", listener.local_addr().unwrap());
    let cancelled = AtomicBool::new(false);
    let (done, stop) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let client = scope.spawn(|| {
            let result = list_models(format, &endpoint, key, &cancelled);
            drop(done);
            result
        });
        let mut requests = Vec::new();
        while stop.try_recv() == Err(mpsc::TryRecvError::Empty) {
            let mut stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(3));
                    continue;
                }
                Err(e) => panic!("本地模型服务异常，{e}"),
            };
            stream.set_nonblocking(false).unwrap();
            let (status, body) = pages
                .get(requests.len())
                .copied()
                .unwrap_or(("400 Bad Request", ""));
            requests.push(capture(&stream));
            if cancel_on_first && requests.len() == 1 {
                cancelled.store(true, Ordering::Release);
            }
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
        (client.join().unwrap(), requests)
    })
}

fn check(request: &str, path: &str, query: &[(&str, &str)], auth: &str) {
    let target = request.split_ascii_whitespace().nth(1).unwrap();
    let (actual, params) = target.split_once('?').unwrap_or((target, ""));
    assert_eq!(actual, path);
    let mut actual_params = url::form_urlencoded::parse(params.as_bytes())
        .into_owned()
        .collect::<Vec<_>>();
    actual_params.sort();
    let mut expected = query
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect::<Vec<_>>();
    expected.sort();
    assert_eq!(actual_params, expected);
    let headers = request.to_ascii_lowercase();
    assert_eq!(headers.matches(KEY).count(), 1);
    let expected_auth = format!("{auth}{KEY}");
    assert!(headers.lines().any(|line| line == expected_auth));
    assert_eq!(
        headers.contains("anthropic-version: 2023-06-01"),
        auth == "x-api-key: "
    );
}

#[test]
fn chat_and_responses_preserve_prefix_and_page_only_on_demand() {
    for (format, path) in [
        (Format::Chat, "/gateway/v1/chat/completions"),
        (Format::Responses, "/gateway/v1/responses"),
    ] {
        let pages = [("200 OK", FIRST), ("200 OK", FINAL)];
        let (result, requests) = exchange(format, path, Some(KEY), &pages, false);
        let mut ids = result.unwrap();
        ids.sort();
        assert_eq!(ids, ["first", "second"]);
        assert_eq!(requests.len(), 2);
        let auth = "authorization: bearer ";
        check(&requests[0], "/gateway/v1/models", &[], auth);
        check(
            &requests[1],
            "/gateway/v1/models",
            &[("after", "cursor/+&=")],
            auth,
        );
    }
}

#[test]
fn local_ollama_compatible_models_do_not_need_authentication() {
    let data = r#"{"object":"list","data":[{"id":"test:7b"}]}"#;
    let (result, requests) = exchange(Format::Chat, "/v1", None, &[("200 OK", data)], false);
    assert_eq!(result.unwrap(), ["test:7b"]);
    assert_eq!(requests.len(), 1);
    let request = requests[0].to_ascii_lowercase();
    assert!(request.starts_with("get /v1/models http/"));
    for header in [
        "authorization:",
        "x-api-key:",
        "x-goog-api-key:",
        "anthropic-version:",
    ] {
        assert!(!request.contains(header));
    }
}

#[test]
fn claude_uses_after_id_and_sends_the_version_on_every_page() {
    let pages = [("200 OK", FIRST), ("200 OK", FINAL)];
    let (result, requests) = exchange(Format::Claude, "/v1/messages", Some(KEY), &pages, false);
    let mut ids = result.unwrap();
    ids.sort();
    assert_eq!(ids, ["first", "second"]);
    assert_eq!(requests.len(), 2);
    check(
        &requests[0],
        "/v1/models",
        &[("limit", "100")],
        "x-api-key: ",
    );
    check(
        &requests[1],
        "/v1/models",
        &[("limit", "100"), ("after_id", "cursor/+&=")],
        "x-api-key: ",
    );
}

#[test]
fn gemini_follows_page_token_and_returns_only_generation_ids() {
    let first = r#"{"models":[
        {"name":"models/embedding","supportedGenerationMethods":["embedContent"]},
        {"name":"models/flash","supportedGenerationMethods":["generateContent"]}
    ],"nextPageToken":"cursor/+&="}"#;
    let second = r#"{"models":[{"name":"models/pro","supportedGenerationMethods":["countTokens","generateContent"]}]}"#;
    let (result, requests) = exchange(
        Format::Gemini,
        "/proxy/v1beta/models/flash:generateContent",
        Some(KEY),
        &[("200 OK", first), ("200 OK", second)],
        false,
    );
    let mut ids = result.unwrap();
    ids.sort();
    assert_eq!(ids, ["flash", "pro"]);
    assert_eq!(requests.len(), 2);
    check(
        &requests[0],
        "/proxy/v1beta/models",
        &[("pageSize", "100")],
        "x-goog-api-key: ",
    );
    check(
        &requests[1],
        "/proxy/v1beta/models",
        &[("pageSize", "100"), ("pageToken", "cursor/+&=")],
        "x-goog-api-key: ",
    );
}

#[test]
fn cancelled_or_repeated_cursors_stop_paging() {
    let pages = [("200 OK", FIRST), ("200 OK", FIRST)];
    for (cancel, expected) in [(true, 1), (false, 2)] {
        let (result, requests) = exchange(Format::Claude, "/v1", Some(KEY), &pages, cancel);
        assert!(result.is_err());
        assert_eq!(requests.len(), expected);
    }
}

#[test]
fn redirects_empty_responses_and_errors_are_not_exposed() {
    for page in [
        (
            "307 Temporary Redirect\r\nLocation: /private-next",
            "private",
        ),
        ("401 Unauthorized", "private"),
        ("200 OK", "private"),
        ("200 OK", ""),
        ("200 OK", r#"{"data":[]}"#),
        ("200 OK", r#"{"error":{"message":"private"}}"#),
    ] {
        let (result, requests) = exchange(Format::Chat, "/private/v1", Some(KEY), &[page], false);
        assert_eq!(requests.len(), 1);
        let error = result.unwrap_err();
        for sensitive in [KEY, "private", "127.0.0.1"] {
            assert!(!error.contains(sensitive));
        }
    }
}
