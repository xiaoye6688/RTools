//! 只把可显示的描述和经过约束的格式选择器交给界面，不保留媒体地址或请求头。
use super::{FFMPEG, Format, Info, LOOKUP};
use rtools_i18n::tr;
use serde_json::Value;
use url::Url;

const NONE: &str = "没有可用的带声音视频格式";

pub(super) fn decode(bytes: &[u8], url: &Url, ffmpeg: bool) -> Result<Info, String> {
    let data: Value = serde_json::from_slice(bytes).map_err(|_| tr(LOOKUP))?;
    if !data.is_object()
        || data["_type"].as_str().is_some_and(|t| t != "video")
        || !data["entries"].is_null()
        || data["is_live"] == true
        || matches!(
            data["live_status"].as_str(),
            Some("is_live" | "is_upcoming")
        )
        || data["availability"].as_str().is_some_and(|a| a != "public")
        || protected(&data)
    {
        return Err(tr("仅支持可公开访问的单条非直播视频").into());
    }
    let name = data["title"].as_str().unwrap_or("").trim();
    let title = if name.is_empty() { "RTools" } else { name }
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(160)
        .collect::<String>();
    let duration = data["duration"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.round() as u64);
    let streams = data["formats"]
        .as_array()
        .map_or(std::slice::from_ref(&data), Vec::as_slice);
    let formats = choices(streams, url, &title, ffmpeg)?;
    Ok(Info {
        title,
        duration,
        formats,
    })
}

fn protected(item: &Value) -> bool {
    !item["has_drm"].is_null() && item["has_drm"] != false
}

fn playable(item: &Value) -> bool {
    let id = item["format_id"].as_str().unwrap_or_default();
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && !protected(item)
        && matches!(
            item["protocol"].as_str(),
            Some("http" | "https" | "http_dash_segments" | "m3u8_native")
        )
        && item["url"].as_str().is_none_or(super::accepts)
}

fn size(stream: &Value) -> Option<u64> {
    stream["filesize"].as_u64().filter(|&n| n > 0)
}

fn height(stream: &Value) -> u64 {
    stream["height"].as_u64().unwrap_or_default().min(100_000)
}

fn choices(streams: &[Value], url: &Url, title: &str, ffmpeg: bool) -> Result<Vec<Format>, String> {
    let mut available = streams
        .iter()
        .rev()
        .filter(|s| playable(s))
        .collect::<Vec<_>>();
    // yt-dlp 的格式列表默认从低到高排序。相同分辨率优先选择无需合并的版本。
    let audio = available.iter().copied().find(|s| {
        s["vcodec"] == "none"
            && s["acodec"] != "none"
            && matches!(
                s["ext"].as_str(),
                Some("m4a" | "webm" | "mp4" | "opus" | "aac")
            )
    });
    available.retain(|s| {
        s["vcodec"] != "none"
            && matches!(
                s["ext"].as_str(),
                Some("mp4" | "webm" | "mkv" | "mov" | "m4v" | "flv" | "3gp")
            )
    });
    available.sort_by_key(|s| (std::cmp::Reverse(height(s)), s["acodec"] == "none"));
    let mut choices = Vec::new();
    let mut needs_ffmpeg = false;
    for item in available {
        let id = item["format_id"].as_str().ok_or_else(|| tr(LOOKUP))?;
        let mut ext = item["ext"].as_str().ok_or_else(|| tr(LOOKUP))?;
        let merge = item["acodec"] == "none";
        let mut bytes = size(item);
        let selector = if merge {
            let Some(sound) = audio else { continue };
            if !ffmpeg {
                needs_ffmpeg = true;
                continue;
            }
            let audio_id = sound["format_id"].as_str().ok_or_else(|| tr(LOOKUP))?;
            ext = match (ext, sound["ext"].as_str()) {
                ("mp4", Some("m4a" | "mp4" | "aac")) => "mp4",
                ("webm", Some("webm")) => "webm",
                _ => "mkv",
            };
            bytes = bytes.zip(size(sound)).and_then(|(v, a)| v.checked_add(a));
            format!("bestvideo[format_id='{id}']+bestaudio[format_id='{audio_id}']")
        } else {
            // 数字 ID 也必须使用字符串比较，否则 yt-dlp 会按数值属性筛选。
            format!("best[format_id='{id}']")
        };
        let mut label = ext.to_ascii_uppercase();
        let height = height(item);
        if height > 0 {
            label.push_str(&format!(" · {height}p"));
        }
        if let Some(n) = bytes {
            label.push_str(&format!(" · {:.1} MiB", n as f64 / 1_048_576.0));
        }
        if merge {
            label.push_str(" · FFmpeg");
        }
        if choices
            .iter()
            .any(|f: &Format| f.label == label || f.id == selector)
        {
            continue;
        }
        choices.push(Format {
            label,
            id: selector,
            ext: ext.into(),
            source: url.clone(),
            title: title.to_owned(),
            merge,
        });
        if choices.len() == 12 {
            break;
        }
    }
    if choices.is_empty() {
        return Err(tr(if needs_ffmpeg { FFMPEG } else { NONE }).into());
    }
    Ok(choices)
}
