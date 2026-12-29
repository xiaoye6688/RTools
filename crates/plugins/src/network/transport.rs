//! 声明式插件的 HTTPS 通道。授权列表只来自宿主，错误信息不包含地址或正文。

use rtools_i18n::{tr, trf};
use std::time::Duration;
use ureq::{
    Body,
    http::Response,
    tls::{RootCerts, TlsConfig, TlsProvider},
};
use url::Url;

const MAX_URL: usize = 8192;
const MAX_BODY: usize = 64 * 1024;

fn authorized_url(origins: &[String], address: &str) -> Result<Url, String> {
    if address.len() > MAX_URL
        || address.contains(['\\', '#'])
        || address.contains(char::is_control)
        || address.trim() != address
    {
        return Err(tr("插件请求地址无效或过长").into());
    }
    let url = Url::parse(address).map_err(|_| tr("插件请求地址无效"))?;
    // 解析后仅传递规范化的地址给客户端，避免两次对原始主机名的解读不同。
    if url.as_str().len() > MAX_URL
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || !origins.contains(&url.origin().ascii_serialization())
    {
        return Err(tr("插件仅能访问已授权的 HTTPS 来源，且地址不能包含凭据").into());
    }
    Ok(url)
}

fn validate_body(body: &str) -> Result<(), String> {
    if body.len() > MAX_BODY || serde_json::from_str::<serde_json::Value>(body).is_err() {
        return Err(tr("插件 POST 正文必须是有效的 JSON 且不超过 64 KiB").into());
    }
    Ok(())
}

fn decode(mut response: Response<Body>) -> Result<String, String> {
    let status = response.status();
    if status.is_redirection() {
        return Err(tr("插件请求不允许重定向").into());
    }
    if !status.is_success() {
        return Err(trf!("插件请求返回 HTTP {}", status.as_u16()));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY as u64)
        .read_to_vec()
        .map_err(|_| tr("插件响应超过 64 KiB 或传输中断"))?;
    String::from_utf8(bytes).map_err(|_| tr("插件响应需要使用 UTF-8 编码").into())
}

pub(super) fn request(
    origins: &[String],
    url: &str,
    json_body: Option<&str>,
) -> Result<String, String> {
    let url = authorized_url(origins, url)?;
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .new_agent();
    let result = if let Some(body) = json_body {
        validate_body(body)?;
        agent
            .post(url.as_str())
            .header("Content-Type", "application/json")
            .send(body)
    } else {
        agent.get(url.as_str()).call()
    };
    let response = result.map_err(|error| match error {
        ureq::Error::Timeout(_) => tr("插件请求超时"),
        _ => tr("无法连接插件服务，请检查网络和系统证书"),
    })?;
    decode(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_need_the_exact_authorized_origin() {
        let origins = ["https://api.example.org".to_owned()];
        let target = "https://API.example.org:443/demo?q=1";
        let url = authorized_url(&origins, target).unwrap();
        assert_eq!(url.as_str(), "https://api.example.org/demo?q=1");
        assert!(authorized_url(&[], target).is_err());
        for address in [
            "http://api.example.org/",
            "https://api.example.org:9000/",
            "https://api.example.org.invalid/",
            "https://other.example.org/",
            "https://demo@api.example.org/",
            "https://api.example.org@other.example.org/",
            "https://api.example.org/\n",
            "https://api.example.org/#demo",
            "blob:https://api.example.org/demo",
        ] {
            assert!(authorized_url(&origins, address).is_err());
        }
    }

    #[test]
    fn rejects_invalid_post_data_before_sending() {
        assert!(validate_body("{}").is_ok());
        assert!(validate_body("invalid").unwrap_err().contains("JSON"));
        let oversized = " ".repeat(MAX_BODY) + "{}";
        assert!(validate_body(&oversized).unwrap_err().contains("64 KiB"));
    }

    fn mock(status: u16, bytes: &[u8]) -> Response<Body> {
        Response::builder()
            .status(status)
            .body(Body::builder().data(bytes))
            .unwrap()
    }

    #[test]
    fn responses_must_be_successful_bounded_and_utf8() {
        let ok = vec![b'a'; MAX_BODY];
        assert_eq!(decode(mock(200, &ok)).unwrap().len(), MAX_BODY);
        assert!(decode(mock(200, &vec![0; MAX_BODY + 1])).is_err());
        assert!(decode(mock(200, &[0xff])).is_err());
        assert!(decode(mock(307, b"")).unwrap_err().contains("重定向"));
        let err = decode(mock(401, b"private")).unwrap_err();
        assert!(err.contains("401") && !err.contains("private"));
    }
}
