//! 过滤安装器、维护工具和无效路径，归一化来自注册表与快捷方式的名称。

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

pub(super) fn ext_is(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
}

/// Load the shell link locally. Do not call Resolve, which can display dialogs or search the network.
pub(super) fn local_drive(path: &Path) -> bool {
    let Some(value) = path.to_str() else {
        return false;
    };
    let bytes = value.as_bytes();
    matches!(
        bytes,
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', _, ..]
    ) && !value[2..].contains([':', '\0', '"', '<', '>', '|', '*', '?'])
        && !path.components().any(|p| p == Component::ParentDir)
}

pub(super) fn registry_exe(value: &str) -> Option<PathBuf> {
    if value.contains(['\0', '\n', '\r']) {
        return None;
    }
    let trimmed = value.trim();
    let exe = if let Some(tail) = trimmed.strip_prefix('"') {
        tail.split_once('"')?.0
    } else {
        let end = trimmed
            .to_ascii_lowercase()
            .match_indices(".exe")
            .map(|(offset, _)| offset + 4)
            .find(|end| trimmed[*end..].starts_with([',', ' ', '\t']) || *end == trimmed.len())?;
        &trimmed[..end]
    };
    let path = PathBuf::from(exe.replace('/', "\\"));
    (local_drive(&path) && ext_is(&path, "exe")).then_some(path)
}

pub(super) fn launchable_exe(path: &Path) -> bool {
    local_drive(path) && ext_is(path, "exe") && !is_maintenance_tool(path) && path.is_file()
}

pub(super) fn is_maintenance_tool(path: &Path) -> bool {
    let normalized = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    [
        r"\package cache\",
        r"\windows\installer\",
        r"\difx\",
        r"\windowsapps\",
    ]
    .iter()
    .any(|s| normalized.contains(s))
        || [
            "unins",
            "maintenancetool",
            "dpinst",
            "msiexec",
            "vcredist",
            "crashreport",
            "crashhandler",
            "setup",
            "installer",
            "updater",
        ]
        .iter()
        .any(|s| stem.contains(s))
        || stem
            .split(|ch: char| !ch.is_alphabetic())
            .any(|word| word.ends_with("install") || word == "update")
}

pub(super) fn noisy_registry_name(value: &str) -> bool {
    let lower = value.to_lowercase();
    [
        "redistributable",
        "驱动程序包",
        "hotfix",
        "security update",
        "update for",
        "windows sdk",
        "application compatibility",
    ]
    .iter()
    .any(|s| lower.contains(s))
        || lower.split(|ch: char| !ch.is_alphanumeric()).any(|word| {
            word == "driver"
                || word.strip_prefix("kb").is_some_and(|suffix| {
                    suffix.len() >= 5 && suffix.bytes().all(|b| b.is_ascii_digit())
                })
        })
        || (lower.contains(".net")
            && ["runtime", "sdk", "hosting", "targeting"]
                .iter()
                .any(|s| lower.contains(s)))
}

pub(super) fn compact(value: &str) -> String {
    // Keep the product suffix in e.g. "Vendor (64-bit) Editor". Dropping
    // everything after '(' would hide all other products from that vendor.
    let mut lower = value.to_lowercase().replace("版本", " ");
    while let Some(left) = lower.find('(') {
        let Some(right) = lower[left..].find(')') else {
            break;
        };
        lower.replace_range(left..=left + right, " ");
    }
    lower
        .split_whitespace()
        .filter(|w| {
            let version = w
                .trim_start_matches('v')
                .split(['+', '-'])
                .next()
                .unwrap_or_default();
            !matches!(
                *w,
                "x64" | "x86" | "64bit" | "32bit" | "64-bit" | "32-bit" | "version"
            ) && !(version.contains('.')
                && version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        })
        .flat_map(str::chars)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

pub(super) fn install_location_exe(
    value: &str,
    name: &str,
    allowed: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let dir = Path::new(value.trim().trim_matches('"'));
    if !local_drive(dir) || dir.parent().is_none() {
        return None;
    }
    let name = compact(name);
    let folder = compact(dir.file_name()?.to_str()?);
    // A localized display name (e.g. 微信) may not contain the executable's
    // English name. A match with the install folder is another strong signal.
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .take(120)
        .map(|entry| entry.path())
        .filter(|path| ext_is(path, "exe"))
        .find(|path| {
            let exe = compact(&path.file_stem().unwrap_or_default().to_string_lossy());
            !exe.is_empty() && (exe == name || exe == folder) && allowed(path)
        })
}
