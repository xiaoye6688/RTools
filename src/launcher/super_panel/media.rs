//! 仅根据选中文件的后缀构造菜单，用户确认后再在后台逐个转码。
pub(super) mod dependencies;
mod ffmpeg;
mod installed;
pub(super) use dependencies::find_tool;
#[cfg(test)]
mod tests;

use rtools_i18n::{tr, trf};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tempfile::TempPath;

const VIDEO: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "3gp", "3g2", "mpeg", "mpg", "m2ts",
    "mts", "ogv",
];
const AUDIO: &[&str] = &[
    "mp3", "wav", "m4a", "m4b", "aac", "flac", "ogg", "oga", "opus", "wma", "aiff", "aif",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Mp4,
    WebM,
    Mov,
    Mp3,
    M4a,
    Wav,
    Flac,
}

impl Format {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::WebM => "WebM",
            Self::Mov => "MOV",
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::Wav => "WAV",
            Self::Flac => "FLAC",
        }
    }

    pub(super) fn is_video(self) -> bool {
        matches!(self, Self::Mp4 | Self::WebM | Self::Mov)
    }
}

fn matches(path: &Path, choices: &[&str]) -> bool {
    path.extension()
        .is_some_and(|ext| choices.iter().any(|s| ext.eq_ignore_ascii_case(s)))
}

pub(super) fn all_video(files: &[PathBuf]) -> bool {
    !files.is_empty() && files.iter().all(|p| matches(p, VIDEO))
}

pub(super) fn formats(files: &[PathBuf]) -> Vec<Format> {
    use Format::*;
    let video = all_video(files);
    if !video
        && (files.is_empty()
            || files
                .iter()
                .any(|p| !matches(p, AUDIO) && !matches(p, VIDEO)))
    {
        return Vec::new();
    }
    [Mp4, WebM, Mov, Mp3, M4a, Wav, Flac]
        .into_iter()
        .filter(|f| video || !f.is_video())
        .filter(|f| files.iter().any(|p| !matches(p, &[f.label()])))
        .collect()
}

const UNSUPPORTED: &str = "请选择本地音频或视频文件";
const FAILED: &str = "无法转换，请检查媒体流和 FFmpeg 编码器";
const SAVE_FAILED: &str = "无法导出到原目录，请检查权限和可用空间";

pub(super) fn convert(
    files: &[PathBuf],
    format: Format,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if !formats(files).contains(&format) {
        return Err(tr(UNSUPPORTED).into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err(stopped(0));
    }
    let bin =
        find_tool("ffmpeg").ok_or_else(|| tr("未找到 FFmpeg，请在超级面板中下载或切换来源"))?;
    let mut count = 0;
    let mut failure = None;
    for source in files {
        if cancel.load(Ordering::Acquire) {
            return Err(stopped(count));
        }
        match convert_one(&bin, source, format, cancel) {
            Ok(name) if files.len() == 1 => return Ok(trf!("已导出到原目录：{}", name)),
            Ok(_) => count += 1,
            Err(_) if cancel.load(Ordering::Acquire) => return Err(stopped(count)),
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    if let Some(reason) = failure {
        if files.len() == 1 {
            return Err(reason.to_owned());
        }
        return Err(trf!(
            "已导出 {} 个，失败 {} 个。{}",
            count,
            files.len() - count,
            reason
        ));
    }
    Ok(trf!("已导出 {} 个文件到各自的原目录", count))
}

fn stopped(done: usize) -> String {
    trf!("已停止转换，已导出 {} 个文件", done)
}

fn convert_one(
    bin: &Path,
    source: &Path,
    format: Format,
    cancel: &AtomicBool,
) -> Result<String, &'static str> {
    if !installed::local(source) || !fs::symlink_metadata(source).is_ok_and(|m| m.is_file()) {
        return Err(tr(UNSUPPORTED));
    }
    let folder = source.parent().ok_or(tr(UNSUPPORTED))?;
    // 在源文件所在卷的空目录内工作。中途取消或转码失败不会在最终路径留下残片。
    let stage = tempfile::Builder::new()
        .prefix(".rtools-media-")
        .tempdir_in(folder)
        .map_err(|_| tr(SAVE_FAILED))?;
    let extension = format.label().to_ascii_lowercase();
    let output = stage.path().join("output").with_extension(&extension);
    if !ffmpeg::run(bin, source, &output, format, cancel)
        || !fs::symlink_metadata(&output).is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return Err(tr(FAILED));
    }
    let temp = TempPath::try_from_path(output).map_err(|_| tr(SAVE_FAILED))?;
    save(temp, source, &extension, cancel)
}

pub(super) fn save(
    mut temp: TempPath,
    source: &Path,
    extension: &str,
    cancel: &AtomicBool,
) -> Result<String, &'static str> {
    for number in 1..=10000 {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let mut name = source.file_stem().ok_or(tr(UNSUPPORTED))?.to_owned();
        if number > 1 {
            name.push(format!(" ({number})"));
        }
        name.push(".");
        name.push(extension);
        // 直接尝试非覆盖式落盘，避免预先 exists 检查后另一个程序抢先写入。
        match temp.persist_noclobber(source.with_file_name(&name)) {
            Ok(()) => return Ok(name.to_string_lossy().into_owned()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => temp = error.path,
            Err(_) => break,
        }
    }
    Err(tr(SAVE_FAILED))
}
