//! RTools 插件市场。网络与安装操作须在后台执行，均不执行插件。

#![forbid(unsafe_code)]

mod archive;
mod distribution;
pub mod managed;
mod registry;

pub use distribution::{
    UpdateMode, browse, bundled, check_updates, install, parse_catalog, update,
};
pub use registry::{Runtime, version};

use rtools_i18n::{tr, trf};
use sha2::{Digest, Sha256};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const CATALOG_LIMIT: u64 = 8 * 1024 * 1024;
const DOWNLOAD_LIMIT: u64 = 8 * 1024 * 1024;

/// 市场中的一个插件。不兼容的条目可以用于浏览，但不可安装。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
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
    /// 仅根据目录检查权限和入口。安装时仍需重新核对目录、摘要和包内清单。
    pub fn compatibility(&self) -> Result<(), String> {
        self.checked_package().map(|_| ())
    }

    // 目录条目用于安装前的完整比对，只在取出错误时按当前语言翻译。
    fn checked_package(&self) -> Result<&Package, String> {
        self.package.as_ref().map_err(|key| tr(key).to_owned())
    }

    pub fn download_url(&self) -> Option<&str> {
        self.package.as_ref().ok().map(|p| p.url.as_str())
    }

    /// ZIP 的字节数。
    pub fn download_size(&self) -> Option<u64> {
        self.package.as_ref().ok().map(|p| p.size)
    }
}

fn verify_bytes(package: &Package, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != package.size {
        return Err(tr("插件包大小不符，已取消安装").into());
    }
    if format!("{:x}", Sha256::digest(bytes)) != package.sha256 {
        return Err(tr("插件包 SHA-256 校验失败，已取消安装").into());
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
            ureq::Error::StatusCode(code) => trf!("插件市场返回 HTTP {}", code),
            ureq::Error::Timeout(_) => tr("插件市场请求超时").into(),
            _ => tr("连接官方插件市场失败，请检查网络或系统证书").into(),
        })?;
    if response.status() != 200 {
        return Err(trf!("插件市场返回了意外状态 {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| tr("插件市场响应过大或下载中断").into())
}
