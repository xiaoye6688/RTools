//! 只在工作线程中拉取已知发布源。临时目录由调用者私有持有，校验前绝不执行下载内容。
mod http;
mod metadata;

use super::{Progress, Tool};
use rtools_i18n::tr;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const INVALID: &str = "无法验证工具的发布信息，请稍后重试";
pub(super) const SAVE: &str = "无法保存工具，请检查目录权限和可用空间";
const BAD_ARCHIVE: &str = "工具压缩包缺少有效的独立程序";
const WRONG_SIZE: &str = "更新包大小不符，请重新下载";
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;
const MAX_BINARY: u64 = 384 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(in crate::launcher::super_panel) struct Release {
    pub version: String,
    pub size: u64,
    tool: Tool,
    url: String,
    digest: String,
    entry: Option<String>,
}

impl Release {
    // 仅用于离屏视图，缺少可执行的下载地址与有效摘要。
    pub(super) fn sample(tool: Tool, version: &str, size: u64) -> Self {
        Self {
            tool,
            version: version.into(),
            size,
            url: String::new(),
            digest: String::new(),
            entry: None,
        }
    }
}

/// 只查询当前平台可校验的稳定版，不下载或运行任何程序。
pub(in crate::launcher::super_panel) fn check(tool: Tool) -> Result<Release, String> {
    metadata::Source::native(tool)?.check()
}

fn ensure_active(progress: &Progress) -> Result<(), String> {
    if progress.cancelled() {
        return Err(tr("已取消下载").into());
    }
    Ok(())
}

/// 将指定版本下载到新建的私有暂存目录，失败或取消时不覆盖已有文件。
pub(super) fn download(
    tool: Tool,
    release: &Release,
    dest: &Path,
    progress: &Progress,
) -> Result<(), String> {
    ensure_active(progress)?;
    if tool != release.tool
        || !dest.is_absolute()
        || dest.file_name() != Some(tool.filename().as_ref())
    {
        return Err(tr(INVALID).into());
    }
    let mut body = http::asset(&release.url, progress)?;
    let size = download_size(release.size, body.content_length())?;
    save(release, dest, body.as_reader(), size, progress)
}

fn download_size(declared: u64, actual: Option<u64>) -> Result<u64, String> {
    let size = actual.unwrap_or(declared);
    if actual == Some(0) || size > MAX_DOWNLOAD || (declared != 0 && size != declared) {
        return Err(tr(WRONG_SIZE).into());
    }
    Ok(size)
}

fn save(
    release: &Release,
    dest: &Path,
    input: impl Read,
    size: u64,
    progress: &Progress,
) -> Result<(), String> {
    let dir = dest.parent().ok_or_else(|| tr(SAVE))?;
    let mut binary = NamedTempFile::new_in(dir).map_err(|_| tr(SAVE))?;
    if let Some(entry) = &release.entry {
        // ZIP 先流式写到匿名文件，避免整包驻留内存，且只解压指定文件。
        let mut archive = tempfile::tempfile_in(dir).map_err(|_| tr(SAVE))?;
        receive(release, input, &mut archive, size, progress)?;
        extract(archive, entry, binary.as_file_mut(), progress)?;
    } else {
        receive(release, input, binary.as_file_mut(), size, progress)?;
    }
    ensure_active(progress)?;
    binary.as_file().sync_all().map_err(|_| tr(SAVE))?;
    ensure_active(progress)?;
    binary.persist_noclobber(dest).map_err(|_| tr(SAVE))?;
    Ok(())
}

fn receive(
    release: &Release,
    mut input: impl Read,
    file: &mut File,
    size: u64,
    progress: &Progress,
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buf = vec![0; 64 * 1024];
    progress.report(0, size);
    loop {
        ensure_active(progress)?;
        let n = input
            .read(&mut buf)
            .map_err(|_| tr("更新包读取中断，请重新下载"))?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > MAX_DOWNLOAD || (size != 0 && bytes > size) {
            return Err(tr(WRONG_SIZE).into());
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|_| tr(SAVE))?;
        progress.report(bytes, size);
    }
    if bytes == 0 || (size != 0 && bytes != size) {
        return Err(tr(WRONG_SIZE).into());
    }
    if format!("{:x}", hash.finalize()) != release.digest {
        return Err(tr("更新包 SHA-256 校验失败，请重新下载").into());
    }
    ensure_active(progress)
}

fn extract(
    mut archive: File,
    entry: &str,
    output: &mut File,
    progress: &Progress,
) -> Result<(), String> {
    archive.rewind().map_err(|_| tr(SAVE))?;
    let mut archive = zip::ZipArchive::new(archive).map_err(|_| tr(BAD_ARCHIVE))?;
    let mut exe = archive.by_name(entry).map_err(|_| tr(BAD_ARCHIVE))?;
    let size = exe.size();
    if !(1..=MAX_BINARY).contains(&size)
        || exe.enclosed_name().is_none()
        || !exe.is_file()
        || exe.is_symlink()
        || exe.encrypted()
        || exe.name().map_err(|_| tr(BAD_ARCHIVE))? != entry
    {
        return Err(tr(BAD_ARCHIVE).into());
    }
    let mut extracted = 0;
    let mut buf = vec![0; 64 * 1024];
    loop {
        ensure_active(progress)?;
        let n = exe.read(&mut buf).map_err(|_| tr(BAD_ARCHIVE))?;
        if n == 0 {
            break;
        }
        extracted += n as u64;
        if extracted > size {
            return Err(tr(BAD_ARCHIVE).into());
        }
        output.write_all(&buf[..n]).map_err(|_| tr(SAVE))?;
    }
    if extracted != size {
        return Err(tr(BAD_ARCHIVE).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
