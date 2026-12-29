use crate::{Listing, Package, Runtime, registry};
use rtools_i18n::tr;
use std::{
    collections::{BTreeMap, HashSet},
    io::{Cursor, Read},
};
use zip::ZipArchive;

const MAX_EXPANDED: u64 = 16 * 1024 * 1024;
const MAX_SCRIPTS: u64 = 2 * 1024 * 1024;
const MAX_MANIFEST: u64 = 128 * 1024;

pub(crate) fn safe_component(part: &str) -> bool {
    if part.is_empty()
        || part.len() > 128
        || part.starts_with('.')
        || part.ends_with('.')
        || part.contains("..")
        || !part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return false;
    }
    // 即使加了扩展名，Windows 也会将这些名称视为设备。
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

pub(crate) fn safe_path(path: &str) -> bool {
    path.len() <= 512 && path.split('/').all(safe_component)
}

pub(super) fn unpack(
    bytes: &[u8],
    listing: &Listing,
    package: &Package,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| tr("无法解析 ZIP 插件包"))?;
    if zip.len() > 512
        || zip.has_duplicate_names()
        || zip
            .has_overlapping_entries()
            .map_err(|_| tr("ZIP 目录损坏"))?
    {
        return Err(tr("插件包条目过多、重复或重叠").into());
    }
    let mut names = HashSet::new();
    let mut files = BTreeMap::new();
    let (mut total, mut scripts, mut count) = (0, 0, 0);
    let base = package
        .entry
        .rsplit_once('/')
        .map_or("", |(dir, _)| &package.entry[..=dir.len()]);

    for i in 0..zip.len() {
        let file = zip
            .by_index(i)
            .map_err(|_| tr("插件包包含无效、加密或不支持的文件"))?;
        let mode = file.unix_mode().unwrap_or_default() & 0o170000;
        if file.encrypted() || file.is_symlink() || !matches!(mode, 0 | 0o040000 | 0o100000) {
            return Err(tr("插件包包含加密文件、链接或特殊文件").into());
        }
        let raw = file.name().map_err(|_| tr("插件包文件名编码无效"))?;
        let path = raw.strip_suffix('/').unwrap_or(&raw);
        if file.enclosed_name().is_none()
            || raw.as_bytes() != file.name_raw()
            || !safe_path(path)
            || !names.insert(path.to_ascii_lowercase())
        {
            return Err(tr("插件包路径不安全或存在同名文件").into());
        }
        let size = file.size();
        if size > MAX_EXPANDED - total {
            return Err(tr("插件包解压后超过 16 MiB").into());
        }
        total += size;
        if file.is_dir() {
            if size != 0 || !raw.ends_with('/') {
                return Err(tr("插件包目录条目无效").into());
            }
            continue;
        }
        let wasm = listing.runtime == Runtime::Wasm;
        if path == "plugin.json" {
            if size > MAX_MANIFEST || (wasm && size > 8192) {
                return Err(tr("插件清单超过大小限制").into());
            }
        } else if wasm {
            if path != "plugin.wasm" || size > MAX_SCRIPTS {
                return Err(tr("WASM 插件只允许清单和不超过 2 MiB 的 plugin.wasm").into());
            }
        } else if path.ends_with(".js") {
            let rel = path
                .strip_prefix(base)
                .ok_or_else(|| tr("脚本位于入口目录之外"))?;
            count += 1;
            scripts += size;
            if count > 64 || scripts > MAX_SCRIPTS || rel.matches('/').count() > 5 {
                return Err(tr("插件脚本超过 64 个文件、2 MiB 或 5 层目录限制").into());
            }
        } else {
            return Err(tr("RTools 插件包不能夹带无关文件").into());
        }
        let name = path.to_owned();
        let mut data = Vec::with_capacity(size as usize);
        file.take(size + 1)
            .read_to_end(&mut data)
            .map_err(|_| tr("插件包内容损坏"))?;
        let binary = wasm && name == "plugin.wasm";
        if data.len() as u64 != size
            || (!binary && (data.contains(&0) || std::str::from_utf8(&data).is_err()))
        {
            return Err(tr("插件文件长度或 UTF-8 编码不符合要求").into());
        }
        files.insert(name, data);
    }
    let manifest = files
        .get("plugin.json")
        .ok_or_else(|| tr("插件包根目录缺少 plugin.json"))?;
    registry::verify_manifest(manifest, listing, package)?;
    if listing.runtime == Runtime::Wasm
        && !files
            .get("plugin.wasm")
            .is_some_and(|m| m.starts_with(b"\0asm\x01\0\0\0"))
    {
        return Err(tr("WASM 文件头无效").into());
    }
    if files.get(&package.entry).is_none_or(Vec::is_empty) {
        return Err(tr("找不到插件入口脚本或脚本为空").into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests;
