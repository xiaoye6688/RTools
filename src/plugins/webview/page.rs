//! 页面始终来自本次运行的资源快照。除两个无参消息外，离线导入页可提交自己的数据快照。
use super::assets::Assets;
use serde_json::Value;
use std::borrow::Cow;
use url::Url;
use wry::http::{HeaderValue, Method, Request, Response, StatusCode};

pub(super) const PROTOCOL: &str = "rtools";
const SOURCE: &str = "rtools://localhost";
// Wry 在 Windows 上把自定义协议映射到 https://协议名.主机名。
#[cfg(windows)]
const ORIGIN: &str = "https://rtools.localhost";
#[cfg(target_os = "macos")]
const ORIGIN: &str = SOURCE;

pub(super) struct Page {
    assets: Assets,
    policy: HeaderValue,
}

impl Page {
    pub(super) fn new(assets: Assets, origins: &[String]) -> Result<Self, String> {
        Ok(Self {
            assets,
            policy: policy(origins)?,
        })
    }

    pub(super) fn url(&self) -> String {
        format!("{SOURCE}{}", self.assets.entry())
    }

    pub(super) fn document(&self) -> String {
        format!("{ORIGIN}{}", self.assets.entry())
    }

    pub(super) fn serve(&self, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
        let uri = request.uri();
        if request.method() != Method::GET
            || uri.scheme_str() != Some(PROTOCOL)
            || uri.authority().map(|a| a.as_str()) != Some("localhost")
        {
            return denied();
        }
        let Some((mime, bytes)) = self.assets.get(uri.path()) else {
            return denied();
        };
        Response::builder()
            .header("Content-Type", mime)
            .header("Cache-Control", "no-store")
            .header("Content-Security-Policy", &self.policy)
            .header("X-Content-Type-Options", "nosniff")
            .header("X-DNS-Prefetch-Control", "off")
            .header("Referrer-Policy", "no-referrer")
            .header(
                "Permissions-Policy",
                "camera=(), microphone=(), geolocation=(), display-capture=(), clipboard-read=(), clipboard-write=(), usb=(), serial=()",
            )
            .body(Cow::Owned(bytes.to_owned()))
            .unwrap_or_else(|_| denied())
    }
}

fn denied() -> Response<Cow<'static, [u8]>> {
    let mut response = Response::new(Cow::default());
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}

fn policy(origins: &[String]) -> Result<HeaderValue, String> {
    let mut connect = String::from("'self'");
    for value in origins {
        // 仅允许清单中完整且已规范化的 HTTPS 源，拒绝通配、路径和 CSP 分隔符。
        let url = Url::parse(value).map_err(|_| "网页插件的网络来源格式错误")?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != value.trim_end_matches('/')
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b":/.-[]".contains(&c))
        {
            return Err("网页插件仅允许明确的 HTTPS 来源".into());
        }
        connect.push(' ');
        connect.push_str(&url.origin().ascii_serialization());
    }
    let policy = format!(
        "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; \
         object-src 'none'; frame-src 'none'; worker-src 'none'; script-src 'self' 'unsafe-inline'; \
         style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data: blob:; \
         connect-src {connect}"
    );
    HeaderValue::from_str(&policy).map_err(|_| "网页插件权限格式错误".into())
}

pub(super) fn is_document(target: &str, document: &str) -> bool {
    target.split('#').next() == Some(document)
}

pub(super) fn bootstrap(input: &Value, document: &str) -> Result<String, String> {
    // 使用独立的初始化脚本，用户输入仅经 JSON.parse 进入页面，不拼接到 HTML。
    let data = serde_json::to_string(&input.to_string()).map_err(|_| "网页输入格式错误")?;
    let url = serde_json::to_string(document).map_err(|_| "网页地址格式错误")?;
    Ok(format!(
        r#"(() => {{
            if (window !== window.top || location.href.split('#')[0] !== {url}) return;
            const input = JSON.parse({data});
            const language = input.language;
            Object.defineProperty(window, "rtools", {{value: Object.freeze({{
                input,
                getLanguage: () => language,
                requestPin: () => window.ipc.postMessage("requestPin"),
                close: () => window.ipc.postMessage("close")
            }})}});
        }})();"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csp_cannot_be_extended_by_untrusted_sources() {
        let offline = policy(&[]).unwrap();
        assert!(offline.to_str().unwrap().ends_with("connect-src 'self'"));
        let allowed = policy(&["https://example.org:8443".into()]).unwrap();
        assert!(
            allowed
                .to_str()
                .unwrap()
                .ends_with("connect-src 'self' https://example.org:8443")
        );
        for invalid in [
            "http://example.org",
            "https://*.example.org",
            "https://example.org;script-src",
            "https://example.org\nX-Test:sample",
            "https://user@example.org",
            "https://example.org/path",
        ] {
            assert!(policy(&[invalid.into()]).is_err());
        }
    }

    #[test]
    fn protocol_and_navigation_only_allow_local_content() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "ok").unwrap();
        let page = Page::new(Assets::load(dir.path(), "index.html").unwrap(), &[]).unwrap();
        let serve = |url| page.serve(Request::get(url).body(vec![]).unwrap());
        assert_eq!(
            serve("rtools://localhost/index.html").status(),
            StatusCode::OK
        );
        assert_eq!(
            serve("rtools://localhost.evil/index.html").status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            serve("file://localhost/index.html").status(),
            StatusCode::NOT_FOUND
        );
        let doc = page.document();
        assert!(is_document(&format!("{doc}#tab"), &doc));
        assert!(!is_document(&format!("{doc}/other.html"), &doc));
        assert!(!is_document("https://example.org", &doc));
    }
}
