//! 自动检查只读取正式版信息。用户确认后才能下载通过版本、架构和摘要校验的安装包。

use rtools_catalog::provenance;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

mod cache;
pub(crate) mod download;
#[cfg(test)]
mod tests;
pub(crate) use cache::{FALLBACK_AGE, RETRY, Report, check};

const LATEST: &str = "https://api.github.com/repos/xiaoye6688/RTools/releases/latest";
pub(crate) const RELEASES: &str = "https://github.com/xiaoye6688/RTools/releases";
const INVALID: &str = "GitHub 版本信息无效";
// HTTP 日期四位年份的最大值。损坏的响应或缓存不能让定时器溢出。
const MAX_DEADLINE: u64 = 253_402_300_799;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) version: String,
    pub(crate) page: String,
    pub(crate) download: Option<Package>,
    pub(crate) portable: Option<Package>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Deserialize, Serialize)]
struct Metadata {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize, Serialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// 服务器要求等待，手动检查也不应早于这个 Unix 时间。
    RetryAt(u64),
    Error(String),
}

impl From<&'static str> for Failure {
    fn from(reason: &'static str) -> Self {
        Self::Error(reason.into())
    }
}

fn rate_limit(headers: &ureq::http::HeaderMap, now: u64) -> Failure {
    let header = |key: &str| headers.get(key)?.to_str().ok();
    let retry = header("retry-after").and_then(|value| {
        if let Ok(seconds) = value.parse() {
            return now.checked_add(seconds);
        }
        let date = chrono::DateTime::parse_from_rfc2822(value).ok()?;
        u64::try_from(date.timestamp()).ok()
    });
    // 剩余额度充足时，常规配额的重置时间并非二级限流的截止时间。
    let reset = match header("x-ratelimit-remaining") {
        Some("0") | None => header("x-ratelimit-reset").and_then(|s| s.parse().ok()),
        _ => None,
    };
    let valid = |until: &u64| *until <= MAX_DEADLINE;
    let until = retry
        .filter(valid)
        .max(reset.filter(valid))
        .unwrap_or_else(|| now.saturating_add(RETRY));
    Failure::RetryAt(until.max(now.saturating_add(60)))
}

fn fetch() -> Result<Metadata, Failure> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .new_agent();
    let mut response = agent
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "RTools")
        .header("X-GitHub-Api-Version", "2026-03-10")
        .call()
        .map_err(|error| match error {
            ureq::Error::Timeout(_) => "检查更新超时",
            _ => "无法连接 GitHub，请稍后再试",
        })?;
    match response.status().as_u16() {
        200 => {}
        403 | 429 => return Err(rate_limit(response.headers(), now())),
        503 if response.headers().contains_key("retry-after") => {
            return Err(rate_limit(response.headers(), now()));
        }
        404 => return Err("GitHub 未找到正式版本".into()),
        _ => return Err("GitHub 响应异常".into()),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()
        .map_err(|_| "未能读取 GitHub 版本信息")?;
    serde_json::from_slice(&bytes).map_err(|_| INVALID.into())
}

fn resolve(
    metadata: &Metadata,
    current: &str,
    os: &str,
    arch: &str,
) -> Result<Option<Release>, &'static str> {
    let tag = &metadata.tag_name;
    let version = tag.strip_prefix("rust-v").ok_or(INVALID)?;
    let remote = Version::parse(version).map_err(|_| INVALID)?;
    let page = format!("{RELEASES}/tag/{tag}");
    if metadata.draft
        || metadata.prerelease
        || !remote.pre.is_empty()
        || !remote.build.is_empty()
        || metadata.html_url != page
    {
        return Err(INVALID);
    }
    let installed = Version::parse(current).map_err(|_| "当前版本号无效")?;
    if !remote.cmp_precedence(&installed).is_gt() {
        return Ok(None);
    }
    // 与 packaging/release.py 的 DEVICES 一致。不支持的平台只能打开版本详情。
    let target = match (os, arch) {
        ("windows", "x86_64") => Some("windows-x64"),
        ("windows", "aarch64") => Some("windows-arm64"),
        ("macos", "x86_64") => Some("macos-x64"),
        ("macos", "aarch64") => Some("macos-arm64"),
        _ => None,
    };
    let asset = |suffix: &str| {
        let name = format!("RTools-{version}-{}{suffix}", target?);
        let url = format!("{RELEASES}/download/{tag}/{name}");
        // 只返回根据正式版本和本机架构构造的链接，且须在已上传的资产中精确匹配。
        let asset = metadata.assets.iter().find(|a| {
            a.name == name
                && a.state == "uploaded"
                && (1..=download::MAX_BYTES).contains(&a.size)
                && a.browser_download_url == url
        })?;
        let hash = asset.digest.as_deref()?.strip_prefix("sha256:")?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        Some(Package {
            name,
            url,
            size: asset.size,
            sha256: hash.to_ascii_lowercase(),
        })
    };
    let (download, portable) = match os {
        "windows" => (asset("-setup.exe"), asset(".zip")),
        "macos" => (asset(".dmg"), None),
        _ => (None, None),
    };
    Ok(Some(Release {
        version: version.into(),
        page,
        download,
        portable,
    }))
}
