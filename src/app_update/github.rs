//! 常规检查只读 GitHub 正式版链接。确有新版时才取校验清单并查询本机安装包的长度。
//! 所有资产都固定在同一标签下，不抓取 HTML，也不跟随任意第三方跳转。
use super::{
    Asset, Failure, INVALID, LATEST, MAX_DEADLINE, Metadata, RELEASES, agent, device, download,
    now, rate_limit, resolve, valid_sha256,
};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use ureq::{Agent, Body, http::Response};
use url::Url;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Cooldowns {
    pub api: u64,
    pub web: u64,
}

impl Cooldowns {
    // 两个来源独立计时。旧版本收到的 API 限流不会阻止查询正式版链接。
    fn attempt(
        until: &mut u64,
        time: u64,
        request: impl FnOnce() -> Result<Metadata, Failure>,
    ) -> Result<Metadata, Failure> {
        if *until > time && *until <= MAX_DEADLINE {
            return Err(Failure::RetryAt(*until));
        }
        let result = request();
        *until = match result {
            Err(Failure::RetryAt(t)) => t,
            _ => 0,
        };
        result
    }

    fn query(
        &mut self,
        time: u64,
        web: impl FnOnce() -> Result<Metadata, Failure>,
        api: impl FnOnce() -> Result<Metadata, Failure>,
    ) -> Result<Metadata, Failure> {
        let first = match Self::attempt(&mut self.web, time, web) {
            Ok(data) => return Ok(data),
            Err(error) => error,
        };
        Self::attempt(&mut self.api, time, api).map_err(|second| match (first, second) {
            (Failure::RetryAt(a), Failure::RetryAt(b)) => Failure::RetryAt(a.min(b)),
            (error @ Failure::Error(_), _) | (_, error) => error,
        })
    }
}

pub(super) fn fetch(
    current: &str,
    os: &str,
    arch: &str,
    limits: &mut Cooldowns,
) -> Result<Metadata, Failure> {
    let client = agent();
    let mut page = None;
    let result = limits.query(
        now(),
        || {
            let deadline = Instant::now() + Duration::from_secs(12);
            let response = request(&client, &format!("{RELEASES}/latest"), Kind::Head, deadline)?;
            let metadata = published(&response)?;
            let Some(release) = resolve(&metadata, current, os, arch)? else {
                return Ok(metadata);
            };
            let Some(target) = device(os, arch) else {
                return Ok(metadata);
            };
            let base = format!("{RELEASES}/download/{}", metadata.tag_name);
            match packages(&client, &base, &release.version, target, deadline) {
                Ok(assets) => Ok(Metadata { assets, ..metadata }),
                Err(error) => {
                    page = Some(metadata);
                    Err(error)
                }
            }
        },
        || fetch_api(&client),
    );
    // 正式标签已验证但资产暂不可用时仍能打开发布说明，绝不猜测下载信息。
    match (page, result) {
        (Some(known), Ok(api)) if known.tag_name == api.tag_name => Ok(api),
        (Some(known), _) => Ok(known),
        (None, result) => result,
    }
}

fn published<T>(response: &Response<T>) -> Result<Metadata, Failure> {
    if !response.status().is_redirection() {
        return Err(INVALID.into());
    }
    let location = location(response)?;
    let prefix = format!("{RELEASES}/tag/");
    let tag = location
        .strip_prefix(&prefix)
        .or_else(|| location.strip_prefix(prefix.strip_prefix("https://github.com")?))
        .ok_or(INVALID)?;
    // resolve 在构造任何资产地址前校验稳定标签、语义版本和官方仓库。
    Ok(Metadata {
        tag_name: tag.into(),
        html_url: format!("{prefix}{tag}"),
        draft: false,
        prerelease: false,
        assets: vec![],
    })
}

fn packages(
    agent: &Agent,
    base: &str,
    version: &str,
    target: &str,
    deadline: Instant,
) -> Result<Vec<Asset>, Failure> {
    let bytes = asset(
        agent,
        &format!("{base}/SHA256SUMS"),
        Kind::Manifest,
        deadline,
    )?
    .body_mut()
    .with_config()
    .limit(32 * 1024)
    .read_to_vec()
    .map_err(|_| INVALID)?;
    let manifest = std::str::from_utf8(&bytes).map_err(|_| INVALID)?;
    let suffixes: &[&str] = if target.starts_with("windows-") {
        &["-setup.exe", ".zip"]
    } else {
        &[".dmg"]
    };
    let mut assets = Vec::new();
    for suffix in suffixes {
        let name = format!("RTools-{version}-{target}{suffix}");
        let digest = checksum(manifest, &name)?;
        let url = format!("{base}/{name}");
        let response = asset(agent, &url, Kind::Head, deadline)?;
        let size = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .filter(|n| (1..=download::MAX_BYTES).contains(n))
            .ok_or(INVALID)?;
        assets.push(Asset {
            name,
            state: "uploaded".into(),
            size,
            browser_download_url: url,
            digest: Some(format!("sha256:{digest}")),
        });
    }
    Ok(assets)
}

fn checksum<'a>(manifest: &'a str, name: &str) -> Result<&'a str, Failure> {
    let mut matches = manifest.lines().filter_map(|line| {
        let (hash, file) = line.split_once("  ")?;
        (file == name).then_some(hash)
    });
    let hash = matches.next().ok_or(INVALID)?;
    if matches.next().is_some() || !valid_sha256(hash) {
        return Err(INVALID.into());
    }
    Ok(hash)
}

#[derive(Clone, Copy)]
enum Kind {
    Head,
    Manifest,
    Api,
}

fn fetch_api(agent: &Agent) -> Result<Metadata, Failure> {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut response = request(agent, LATEST, Kind::Api, deadline)?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()
        .map_err(|_| "未能读取 GitHub 版本信息")?;
    serde_json::from_slice(&bytes).map_err(|_| INVALID.into())
}

fn location<T>(response: &Response<T>) -> Result<&str, Failure> {
    response
        .headers()
        .get("location")
        .and_then(|h| h.to_str().ok())
        .ok_or(INVALID.into())
}

fn asset(
    agent: &Agent,
    url: &str,
    kind: Kind,
    deadline: Instant,
) -> Result<Response<Body>, Failure> {
    let mut url = Url::parse(url).map_err(|_| INVALID)?;
    for _ in 0..=download::MAX_REDIRECTS {
        let response = request(agent, url.as_str(), kind, deadline)?;
        if response.status().as_u16() == 200 {
            return Ok(response);
        }
        let next = url.join(location(&response)?).map_err(|_| INVALID)?;
        url = download::trusted(next).map_err(|_| INVALID)?;
    }
    Err(INVALID.into())
}

fn request(
    agent: &Agent,
    url: &str,
    kind: Kind,
    deadline: Instant,
) -> Result<Response<Body>, Failure> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or("检查更新超时")?;
    let request = match kind {
        Kind::Head => agent.head(url),
        Kind::Manifest => agent.get(url),
        Kind::Api => agent
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2026-03-10"),
    };
    let response = request
        .header("User-Agent", "RTools")
        .header("Accept-Encoding", "identity")
        .config()
        .timeout_global(Some(remaining))
        .build()
        .call()
        .map_err(|error| match error {
            ureq::Error::Timeout(_) => "检查更新超时",
            _ => "无法连接 GitHub，请稍后再试",
        })?;
    match response.status().as_u16() {
        200 => Ok(response),
        301 | 302 | 303 | 307 | 308 if !matches!(kind, Kind::Api) => Ok(response),
        403 | 429 => Err(rate_limit(response.headers(), now())),
        503 if response.headers().contains_key("retry-after") => {
            Err(rate_limit(response.headers(), now()))
        }
        404 => Err("GitHub 未找到正式版本".into()),
        _ => Err("GitHub 响应异常".into()),
    }
}

#[cfg(test)]
mod tests;
