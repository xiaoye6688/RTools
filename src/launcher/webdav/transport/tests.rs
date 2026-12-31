use super::*;

#[test]
fn endpoint_requires_https_and_keeps_encoded_directory() {
    let account = |address: &str| Account {
        address: address.into(),
        user: "demo".into(),
    };
    for invalid in [
        "http://example.org/",
        "ftp://localhost",
        "https://user:pw@test.invalid/",
        "https://server.test/?token",
        "https://example.org/sub#token",
        "https://example.org/file.json",
    ] {
        assert!(account(invalid).directory().is_err());
    }
    let client = Client::new(&account("https://dav.example.org/a%20b"), "secret").unwrap();
    assert_eq!(
        client.file().unwrap().as_str(),
        "https://dav.example.org/a%20b/rtools-settings.json"
    );
}

use crate::launcher::webdav::Preferences;
use rtools_store::Settings;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

// 所有请求仅发到本次测试私建的回环服务器，不使用代理或系统账号。
fn mock(
    status: &str,
    headers: &str,
    data: &[u8],
) -> (Client, thread::JoinHandle<(String, Vec<u8>)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let directory = Url::parse(&format!("http://{}/dav/", listener.local_addr().unwrap())).unwrap();
    let response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
        data.len()
    );
    let body = data.to_vec();
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut input = BufReader::new(&socket);
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            assert!(input.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            headers.push_str(&line.to_ascii_lowercase());
        }
        let length: usize = headers
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes).unwrap();
        socket.write_all(response.as_bytes()).unwrap();
        let _ = socket.write_all(&body);
        (headers, bytes)
    });
    let mut client = Client::new(
        &Account {
            address: "https://dav.example.org/".into(),
            user: "demo".into(),
        },
        "example",
    )
    .unwrap();
    client.directory = directory;

    (client, task)
}

#[test]
fn verify_is_read_only_and_does_not_follow_redirects() {
    let xml = br#"<d:multistatus xmlns:d="DAV:"><d:response>
        <d:href>/dav/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/>
        </d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status>
        </d:propstat></d:response></d:multistatus>"#;
    let (client, request) = mock("207 Multi-Status", "", xml);
    client.verify().unwrap();
    let (headers, _) = request.join().unwrap();
    assert!(headers.starts_with("propfind /dav/ "));
    assert!(headers.contains("depth: 0"));
    assert!(headers.contains("authorization: basic "));
    let (client, request) = mock("301 Moved Permanently", "Location: /other/\r\n", b"");
    assert!(client.verify().is_err());
    request.join().unwrap();
}

#[test]
fn compares_server_version_then_refuses_late_writes() {
    let data = Snapshot::encode(Preferences::capture(&Settings::default())).unwrap();
    let (client, request) = mock("200 OK", "ETag: \"v1\"\r\n", &data);
    let file = client.read().unwrap().unwrap();
    assert_eq!(file.etag.as_deref(), Some("\"v1\""));
    assert!(
        request
            .join()
            .unwrap()
            .0
            .starts_with("get /dav/rtools-settings.json ")
    );
    let (client, request) = mock("412 Precondition Failed", "", b"");
    assert!(client.upload(&data, file.etag.as_deref()).is_err());
    let (headers, body) = request.join().unwrap();
    assert!(headers.contains("if-match: \"v1\""));
    assert_eq!(body, data);
    let (client, request) = mock("200 OK", "ETag: W/\"v1\"\r\n", &data);
    assert!(client.read().unwrap().unwrap().etag.is_none());
    request.join().unwrap();
}

#[test]
fn initial_upload_never_overwrites_a_racing_create() {
    let (client, request) = mock("404 Not Found", "", b"");
    assert!(client.read().unwrap().is_none());
    request.join().unwrap();
    let data = Snapshot::encode(Preferences::capture(&Settings::default())).unwrap();
    let (client, request) = mock("201 Created", "", b"");
    client.upload(&data, None).unwrap();
    let (headers, body) = request.join().unwrap();
    assert!(headers.starts_with("put /dav/rtools-settings.json "));
    assert!(headers.contains("if-none-match: *"));
    assert_eq!(body, data);
}

#[test]
fn malformed_oversize_or_forbidden_files_are_not_empty_profiles() {
    for (code, bytes) in [
        ("403 Forbidden", vec![]),
        ("200 OK", vec![b' '; MAX_BYTES as usize + 1]),
        ("200 OK", b"<html>login</html>".to_vec()),
    ] {
        let (client, request) = mock(code, "", &bytes);
        assert!(client.read().is_err());
        request.join().unwrap();
    }
}

#[test]
fn multistatus_must_confirm_the_requested_collection_in_a_successful_propstat() {
    let status = |code: u16, ty: &str| {
        format!(
            "<propstat><prop><resourcetype>{ty}</resourcetype></prop><status>HTTP/1.1 {code}</status></propstat>"
        )
    };
    let denied = status(403, "<collection/>");
    let file = status(200, "");
    let wrap = |path: &str, body: &str| {
        format!(
            r#"<multistatus xmlns="DAV:"><response><href>{path}</href>{body}</response></multistatus>"#
        )
    };
    for xml in [
        String::new(),
        "<html>login</html>".into(),
        wrap("/dav/", &file),
        wrap("/dav/", &denied),
        wrap("/dav/", &format!("{denied}{file}")),
        wrap("/other/", &status(200, "<collection/>")),
        wrap("/dav/", &status(200, r#"<collection xmlns="other"/>"#)),
        wrap(
            "/dav/",
            &status(200, &format!("{}<collection/>", " ".repeat(65536))),
        ),
    ] {
        let (client, request) = mock("207 Multi-Status", "", xml.as_bytes());
        assert!(client.verify().is_err());
        request.join().unwrap();
    }
}
