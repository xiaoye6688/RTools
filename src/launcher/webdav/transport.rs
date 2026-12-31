//! 用户提供已存在的 WebDAV 目录。只允许 HTTPS，不跟随跳转，不把认证信息写入日志。
use super::snapshot::{MAX_BYTES, Snapshot};
use base64::{Engine, engine::general_purpose::STANDARD};
use rtools_i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use std::{io::Read, time::Duration};
use ureq::{
    http::{HeaderValue, Request, Response},
    tls::{RootCerts, TlsConfig, TlsProvider},
};
use url::Url;

const FILE: &str = "rtools-settings.json";
const ADDRESS: &str = "请输入已有的 HTTPS WebDAV 目录地址，不含账号、参数或文件名";
const CREDENTIALS: &str = "请检查账号和应用密码，以及目录读写权限";
const FOLDER: &str = "请确认 WebDAV 目录已创建，并检查地址和访问权限";
const CONNECT: &str = "连接失败，请检查网络、服务器地址和 HTTPS 证书";
pub(super) const MISSING: &str = "云端还没有设置，请先上传";
pub(super) const NO_ETAG: &str = "服务器未提供强 ETag，为避免覆盖，只能下载";

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Account {
    pub(super) address: String,
    pub(super) user: String,
}

impl Account {
    pub(super) fn directory(&self) -> Result<Url, String> {
        let raw = self.address.trim();
        if raw.is_empty()
            || raw.len() > 2048
            || raw.contains('\\')
            || raw.chars().any(char::is_control)
            || raw
                .trim_end_matches('/')
                .to_ascii_lowercase()
                .ends_with(".json")
        {
            return Err(tr(ADDRESS).into());
        }
        let mut url = Url::parse(raw).map_err(|_| tr(ADDRESS))?;
        if url.scheme() != "https"
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(tr(ADDRESS).into());
        }
        if !url.path().ends_with('/') {
            url.path_segments_mut().map_err(|_| tr(ADDRESS))?.push("");
        }
        if self.user.trim().is_empty()
            || self.user.len() > 512
            || self.user.contains(':')
            || self.user.chars().any(char::is_control)
        {
            return Err(tr(CREDENTIALS).into());
        }
        Ok(url)
    }
}

pub(super) struct Client {
    agent: ureq::Agent,
    directory: Url,
    auth: HeaderValue,
}

pub(super) struct Remote {
    pub(super) snapshot: Snapshot,
    pub(super) etag: Option<String>,
}

fn status(code: u16) -> String {
    match code {
        301..=399 | 404 | 409 | 405 => tr(FOLDER).into(),
        401 | 403 => tr(CREDENTIALS).into(),
        412 | 423 => tr("云端文件已更改或锁定，请重新预览后再上传").into(),
        _ => trf!("WebDAV 请求失败，服务器返回 HTTP {}", code),
    }
}

fn strong_tag(response: &Response<ureq::Body>) -> Option<String> {
    let mut tags = response.headers().get_all("etag").iter();
    let tag = tags.next()?.to_str().ok()?;
    let body = tag.strip_prefix('"')?.strip_suffix('"')?;
    (tags.next().is_none()
        && tag.len() <= 512
        && body.bytes().all(|b| b.is_ascii_graphic() && b != b'"'))
    .then(|| tag.to_owned())
}

impl Client {
    pub(super) fn new(account: &Account, password: &str) -> Result<Self, String> {
        let directory = account.directory()?;
        if password.is_empty() || password.len() > 4096 || password.chars().any(char::is_control) {
            return Err(tr(CREDENTIALS).into());
        }
        let bytes = STANDARD.encode(format!("{}:{password}", account.user));
        let mut auth =
            HeaderValue::from_str(&format!("Basic {bytes}")).map_err(|_| tr(CREDENTIALS))?;
        auth.set_sensitive(true);
        Ok(Self {
            agent: agent(),
            directory,
            auth,
        })
    }

    fn request(&self, method: &str, url: &Url) -> ureq::http::request::Builder {
        Request::builder()
            .method(method)
            .uri(url.as_str())
            .header("User-Agent", "RTools")
            .header("Authorization", self.auth.clone())
            .header("Accept-Encoding", "identity")
    }

    fn send(
        &self,
        builder: ureq::http::request::Builder,
        body: &[u8],
    ) -> Result<Response<ureq::Body>, String> {
        let request = builder.body(body).map_err(|_| tr(ADDRESS))?;
        self.agent.run(request).map_err(|_| tr(CONNECT).into())
    }

    /// 仅读取目录自身属性，不遍历目录、不创建或修改测试文件。
    pub(super) fn verify(&self) -> Result<(), String> {
        let request = self
            .request("PROPFIND", &self.directory)
            .header("Depth", "0")
            .header("Content-Type", "application/xml; charset=utf-8");
        let response = self.send(
            request,
            br#"<propfind xmlns="DAV:"><prop><resourcetype/></prop></propfind>"#,
        )?;
        match response.status().as_u16() {
            207 => verify_collection(response.into_body(), &self.directory),
            code => Err(status(code)),
        }
    }

    fn file(&self) -> Result<Url, String> {
        self.directory.join(FILE).map_err(|_| tr(ADDRESS).into())
    }

    pub(super) fn read(&self) -> Result<Option<Remote>, String> {
        let response = self.send(self.request("GET", &self.file()?), &[])?;
        match response.status().as_u16() {
            200 => {}
            404 => return Ok(None),
            code => return Err(status(code)),
        }
        let etag = strong_tag(&response);
        let mut bytes = Vec::new();
        response
            .into_body()
            .as_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| tr(CONNECT))?;
        Ok(Some(Remote {
            snapshot: Snapshot::decode(&bytes)?,
            etag,
        }))
    }

    /// 创建限制为不存在的文件，替换要求服务器版本与用户预览时完全一致。
    pub(super) fn upload(&self, data: &[u8], etag: Option<&str>) -> Result<(), String> {
        let request = self
            .request("PUT", &self.file()?)
            .header("Content-Type", "application/json; charset=utf-8");
        let request = match etag {
            None => request.header("If-None-Match", "*"),
            Some(value) => request.header("If-Match", value),
        };
        let response = self.send(request, data)?;
        match response.status().as_u16() {
            200 | 201 | 204 => Ok(()),
            code => Err(status(code)),
        }
    }
}

const DAV: &str = "DAV:";

// 207 只代表存在多项结果，不能证明目标目录可读。目录属性和状态码必须在同一 propstat。
fn verify_collection(mut body: ureq::Body, directory: &Url) -> Result<(), String> {
    let mut xml = String::new();
    const LIMIT: u64 = 64 * 1024;
    body.as_reader()
        .take(LIMIT + 1)
        .read_to_string(&mut xml)
        .map_err(|_| tr(FOLDER))?;
    if xml.len() as u64 > LIMIT {
        return Err(tr(FOLDER).into());
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 512,
    };
    let doc = roxmltree::Document::parse_with_options(&xml, options).map_err(|_| tr(FOLDER))?;
    let root = doc.root_element();
    if root.has_tag_name((DAV, "multistatus"))
        && root.children().any(|node| collection(node, directory))
    {
        return Ok(());
    }
    Err(tr(FOLDER).into())
}

fn collection(response: roxmltree::Node<'_, '_>, directory: &Url) -> bool {
    if !response.has_tag_name((DAV, "response")) {
        return false;
    }
    let Some(href) = response
        .children()
        .find(|n| n.has_tag_name((DAV, "href")))
        .and_then(|n| n.text())
        .and_then(|s| directory.join(s.trim()).ok())
    else {
        return false;
    };
    if href.origin() != directory.origin()
        || href.path().trim_end_matches('/') != directory.path().trim_end_matches('/')
    {
        return false;
    }
    response
        .children()
        .filter(|n| n.has_tag_name((DAV, "propstat")))
        .any(|stat| {
            let ok = stat
                .children()
                .find(|n| n.has_tag_name((DAV, "status")))
                .and_then(|n| n.text())
                .is_some_and(|s| {
                    let mut parts = s.split_ascii_whitespace();
                    parts.next().is_some_and(|v| v.starts_with("HTTP/"))
                        && parts.next() == Some("200")
                });
            ok && stat
                .children()
                .filter(|n| n.has_tag_name((DAV, "prop")))
                .flat_map(|prop| prop.children())
                .filter(|n| n.has_tag_name((DAV, "resourcetype")))
                .any(|ty| ty.children().any(|n| n.has_tag_name((DAV, "collection"))))
        })
}

fn agent() -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let wait = Some(Duration::from_secs(10));
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .allow_non_standard_methods(true) // WebDAV PROPFIND
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_resolve(wait)
        .timeout_connect(wait)
        .timeout_per_read(wait)
        .timeout_per_write(wait)
        .timeout_recv_response(wait)
        .timeout_global(Some(Duration::from_secs(20)));
    // 单测改用仅回环可见的 mock，地址校验仍一律要求 HTTPS。
    #[cfg(test)]
    let config = config.https_only(false).proxy(None);
    config.build().new_agent()
}

#[cfg(test)]
mod tests;
