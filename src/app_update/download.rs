//! 只接收已按平台解析的发布资产。重定向的签名地址不写入磁盘、日志或错误提示。

use super::Package;
use rtools_i18n::trf;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

pub(super) const MAX_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const MAX_REDIRECTS: usize = 4;
const INVALID_URL: &str = "更新包下载地址无效";
const WRONG_SIZE: &str = "更新包大小不符，请重新下载";
const SAVE_ERROR: &str = "无法保存更新包，请检查下载目录权限和可用空间";

/// 在工作线程下载到指定目录，返回通过校验的文件路径。进度按已写入的字节计。
pub(crate) fn fetch(
    package: &Package,
    dir: &Path,
    progress: &AtomicU64,
    cancelled: &AtomicBool,
) -> Result<PathBuf, String> {
    progress.store(0, Ordering::Relaxed);
    if !(1..=MAX_BYTES).contains(&package.size) {
        return Err(WRONG_SIZE.into());
    }
    check_cancelled(cancelled)?;
    fs::create_dir_all(dir).map_err(|_| SAVE_ERROR)?;
    let mut body = request(&package.url, cancelled)?;
    if body.content_length().is_some_and(|n| n != package.size) {
        return Err(WRONG_SIZE.into());
    }
    save(package, dir, body.as_reader(), progress, cancelled)
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("已取消下载".into());
    }
    Ok(())
}

pub(super) fn trusted(url: Url) -> Result<Url, String> {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || !matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
    {
        return Err(INVALID_URL.into());
    }
    Ok(url)
}

fn request(url: &str, cancelled: &AtomicBool) -> Result<ureq::Body, String> {
    let mut url = trusted(Url::parse(url).map_err(|_| INVALID_URL)?)?;
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    // GitHub 首次跳转至发布 CDN 时可能较慢。后续读取仍限制单次等待时间。
    let wait = Some(Duration::from_secs(30));
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_resolve(wait)
        .timeout_connect(wait)
        .timeout_per_read(Some(Duration::from_secs(20)))
        .timeout_per_write(wait)
        .timeout_recv_response(wait)
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .new_agent();
    for _ in 0..=MAX_REDIRECTS {
        check_cancelled(cancelled)?;
        let response = agent
            .get(url.as_str())
            .header("User-Agent", "RTools")
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|error| match error {
                ureq::Error::Timeout(_) => "下载超时，请重试",
                _ => "无法连接 GitHub 下载服务器",
            })?;
        match response.status().as_u16() {
            200 => return Ok(response.into_body()),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|h| h.to_str().ok())
                    .ok_or(INVALID_URL)?;
                url = trusted(url.join(location).map_err(|_| INVALID_URL)?)?;
            }
            status => return Err(trf!("下载失败，服务器返回 HTTP {}", status)),
        }
    }
    Err("更新包下载重定向次数过多".into())
}

fn save(
    package: &Package,
    dir: &Path,
    reader: impl Read,
    progress: &AtomicU64,
    cancelled: &AtomicBool,
) -> Result<PathBuf, String> {
    check_cancelled(cancelled)?;
    let mut file = NamedTempFile::new_in(dir).map_err(|_| SAVE_ERROR)?;
    check_bytes(package, reader, |chunk, total| {
        check_cancelled(cancelled)?;
        file.write_all(chunk).map_err(|_| SAVE_ERROR)?;
        progress.store(total, Ordering::Relaxed);
        Ok(())
    })?;
    check_cancelled(cancelled)?;
    file.as_file().sync_all().map_err(|_| SAVE_ERROR)?;
    super::provenance::mark(file.path(), &package.url)?;
    persist(file, dir, &package.name, cancelled)
}

fn persist(
    mut file: NamedTempFile,
    dir: &Path,
    name: &str,
    cancelled: &AtomicBool,
) -> Result<PathBuf, String> {
    if name.contains(['/', '\\', ':']) {
        return Err(SAVE_ERROR.into());
    }
    let (stem, ext) = name.rsplit_once('.').ok_or(SAVE_ERROR)?;
    let mut path = dir.join(name);
    // 不预先判断路径是否存在，避免覆盖恰好在检查后出现的文件。
    for n in 1..=100 {
        check_cancelled(cancelled)?;
        match file.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => {
                file = error.file;
                path = dir.join(format!("{stem} ({n}).{ext}"));
            }
            Err(_) => return Err(SAVE_ERROR.into()),
        }
    }
    Err("下载目录中同名文件过多，请先清理".into())
}

fn check_bytes(
    package: &Package,
    mut reader: impl Read,
    mut consume: impl FnMut(&[u8], u64) -> Result<(), String>,
) -> Result<(), String> {
    let mut buffer = [0u8; 64 * 1024];
    let mut hash = Sha256::new();
    let mut total = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|_| "更新包读取中断，请重新下载")?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > package.size {
            return Err(WRONG_SIZE.into());
        }
        consume(&buffer[..count], total)?;
        hash.update(&buffer[..count]);
    }
    if total != package.size {
        return Err(WRONG_SIZE.into());
    }
    if format!("{:x}", hash.finalize()) != package.sha256 {
        return Err("更新包 SHA-256 校验失败，请重新下载".into());
    }
    Ok(())
}

/// 用户选择打开时再次校验本地文件。拒绝符号链接、非常规文件和内容变化。
pub(crate) fn verify(package: &Package, path: &Path) -> Result<(), String> {
    let missing = "更新包已移动或无法读取，请重新下载";
    let meta = fs::symlink_metadata(path).map_err(|_| missing)?;
    if !meta.is_file() || !(1..=MAX_BYTES).contains(&package.size) || meta.len() != package.size {
        return Err("更新包已变更，请重新下载".into());
    }
    let file = File::open(path).map_err(|_| missing)?;
    check_bytes(package, file, |_, _| Ok(()))
}

#[cfg(test)]
mod tests;
