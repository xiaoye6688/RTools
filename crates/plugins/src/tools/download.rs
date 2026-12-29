//! 下载、校验和解包均在临时文件中进行，只发布通过检查的单个普通文件。
use super::{Dependency, Paths};
use rtools_i18n::tr;
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    time::Duration,
};
use tempfile::NamedTempFile;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const MAX_BYTES: u64 = 512 * 1024 * 1024;
const INVALID_SIZE: &str = "工具文件为空或超过 512 MiB";
const SAVE_ERROR: &str = "无法写入工具文件，请检查插件目录权限与磁盘空间";
const INVALID_ZIP: &str = "工具 ZIP 文件无效、包含重复条目或目录过大";

pub(super) fn request(url: &str) -> Result<ureq::Body, String> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let response = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .new_agent()
        .get(url)
        .header("User-Agent", "RTools")
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|e| match e {
            ureq::Error::Timeout(_) => tr("下载工具超时"),
            _ => tr("工具下载失败，请检查网络与下载地址"),
        })?;
    if response.status().as_u16() != 200 {
        return Err(tr("请使用无需跳转、可直接下载的 HTTPS 地址").into());
    }
    let body = response.into_body();
    if body
        .content_length()
        .is_some_and(|n| !(1..=MAX_BYTES).contains(&n))
    {
        return Err(tr(INVALID_SIZE).into());
    }
    Ok(body)
}

pub(super) fn save(dep: &Dependency, paths: &Paths, reader: impl Read) -> Result<(), String> {
    paths.vacant(&dep.name)?;
    let mut download = NamedTempFile::new_in(&paths.tools).map_err(|_| tr(SAVE_ERROR))?;
    let actual = transfer(reader, download.as_file_mut(), MAX_BYTES)?;
    if !actual.eq_ignore_ascii_case(&dep.sha256) {
        return Err(tr("工具 SHA-256 校验失败，未安装").into());
    }
    let tool = if let Some(member) = &dep.member {
        paths.vacant(&dep.name)?;
        let mut file = NamedTempFile::new_in(&paths.tools).map_err(|_| tr(SAVE_ERROR))?;
        extract(download.as_file_mut(), member, file.as_file_mut())?;
        file
    } else {
        download
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tool.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o700))
            .map_err(|_| tr(SAVE_ERROR))?;
    }
    tool.as_file().sync_all().map_err(|_| tr(SAVE_ERROR))?;
    // 校验期间用户可能移动了目录或安装了另一个版本。最终写入仍拒绝覆盖。
    paths.vacant(&dep.name)?;
    tool.persist_noclobber(paths.tools.join(&dep.name))
        .map_err(|_| tr("无法安装工具，已保留原文件"))?;
    Ok(())
}

fn transfer(mut reader: impl Read, file: &mut File, limit: u64) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = reader.read(&mut buffer).map_err(|_| tr("工具下载中断"))?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > limit {
            return Err(tr(INVALID_SIZE).into());
        }
        file.write_all(&buffer[..n]).map_err(|_| tr(SAVE_ERROR))?;
        hash.update(&buffer[..n]);
    }
    if size == 0 {
        return Err(tr(INVALID_SIZE).into());
    }
    Ok(format!("{:x}", hash.finalize()))
}

// 限制 ZIP 元数据的累计读取量，避免在检查条目数量前解析过大的目录。
struct ArchiveReader<'a> {
    file: &'a mut File,
    budget: &'a Cell<u64>,
}

impl Read for ArchiveReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let remaining = self.budget.get();
        if remaining == 0 && !buffer.is_empty() {
            return Err(io::Error::other(tr(INVALID_ZIP)));
        }
        let len = buffer.len().min(remaining as usize);
        let count = self.file.read(&mut buffer[..len])?;
        self.budget.set(remaining - count as u64);
        Ok(count)
    }
}

impl Seek for ArchiveReader<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

fn extract(file: &mut File, member: &str, output: &mut File) -> Result<(), String> {
    file.rewind().map_err(|_| tr(INVALID_ZIP))?;
    let budget = Cell::new(16 * 1024 * 1024);
    let reader = ArchiveReader {
        file,
        budget: &budget,
    };
    let mut archive = zip::ZipArchive::new(reader).map_err(|_| tr(INVALID_ZIP))?;
    if archive.len() > 8192
        || archive.has_duplicate_names()
        || archive
            .has_overlapping_entries()
            .map_err(|_| tr(INVALID_ZIP))?
    {
        return Err(tr(INVALID_ZIP).into());
    }
    let entry = archive
        .by_name(member)
        .map_err(|_| tr("ZIP 中没有指定的工具文件"))?;
    if entry.name_raw() != member.as_bytes()
        || entry.enclosed_name().is_none()
        || entry.is_dir()
        || entry.is_symlink()
        || entry.encrypted()
        || !matches!(
            entry.unix_mode().unwrap_or_default() & 0o170000,
            0 | 0o100000
        )
    {
        return Err(tr("工具必须是 ZIP 中的普通文件").into());
    }
    let size = entry.size();
    if !(1..=MAX_BYTES).contains(&size) {
        return Err(tr(INVALID_SIZE).into());
    }
    budget.set(MAX_BYTES);
    let written = io::copy(&mut entry.take(size + 1), output).map_err(|_| tr("工具解压失败"))?;
    if written != size {
        return Err(tr("工具解压长度与声明不符").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_caps_work_without_a_content_length() {
        let mut file = tempfile::tempfile().unwrap();
        let input = io::repeat(1);
        assert_eq!(transfer(input, &mut file, 4).unwrap_err(), INVALID_SIZE);
        assert_eq!(file.metadata().unwrap().len(), 0);
        transfer(io::repeat(1).take(4), &mut file, 4).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 4);
    }
}
