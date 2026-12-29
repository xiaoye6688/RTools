//! 本地插件的持久化目录及可选工具。只有宿主确认安装后才会联网。
mod download;
mod storage;
#[cfg(test)]
mod tests;

use rtools_i18n::tr;
use serde::Deserialize;
use std::{fmt, path::Path};
pub use storage::{Paths, prepare};

/// 一个直链文件或 ZIP 中的指定普通文件。sha256 始终对应完整下载件。
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub member: Option<String>,
    pub platform: Option<String>,
}

impl fmt::Debug for Dependency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // URL 可能含临时下载令牌。
        f.debug_struct("Dependency")
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

impl Dependency {
    /// 无平台字段的工具适用于所有平台。
    pub fn applicable(&self) -> bool {
        self.platform
            .as_deref()
            .is_none_or(|p| p == std::env::consts::OS)
    }

    /// 只验证清单中的地址、路径和指纹格式，不访问磁盘或网络。
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.platform.as_deref(), None | Some("windows" | "macos")) {
            return Err(tr("工具平台必须是 windows 或 macos").into());
        }
        if !valid_part(&self.name)
            || self
                .member
                .as_deref()
                .is_some_and(|name| name.len() > 512 || !name.split('/').all(valid_part))
        {
            return Err(tr("工具名称或 ZIP 内文件路径不合法").into());
        }
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(tr("工具需要完整的 SHA-256 校验值").into());
        }
        if self.url.len() > 2048 || !valid_url(&self.url) {
            return Err(tr("工具需要不含登录信息的 HTTPS 直链").into());
        }
        Ok(())
    }

    /// 仅在用户明确同意后从工作线程调用。下载、校验并安装，不启动工具。
    /// 拒绝不兼容的平台、非本地目录、重定向、超限内容及重名目标。
    pub fn install(&self, dir: &Path) -> Result<(), String> {
        self.validate()?;
        if !self.applicable() {
            return Err(tr("依赖工具不适用于当前平台").into());
        }
        let paths = prepare(dir)?;
        paths.vacant(&self.name)?;
        let mut body = download::request(&self.url)?;
        download::save(self, &paths, body.as_reader())
    }
}

fn valid_url(value: &str) -> bool {
    let Ok(url) = url::Url::parse(value) else {
        return false;
    };
    url.as_str() == value
        && url.scheme() == "https"
        && url.host_str().is_some_and(|host| !host.contains('*'))
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

fn valid_part(part: &str) -> bool {
    if part.is_empty()
        || part.len() > 128
        || part.starts_with('.')
        || part.ends_with('.')
        || part.contains("..")
        || !part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-+".contains(&c))
    {
        return false;
    }
    // Windows 保留名即使附加扩展名也会被解释为设备。
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}
