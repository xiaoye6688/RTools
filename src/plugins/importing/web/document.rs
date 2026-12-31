//! 主文档适配。不把用户查询、命令名或第三方 JS 的文本拼入 HTML。
use crate::plugins::webview::assets;
use rtools_i18n::{tr, trf};
use rtools_plugins::utools::{Feature, check_script};
use serde_json::{Value, json};
use std::collections::HashMap;

const BRIDGE: &str = "rtools-utools.js";
const INVALID: &str = "网页插件入口必须是插件目录内的 HTML 文件";

pub(super) fn local_path(path: &Value) -> Result<&str, String> {
    let path = path.as_str().unwrap_or_default();
    // 单个前导斜线表示插件根目录，不将其作为操作系统绝对路径。
    let key = path
        .strip_prefix("./")
        .or_else(|| path.strip_prefix('/'))
        .unwrap_or(path);
    if key.len() > 512
        || key.split('/').any(|p| {
            p.is_empty()
                || p.len() > 128
                || p.starts_with('.')
                || p.ends_with('.')
                || p.contains("..")
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return Err(tr(INVALID).into());
    }
    Ok(key)
}

fn script_source(tag: &str) -> Option<&str> {
    let mut rest = tag;
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        let key = rest.split(['=', ' ', '\t', '\r', '\n']).next()?;
        rest = rest[key.len()..].trim_start();
        if !rest.starts_with('=') {
            continue;
        }
        rest = rest[1..].trim_start();
        let value;
        if let Some(q @ ('\'' | '"')) = rest.chars().next() {
            (value, rest) = rest[1..].split_once(q)?;
        } else {
            value = rest.split_whitespace().next()?;
            rest = &rest[value.len()..];
        }
        if key.eq_ignore_ascii_case("src") {
            return Some(value.trim());
        }
    }
    None
}

// 预检常见的缺构建产物和外部脚本。实际资源访问始终由 WebView 的协议与 CSP 约束。
fn script_tags(
    html: &str,
    entry: &str,
    files: &HashMap<String, Vec<u8>>,
    preload: Option<&str>,
) -> Result<(usize, bool), String> {
    let lower = html.to_ascii_lowercase();
    let mut first = None;
    let mut explicit = false;
    let mut offset = 0;
    while let Some(i) = lower[offset..].find('<') {
        let start = offset + i;
        offset = start + 1;
        let rest = &lower[offset..];
        if rest.starts_with("!--") {
            offset += rest.find("-->").map_or(rest.len(), |i| i + 3);
            continue;
        }
        if !rest
            .strip_prefix("script")
            .is_some_and(|s| s.starts_with('>') || s.starts_with(char::is_whitespace))
        {
            continue;
        }
        first.get_or_insert(start);
        let end = offset + rest.find('>').ok_or_else(|| tr(INVALID))?;
        if let Some(src) = script_source(&html[offset + 6..end]) {
            let key = assets::script_key(entry, src)
                .filter(|k| k.ends_with(".js") || k.ends_with(".mjs"))
                .filter(|k| files.get(k).is_some_and(|bytes| !bytes.is_empty()))
                .ok_or_else(|| {
                    trf!(
                        "网页缺少可用的本地脚本 {}，请导入已构建的插件目录",
                        src.chars().take(110).collect::<String>()
                    )
                })?;
            explicit |= Some(key.as_str()) == preload;
        }
        offset = lower[end..]
            .find("</script")
            .map_or(html.len(), |i| end + i + 8);
    }
    Ok((
        first
            .or_else(|| lower.find("</head>"))
            .unwrap_or(html.len()),
        explicit,
    ))
}

pub(super) fn adapt(
    files: &mut HashMap<String, Vec<u8>>,
    entry: &str,
    data: &Value,
    features: &[Feature],
) -> Result<(), String> {
    if !entry.ends_with(".html") && !entry.ends_with(".htm") {
        return Err(tr(INVALID).into());
    }
    let mut html = String::from_utf8(files.remove(entry).ok_or_else(|| tr(INVALID))?)
        .map_err(|_| tr(INVALID))?;
    if !html.contains('<')
        || html.contains('\0')
        || files.keys().any(|k| k.eq_ignore_ascii_case(BRIDGE))
    {
        return Err(tr(INVALID).into());
    }
    let mut preload = None;
    if let Some(value) = data.get("preload") {
        let key = local_path(value)?;
        let script = files
            .get(key)
            .filter(|_| key.ends_with(".js"))
            .and_then(|s| std::str::from_utf8(s).ok())
            .ok_or_else(|| tr("preload 路径无效"))?;
        if !script.trim().is_empty() {
            check_script(script)?;
            preload = Some(key);
        }
    }
    let (offset, explicit) = script_tags(&html, entry, files, preload)?;
    let mut tags = format!(r#"<script charset="utf-8" src="/{BRIDGE}"></script>"#);
    if let Some(key) = preload.filter(|_| !explicit) {
        tags.push_str(&format!(
            r#"<script charset="utf-8" src="/{key}"></script>"#
        ));
    }
    html.insert_str(offset, &tags);
    files.insert(entry.into(), html.into_bytes());
    files.insert(BRIDGE.into(), bridge(features).into_bytes());
    Ok(())
}

// 与文本执行器共享平台过滤后的指令，避免混合功能把普通命令误报为划词事件。
fn bridge(features: &[Feature]) -> String {
    format!(
        "({})({});",
        include_str!("bridge.js").trim(),
        json!(features)
    )
}
