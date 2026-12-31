//! 只在用户显式点击后调用本机 yt-dlp。选区匹配不联网、不查询 DNS，也不执行程序。
mod formats;
pub(super) mod process;
#[cfg(test)]
mod tests;

use super::media;
use rtools_i18n::{tr, trf};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tempfile::TempPath;
use url::{Host, Url};

const INVALID: &str = "请选择单条公开的 HTTP 或 HTTPS 视频链接";
const MISSING: &str = "未找到 yt-dlp，请在超级面板中下载或切换来源";
const LOOKUP: &str = "无法解析此视频，请检查公开访问权限、网络和 yt-dlp 版本";
const DOWNLOAD: &str = "视频下载失败，请重新解析并检查网络与可用空间";
const SAVE: &str = "无法写入系统下载目录，请检查权限和可用空间";
const FFMPEG: &str = "未找到 FFmpeg，请在超级面板中下载或切换来源";

#[derive(Clone)]
pub(in crate::launcher) struct Info {
    pub title: String,
    pub duration: Option<u64>,
    pub(super) formats: Vec<Format>,
}

#[derive(Clone)]
pub(super) struct Format {
    pub label: String,
    id: String,
    ext: String,
    source: Url,
    title: String,
    merge: bool,
}

pub(super) fn accepts(url: &str) -> bool {
    parse(url).is_some()
}

// 离屏自检只解码固定的模拟结果，不建立网络连接或启动外部工具。
pub(super) fn sample_info() -> Info {
    let data = serde_json::json!({
        "title":"Mountain Trail", "duration":122, "availability":"public",
        "formats":[
            {"format_id":"1","ext":"mp4","protocol":"https","height":480,"vcodec":"h264","acodec":"aac","filesize":5242880},
            {"format_id":"2","ext":"mp4","protocol":"https","height":720,"vcodec":"h264","acodec":"aac","filesize":15728640},
            {"format_id":"3","ext":"webm","protocol":"https","height":1080,"vcodec":"vp9","acodec":"opus","filesize":28311552}
        ]
    });
    formats::decode(
        data.to_string().as_bytes(),
        &Url::parse("https://example.org/watch?v=demo").unwrap(),
        false,
    )
    .unwrap()
}

fn parse(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.len() > 4096
        || text.contains('\\')
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let authority = text.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = Url::parse(text).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    // 过滤可直接辨认的本机、保留地址和内网域名。无法通过此处的文本检查判断 DNS 或后续跳转。
    let public = match url.host()? {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            name.contains('.')
                && name.split('.').all(|label| !label.is_empty())
                && ![
                    "localhost",
                    "local",
                    "localdomain",
                    "internal",
                    "lan",
                    "home",
                    "arpa",
                ]
                .contains(&name.rsplit('.').next()?)
        }
        Host::Ipv4(ip) => {
            let [a, b, ..] = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && a != 0
                && a < 224
                && !matches!((a, b), (100, 64..=127) | (198, 18..=19))
        }
        Host::Ipv6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a) && !matches!((a, b), (0x2002, _) | (0x2001, 0 | 0xdb8))
        }
    };
    public.then_some(url)
}

fn active(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(tr("已取消").into())
    } else {
        Ok(())
    }
}

pub(super) fn inspect(url: &str, cancel: &AtomicBool) -> Result<Info, String> {
    active(cancel)?;
    let url = parse(url).ok_or_else(|| tr(INVALID))?;
    let dir = tempfile::tempdir().map_err(|_| tr(LOOKUP))?;
    let mut cmd = process::command(dir.path())?;
    cmd.args(["--simulate", "--dump-single-json", "--", url.as_str()]);
    let data = process::run(cmd, cancel, Duration::from_secs(60), LOOKUP)?;
    active(cancel)?;
    formats::decode(&data, &url, media::find_tool("ffmpeg").is_some())
}

pub(super) fn download(url: &str, format: &Format, cancel: &AtomicBool) -> Result<String, String> {
    active(cancel)?;
    let url = parse(url)
        .filter(|u| *u == format.source)
        .ok_or_else(|| tr(INVALID))?;
    let dir = dirs::download_dir()
        .filter(|p| p.is_absolute() && p.is_dir())
        .ok_or_else(|| tr(SAVE))?;
    let stage = tempfile::Builder::new()
        .prefix(".rtools-video-")
        .tempdir_in(&dir)
        .map_err(|_| tr(SAVE))?;
    let mut cmd = process::command(stage.path())?;
    if format.merge {
        let ffmpeg = media::find_tool("ffmpeg").ok_or_else(|| tr(FFMPEG))?;
        cmd.arg("--ffmpeg-location")
            .arg(ffmpeg)
            .args(["--merge-output-format", &format.ext]);
    }
    // 固定临时文件名，站点标题不参与命令行、输出模板或扩展名选择。
    cmd.args([
        "--no-overwrites",
        "--no-continue",
        "--no-mtime",
        "--no-simulate",
        "--output",
        "video.%(ext)s",
        "--format",
        &format.id,
        "--",
        url.as_str(),
    ]);
    process::run(cmd, cancel, Duration::from_secs(3600), DOWNLOAD)?;
    active(cancel)?;
    publish(stage.path(), &dir, format, cancel)
}

fn publish(
    stage: &Path,
    dir: &Path,
    format: &Format,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let output = stage.join("video").with_extension(&format.ext);
    if !fs::symlink_metadata(&output).is_ok_and(|meta| meta.is_file() && meta.len() > 0) {
        return Err(tr(DOWNLOAD).into());
    }
    let temp = TempPath::try_from_path(output).map_err(|_| tr(SAVE))?;
    let stem: String = format
        .title
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(46)
        .collect();
    let target = dir.join(format!(
        "RTools - {}.video",
        stem.trim_end_matches([' ', '.'])
    ));
    let name = media::save(temp, &target, &format.ext, cancel).map_err(|_| {
        if cancel.load(Ordering::Acquire) {
            tr("已取消")
        } else {
            tr(SAVE)
        }
    })?;
    Ok(trf!("已保存到下载目录：{}", name))
}
