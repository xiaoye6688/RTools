use crate::{
    DOWNLOAD_LIMIT, Listing, Package,
    archive::{safe_component as slug, safe_path},
};
use serde_json::Value;
use std::collections::HashMap;

const PACKAGE_BASE: &str = "https://cdn.ztools.cn/plugins-v2/";

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Listing>, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|_| "插件市场目录不是有效的 JSON")?;
    let rows = json
        .as_array()
        .or_else(|| json["plugins"].as_array())
        .or_else(|| json["list"].as_array())
        .filter(|items| items.len() <= 4096)
        .ok_or("插件市场目录格式不受支持或条目过多")?;

    // 撤回记录与在售记录冲突时，两者均不可用。Windows 文件名不区分大小写。
    let mut counts = HashMap::new();
    for row in rows {
        // 同一行两个标识不一致时，任一标识都不能被另一行用来绕过撤回。
        let primary = row["id"].as_str();
        let alias = row["pluginId"].as_str().filter(|v| Some(*v) != primary);
        for id in primary.into_iter().chain(alias).filter(|s| slug(s)) {
            *counts.entry(id.to_ascii_lowercase()).or_insert(0usize) += 1;
        }
    }
    let mut result = Vec::new();
    for row in rows {
        let Some(id) = id(row) else { continue };
        if counts[&id.to_ascii_lowercase()] != 1 || !published(row) {
            continue;
        }
        let (Some(name), Some(version)) = (row["name"].as_str(), row["version"].as_str()) else {
            continue;
        };
        if !valid_label(name) || !slug(version) {
            continue;
        }
        let permissions = permissions(row);
        let package = permissions
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|p| package(row, p, id, version));
        result.push(Listing {
            source: crate::Source::ZTools,
            runtime: crate::Runtime::Js,
            category: String::new(),
            changelog: String::new(),
            featured: false,
            id: id.to_owned(),
            name: name.to_owned(),
            description: row["description"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(1024)
                .collect(),
            version: version.to_owned(),
            author: row["author"]
                .as_str()
                .filter(|s| valid_label(s))
                .unwrap_or_default()
                .to_owned(),
            permissions: permissions.unwrap_or_default(),
            package,
        });
    }
    Ok(result)
}

fn id(row: &Value) -> Option<&str> {
    let id = row.get("id").or_else(|| row.get("pluginId"))?.as_str()?;
    if row.get("pluginId").is_some_and(|v| v != id) || !slug(id) {
        return None;
    }
    Some(id)
}

fn valid_label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}

fn published(row: &Value) -> bool {
    ["draft", "revoked"]
        .iter()
        .all(|&field| row.get(field).is_none_or(|v| v == false))
}

fn package(row: &Value, perms: &[String], id: &str, version: &str) -> Result<Package, String> {
    let entry = check_contract(row, perms)?;
    let url = row["downloadUrl"].as_str().unwrap_or_default();
    let Some((owner, file)) = url
        .strip_prefix(PACKAGE_BASE)
        .and_then(|s| s.split_once('/'))
    else {
        return Err("插件包不在官方 HTTPS 下载源".into());
    };
    if !slug(owner) || file != format!("{id}/{id}-{version}.zip") {
        return Err("插件下载地址与目录信息不符".into());
    }
    let size = row
        .get("size")
        .or_else(|| row.get("file_size"))
        .and_then(Value::as_u64)
        .filter(|n| (1..=DOWNLOAD_LIMIT).contains(n))
        .ok_or("插件包大小无效或超过 8 MiB")?;
    if row.get("file_size").is_some_and(|v| v != size) {
        return Err("目录中的插件包大小不一致".into());
    }
    let hash = row
        .get("sha256")
        .or_else(|| row.get("checksum"))
        .and_then(Value::as_str)
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("缺少有效的 SHA-256 摘要")?;
    if row
        .get("checksum")
        .is_some_and(|v| !v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(hash)))
    {
        return Err("目录中的 SHA-256 摘要不一致".into());
    }
    Ok(Package {
        bundled: false,
        url: url.to_owned(),
        size,
        sha256: hash.to_ascii_lowercase(),
        entry: entry.to_owned(),
    })
}

fn permissions(row: &Value) -> Result<Vec<String>, String> {
    let Some(raw) = row.get("permissions") else {
        return Ok(vec![]);
    };
    let error = "插件权限声明无效";
    let items = raw.as_array().filter(|p| p.len() <= 64).ok_or(error)?;
    let mut result = Vec::new();
    for item in items {
        let name = item.as_str().filter(|s| valid_label(s)).ok_or(error)?;
        if result.iter().any(|n| n == name) {
            return Err(error.into());
        }
        result.push(name.to_owned());
    }
    Ok(result)
}

// 沿用原应用的清单版本上限。它用于筛除过新的包，不保证整个 SDK 都有实现。
fn requirements(row: &Value) -> Result<(), String> {
    if row.get("requireAdmin").is_some_and(|v| v != false) {
        return Err("兼容模式不支持管理员权限".into());
    }
    for key in ["nativeComponents", "commonLibs", "dllloader"] {
        if row
            .get(key)
            .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        {
            return Err("兼容模式不支持原生组件".into());
        }
    }
    if !row["requiredCapabilities"].is_null()
        && !row["requiredCapabilities"]
            .as_array()
            .is_some_and(Vec::is_empty)
    {
        return Err("该插件要求额外的宿主能力".into());
    }
    for (key, limit) in [
        ("minAppVersion", [1, 3, 3, 4]),
        ("minZToolsVersion", [2, 0, 0, 0]),
    ] {
        if let Some(raw) = row.get(key) {
            let mut parts = [0_u32; 4];
            let Some(version) = raw.as_str() else {
                return Err("插件版本要求无效".into());
            };
            for (index, part) in version.split('.').enumerate() {
                *parts.get_mut(index).ok_or("插件版本要求无效")? =
                    part.parse().map_err(|_| "插件版本要求无效")?;
            }
            if parts > limit {
                return Err("该插件要求更高的宿主版本".into());
            }
        }
    }
    Ok(())
}

fn check_contract<'a>(row: &'a Value, allowed: &[String]) -> Result<&'a str, String> {
    requirements(row)?;
    if allowed.iter().any(|p| p != "clipboard") {
        return Err("仅支持无权限或只声明剪贴板权限的插件".into());
    }
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    };
    if let Some(platforms) = row.get("platforms")
        && !platforms
            .as_array()
            .is_some_and(|p| p.iter().any(|v| v == os))
    {
        return Err("当前系统不在插件支持范围内".into());
    }
    if let Some(raw) = row.get("targets") {
        let targets = raw.as_array().ok_or("插件平台声明无效")?;
        let mut found = false;
        for target in targets {
            if target["platform"] == os
                && target["runtime"] == "electron"
                && target.get("arch").is_none_or(|v| v == "any" || v == arch)
            {
                requirements(target)?;
                if target.get("permissions").is_some() && permissions(target)? != allowed {
                    return Err("目标平台的权限与插件声明不一致".into());
                }
                found = true;
            }
        }
        if !found {
            return Err("没有符合当前系统和处理器的声明式插件版本".into());
        }
    }
    row["entry"]
        .as_str()
        .map(|s| s.strip_prefix("./").unwrap_or(s))
        .filter(|s| s.ends_with(".js") && safe_path(s))
        .ok_or_else(|| "兼容模式只支持声明式 JavaScript 入口".into())
}

pub(crate) fn verify_manifest(
    bytes: &[u8],
    listing: &Listing,
    package: &Package,
) -> Result<(), String> {
    let row: Value = serde_json::from_slice(bytes).map_err(|_| "plugin.json 格式错误")?;
    let perms = permissions(&row)?;
    let entry = check_contract(&row, &perms)?;
    if !published(&row)
        || id(&row) != Some(listing.id.as_str())
        || row["id"] != listing.id
        || row["version"] != listing.version
        || row["name"] != listing.name
        || entry != package.entry
        || perms != listing.permissions
    {
        return Err("包内清单与已确认的目录信息或权限不一致".into());
    }
    Ok(())
}
