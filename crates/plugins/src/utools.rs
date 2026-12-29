//! 只支持 uTools 的独立 preload 脚本。发现和导入只读数据，不运行脚本或加载网页。
mod import;
mod script;

pub use import::{Import, preview};
pub(crate) use script::check_script;

use rtools_i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path};

/// 允许通过文字搜索调用的功能。code 原样交给运行时，cmds 保留清单中的声明顺序。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feature {
    pub code: String,
    pub cmds: Vec<String>,
    pub explain: String,
}

pub(crate) struct Manifest {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) entry: String,
    pub(crate) features: Vec<Feature>,
}

fn matches_platform(value: Option<&Value>) -> bool {
    let current = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        "linux" => "linux",
        _ => return false,
    };
    match value {
        None => true,
        Some(Value::String(name)) => name == current,
        Some(Value::Array(names)) => names.iter().any(|name| name == current),
        _ => false,
    }
}

fn label(value: &Value, max: usize) -> Option<&str> {
    let s = value.as_str()?.trim();
    (!s.is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)).then_some(s)
}

fn commands(value: &Value) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    // 对象形式的文件、图片、正则等匹配指令不能退化为普通文本指令。
    let items = value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice);
    for item in items.iter().filter(|v| v.is_string()) {
        let name = label(item, 80).ok_or_else(|| tr("uTools 文本指令必须为 1 至 80 个可见字符"))?;
        if !names.iter().any(|s| s == name) {
            if names.len() >= 32 {
                return Err(tr("单个 uTools 功能最多支持 32 条不同的文本指令").into());
            }
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

fn features(items: &[Value]) -> Result<Vec<Feature>, String> {
    let mut selected = Vec::new();
    let mut codes = BTreeSet::new();
    for item in items {
        if !matches_platform(item.get("platform")) {
            continue;
        }
        let cmds = commands(&item["cmds"])?;
        if cmds.is_empty() {
            continue;
        }
        if selected.len() >= 160 {
            return Err(tr("单个 uTools 插件最多支持 160 个文本功能").into());
        }
        let code = label(&item["code"], 128).ok_or_else(|| tr("uTools 功能缺少有效的 code"))?;
        if !codes.insert(code) {
            return Err(tr("uTools 插件的功能 code 重复").into());
        }
        let explain = label(&item["explain"], 512)
            .or_else(|| label(&item["description"], 512))
            .unwrap_or_default();
        selected.push(Feature {
            code: code.to_owned(),
            cmds,
            explain: explain.to_owned(),
        });
    }
    if selected.is_empty() {
        return Err(tr("没有适用于本机的 uTools 文本指令，暂不支持仅靠匹配规则触发的插件").into());
    }
    Ok(selected)
}

fn stable_id(name: &str, features: &[Feature]) -> String {
    // 不使用来源路径、可由作者指定的 id 或脚本内容。移动工程或修改脚本后保持同一标识。
    let codes: BTreeSet<_> = features.iter().map(|f| f.code.as_str()).collect();
    let mut digest = Sha256::new();
    for field in std::iter::once(name).chain(codes) {
        digest.update((field.len() as u64).to_le_bytes());
        digest.update(field.as_bytes());
    }
    let hex = format!("{:x}", digest.finalize());
    format!("utools-{}", &hex[..32])
}

/// 只解析 JSON。调用者在读取脚本前还要用 package::check_entry 逐级检查文件。
pub(crate) fn parse(_dir: &Path, raw: &str) -> Result<Manifest, String> {
    let data: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| trf!("plugin.json 格式错误：{}", e))?;
    if data.get("entry").is_some() {
        return Err(tr("请使用 uTools 的 preload 入口，不能同时声明 entry").into());
    }
    if !matches_platform(data.get("platform")) {
        return Err(tr("此 uTools 插件不支持当前系统").into());
    }
    let path = data["preload"]
        .as_str()
        .ok_or_else(|| tr("仅支持带独立 preload 脚本的 uTools 插件"))?;
    let entry = path.strip_prefix("./").unwrap_or(path);
    if entry.len() > 512
        || !entry.ends_with(".js")
        || entry.contains(['\\', ':', '\0'])
        || entry.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(tr("preload 必须是插件目录内的相对 .js 路径").into());
    }
    let features = features(
        data["features"]
            .as_array()
            .ok_or_else(|| tr("缺少 uTools 功能清单 features"))?,
    )?;
    let name = label(&data["name"], 128)
        .or_else(|| label(&data["pluginName"], 128))
        .unwrap_or(&features[0].cmds[0])
        .to_owned();
    let description = label(&data["description"], 1024)
        .unwrap_or(&features[0].explain)
        .to_owned();
    Ok(Manifest {
        id: stable_id(&name, &features),
        name,
        description,
        entry: entry.to_owned(),
        features,
    })
}

#[cfg(test)]
mod tests;
