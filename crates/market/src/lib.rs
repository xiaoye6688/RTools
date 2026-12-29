//! RTools 和 ZTools V2 插件市场。网络与安装操作须在后台执行，均不执行插件。

#![forbid(unsafe_code)]

mod archive;
mod catalog;
mod distribution;
pub mod managed;
mod registry;

pub use distribution::{UpdateMode, browse, bundled, check_updates, parse_catalog, update};
pub use registry::{Runtime, Source, version};

use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const CATALOG: &str = "https://cdn.ztools.cn/plugins-v2/catalog.json";
const CATALOG_LIMIT: u64 = 8 * 1024 * 1024;
const DOWNLOAD_LIMIT: u64 = 8 * 1024 * 1024;

/// 市场中的一个插件。不兼容的条目可以用于浏览，但不可安装。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub source: Source,
    pub runtime: Runtime,
    pub category: String,
    pub changelog: String,
    pub featured: bool,
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub author: String,
    pub permissions: Vec<String>,
    package: Result<Package, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Package {
    bundled: bool,
    url: String,
    size: u64,
    sha256: String,
    entry: String,
}

impl Listing {
    /// 只判断目录元数据。安装时仍需验证包内容，运行时只能支持部分 V2 功能。
    pub fn compatibility(&self) -> Result<(), String> {
        self.package.as_ref().map(|_| ()).map_err(Clone::clone)
    }

    pub fn download_url(&self) -> Option<&str> {
        self.package.as_ref().ok().map(|p| p.url.as_str())
    }

    /// ZIP 的字节数。
    pub fn download_size(&self) -> Option<u64> {
        self.package.as_ref().ok().map(|p| p.size)
    }
}

/// 读取原有 ZTools V2 兼容目录。
pub fn list() -> Result<Vec<Listing>, String> {
    catalog::parse(&get(CATALOG, CATALOG_LIMIT)?)
}

/// 用户确认插件及权限后调用。成功返回新插件目录，拒绝覆盖同名目录。
pub fn install(listing: &Listing, root: &Path) -> Result<PathBuf, String> {
    match listing.source {
        Source::ZTools => install_with(listing, root, get),
        Source::RTools => distribution::install(listing, root),
    }
}

fn install_with(
    listing: &Listing,
    root: &Path,
    mut fetch: impl FnMut(&str, u64) -> Result<Vec<u8>, String>,
) -> Result<PathBuf, String> {
    listing.compatibility()?;
    // 只使用新目录中的地址和摘要，避免安装已经下架或在确认后变更的版本。
    let current = catalog::parse(&fetch(CATALOG, CATALOG_LIMIT)?)?
        .into_iter()
        .find(|item| item == listing)
        .ok_or("插件已变更或下架，请刷新市场并重新确认")?;
    let package = current.package.as_ref().map_err(Clone::clone)?;
    let bytes = fetch(&package.url, package.size)?;
    verify_bytes(package, &bytes)?;
    archive::install(&bytes, &current, package, root)
}

fn verify_bytes(package: &Package, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != package.size {
        return Err("插件包大小不符，已取消安装".into());
    }
    if format!("{:x}", Sha256::digest(bytes)) != package.sha256 {
        return Err("插件包 SHA-256 校验失败，已取消安装".into());
    }
    Ok(())
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .new_agent();
    // ZIP 已压缩，避免 HTTP 二次压缩导致传输大小超出目录中的精确字节数。
    let mut response = agent
        .get(url)
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(code) => format!("插件市场返回 HTTP {code}"),
            ureq::Error::Timeout(_) => "插件市场请求超时".into(),
            _ => "连接官方插件市场失败，请检查网络或系统证书".into(),
        })?;
    if response.status() != 200 {
        return Err(format!("插件市场返回了意外状态 {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| "插件市场响应过大或下载中断".into())
}

#[cfg(test)]
mod tests;
