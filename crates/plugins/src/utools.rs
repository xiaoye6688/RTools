//! 解析 uTools 的本地入口与命令。发现和导入只读数据，不运行脚本或加载网页。
mod import;
mod rules;
mod script;

pub(crate) use import::modules;
pub use import::{Import, PackagePreview, preview, preview_package};
pub use script::check_script;

/// 文本工作进程和隔离网页共用的存储适配器源码；仅操作宿主传入的数据快照。
pub const DATABASE_JS: &str = include_str!("utools/database.mjs");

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
    #[serde(default)]
    rules: Vec<rules::Rule>,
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
        let mut cmds = commands(&item["cmds"])?;
        let rules = rules::collect(&item["cmds"], &mut cmds)?;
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
            rules,
        });
    }
    if selected.is_empty() {
        return Err(tr("没有适用于本机的文本、划词或正则指令。").into());
    }
    Ok(selected)
}

fn stable_id(name: &str, features: &[Feature]) -> String {
    // 不使用来源路径、可由作者指定的 id 或脚本内容。移动工程或修改脚本后保持同一标识。
    // 给旧插件补上划词/正则入口时保留原有 ID 和存储、固定项。
    let legacy = features.iter().any(Feature::has_text_command);
    let codes: BTreeSet<_> = features
        .iter()
        .filter(|f| !legacy || f.has_text_command())
        .map(|f| f.code.as_str())
        .collect();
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
    let data = checked_manifest(raw)?;
    let path = data["preload"]
        .as_str()
        .ok_or_else(|| tr("此 uTools 文本插件缺少 preload 脚本"))?;
    let entry = path.strip_prefix("./").unwrap_or(path);
    if entry.len() > 512
        || !entry.ends_with(".js")
        || entry.contains(['\\', ':', '\0'])
        || entry.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(tr("preload 必须是插件目录内的相对 .js 路径").into());
    }
    let (id, name, features) = metadata(&data)?;
    let description = label(&data["description"], 1024)
        .unwrap_or(&features[0].explain)
        .to_owned();
    Ok(Manifest {
        id,
        name,
        description,
        entry: entry.to_owned(),
        features,
    })
}

fn checked_manifest(raw: &str) -> Result<Value, String> {
    let data: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| trf!("plugin.json 格式错误：{}", e))?;
    if data.get("entry").is_some() {
        return Err(tr("请使用 uTools 的 preload 入口，不能同时声明 entry").into());
    }
    if !matches_platform(data.get("platform")) {
        return Err(tr("此 uTools 插件不支持当前系统").into());
    }
    Ok(data)
}

/// 只检查平台与文本功能。网页资源与入口路径由导入器另行验证。
pub fn web_metadata(raw: &str) -> Result<(String, String, Vec<Feature>), String> {
    metadata(&checked_manifest(raw)?)
}

/// 判断用户选择的目录或清单是否声明网页。仅按大小上限读取清单，不执行脚本。
pub fn has_web_entry(path: &Path) -> Result<bool, String> {
    use crate::package::{MAX_MANIFEST, check_file, read_file};
    let root = if path.is_dir() {
        path
    } else if path.file_name().is_some_and(|file| file == "plugin.json") {
        path.parent()
            .ok_or_else(|| tr("请选择插件目录或完整的 plugin.json 文件路径。"))?
    } else {
        return Err(tr("请选择 uTools 插件目录、plugin.json、.upx 或 .zip 文件。").into());
    };
    check_file(root, true)?;
    let raw = read_file(&root.join("plugin.json"), MAX_MANIFEST)?;
    Ok(checked_manifest(&raw)?["main"]
        .as_str()
        .is_some_and(|entry| !entry.trim().is_empty()))
}

fn metadata(data: &Value) -> Result<(String, String, Vec<Feature>), String> {
    let features = features(
        data["features"]
            .as_array()
            .ok_or_else(|| tr("缺少 uTools 功能清单 features"))?,
    )?;
    let first = features
        .iter()
        .find(|f| f.has_text_command())
        .unwrap_or(&features[0]);
    let name = label(&data["name"], 128)
        .or_else(|| label(&data["pluginName"], 128))
        .unwrap_or(&first.cmds[0])
        .to_owned();
    Ok((stable_id(&name, &features), name, features))
}

#[cfg(test)]
mod tests;
