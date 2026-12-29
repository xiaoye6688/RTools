use super::*;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

// 本地回环服务器只接收各测试生成的样例，所有断言均在请求完成后执行。
fn capture(socket: &TcpStream) -> (String, Value) {
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(headers.len() < 8192 && reader.read_line(&mut headers).unwrap() > 0);
    }
    let headers = headers.to_ascii_lowercase();
    let size = headers
        .lines()
        .find_map(|line| {
            line.strip_prefix("content-length:")?
                .trim()
                .parse::<usize>()
                .ok()
        })
        .unwrap();
    assert!(size < 8192);
    let mut buf = vec![0; size];
    reader.read_exact(&mut buf).unwrap();
    (headers, serde_json::from_slice(&buf).unwrap())
}

pub(crate) fn exchange<T>(
    status: &'static str,
    body: String,
    send: impl FnOnce(&str) -> T,
) -> (T, String, Value) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = format!("http://{}/translate", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        // 请求若在建立连接前提前失败，不让本地测试永久阻塞。
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("没有收到回环请求，{e}"),
            }
        };
        drop(listener);
        socket.set_nonblocking(false).unwrap();
        let request = capture(&socket);
        let _ = write!(
            socket,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        request
    });
    let result = send(&endpoint);
    let (headers, body) = server.join().unwrap();
    (result, headers, body)
}

fn local(
    provider: Provider,
    key: Option<&str>,
    status: &'static str,
    body: String,
) -> (Result<String, String>, String, Value) {
    exchange(status, body, |endpoint| {
        translate(provider, endpoint, key, "hello", "zh-CN")
    })
}

#[test]
fn ai_version_header_is_exclusive_to_anthropic() {
    for anthropic in [true, false] {
        let (result, headers, _) = exchange("200 OK", "{}".into(), |endpoint| {
            let request = protocol::Request {
                url: Url::parse(endpoint).unwrap(),
                header: Some(("x-api-key", "demo".into())),
                body: Some(json!({"messages": []})),
            };
            transport::send_ai(request, anthropic)
        });
        assert_eq!(result.unwrap(), b"{}");
        assert_eq!(headers.contains("anthropic-version: 2023-06-01"), anthropic);
    }
}

#[test]
fn local_custom_endpoint_uses_bearer_only_when_configured() {
    for key in [Some("secret"), None] {
        let (result, headers, body) = local(
            Provider::Custom,
            key,
            "200 OK",
            r#"{"translation":"你好"}"#.into(),
        );
        assert_eq!(result.unwrap(), "你好");
        assert!(headers.starts_with("post /translate http/"));
        assert!(headers.contains("content-type: application/json"));
        assert_eq!(
            headers.contains("authorization: bearer secret"),
            key.is_some()
        );
        assert_eq!(
            body,
            json!({"text":"hello","source":"auto","target":"zh-CN"})
        );
    }
}

#[test]
fn local_libretranslate_uses_api_key_in_json_and_maps_chinese() {
    for key in [Some("secret"), None] {
        let (result, headers, mut body) = local(
            Provider::LibreTranslate,
            key,
            "200 OK",
            r#"{"translatedText":"你好"}"#.into(),
        );
        assert_eq!(result.unwrap(), "你好");
        assert!(!headers.contains("secret"));
        assert_eq!(
            body.as_object_mut().unwrap().remove("api_key"),
            key.map(Value::from)
        );
        assert_eq!(
            body,
            json!({"q":"hello","source":"auto","target":"zh","format":"text"})
        );
    }
}

#[test]
fn local_network_refuses_redirects_oversized_bodies_and_service_errors() {
    for (status, payload, expected) in [
        (
            "307 Temporary Redirect\r\nLocation: http://127.0.0.1:1/secret",
            "secret".into(),
            "重定向",
        ),
        ("200 OK", "secret".repeat(50_000), "过大"),
        ("403 Forbidden", "secret".into(), "授权"),
        ("429 Too Many Requests", "secret".into(), "额度"),
    ] {
        let (result, _, _) = local(Provider::Custom, Some("secret"), status, payload);
        let message = result.unwrap_err();
        assert!(message.contains(expected));
        assert!(!message.contains("secret") && !message.contains("hello"));
    }
}
