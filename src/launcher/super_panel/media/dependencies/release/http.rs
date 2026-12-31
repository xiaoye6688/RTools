//! 只接受调用方固定的 GitHub 地址。限流时读取同仓库发布页，不把签名链接写入错误信息。

use super::{INVALID, Progress, ensure_active};
use rtools_i18n::{tr, trf};
use std::{io::Read, time::Duration};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

const LIMIT: u64 = 1024 * 1024;

fn agent(timeout: u64) -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let wait = Some(Duration::from_secs(15));
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_resolve(wait)
        .timeout_connect(wait)
        .timeout_per_read(wait)
        .timeout_per_write(wait)
        .timeout_recv_response(wait)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build()
        .new_agent()
}

fn get(client: &ureq::Agent, url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    client
        .get(url)
        .header("User-Agent", "RTools")
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|error| {
            tr(match error {
                ureq::Error::Timeout(_) => "下载超时，请重试",
                _ => "无法连接 GitHub 下载服务器",
            })
            .into()
        })
}

pub(super) fn text(url: &str) -> Result<String, String> {
    let response = get(&agent(10), url)?;
    if response.status().as_u16() != 200 {
        return Err(trf!(
            "下载失败，服务器返回 HTTP {}",
            response.status().as_u16()
        ));
    }
    let mut contents = String::new();
    response
        .into_body()
        .as_reader()
        .take(LIMIT + 1)
        .read_to_string(&mut contents)
        .map_err(|_| tr(INVALID))?;
    if contents.len() as u64 > LIMIT {
        return Err(tr(INVALID).into());
    }
    Ok(contents)
}

pub(super) fn tag(repo: &str) -> Result<String, String> {
    let response = get(
        &agent(10),
        &format!("https://github.com/{repo}/releases/latest"),
    )?;
    if !response.status().is_redirection() {
        return Err(tr(INVALID).into());
    }
    response
        .headers()
        .get("location")
        .and_then(|h| h.to_str().ok())
        .and_then(|url| url.strip_prefix(&format!("https://github.com/{repo}/releases/tag/")))
        .map(String::from)
        .ok_or_else(|| tr(INVALID).into())
}

pub(super) fn asset(url: &str, progress: &Progress) -> Result<ureq::Body, String> {
    let client = agent(900);
    let mut target = Url::parse(url).map_err(|_| tr(INVALID))?;
    for _ in 0..=4 {
        ensure_active(progress)?;
        let response = get(&client, target.as_str())?;
        match response.status().as_u16() {
            200 => return Ok(response.into_body()),
            301 | 302 | 303 | 307 | 308 => {
                target = response
                    .headers()
                    .get("location")
                    .and_then(|h| h.to_str().ok())
                    .and_then(cdn)
                    .ok_or_else(|| tr(INVALID))?;
            }
            status => return Err(trf!("下载失败，服务器返回 HTTP {}", status)),
        }
    }
    Err(tr("更新包下载重定向次数过多").into())
}

pub(super) fn cdn(location: &str) -> Option<Url> {
    let url = Url::parse(location).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && matches!(
            url.host_str(),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        ))
    .then_some(url)
}
