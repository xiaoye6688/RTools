use crate::{Listing, Package, catalog};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Cursor, ErrorKind, Read, Write},
    path::{Path, PathBuf},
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
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| "无法解析 ZIP 插件包")?;
    if zip.len() > 512
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().map_err(|_| "ZIP 目录损坏")?
    {
        return Err("插件包条目过多、重复或重叠".into());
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
            .map_err(|_| "插件包包含无效、加密或不支持的文件")?;
        let mode = file.unix_mode().unwrap_or_default() & 0o170000;
        if file.encrypted() || file.is_symlink() || !matches!(mode, 0 | 0o040000 | 0o100000) {
            return Err("插件包包含加密文件、链接或特殊文件".into());
        }
        let raw = file.name().map_err(|_| "插件包文件名编码无效")?;
        let path = raw.strip_suffix('/').unwrap_or(&raw);
        if file.enclosed_name().is_none()
            || raw.as_bytes() != file.name_raw()
            || !safe_path(path)
            || !names.insert(path.to_ascii_lowercase())
        {
            return Err("插件包路径不安全或存在同名文件".into());
        }
        let size = file.size();
        if size > MAX_EXPANDED - total {
            return Err("插件包解压后超过 16 MiB".into());
        }
        total += size;
        if file.is_dir() {
            if size != 0 || !raw.ends_with('/') {
                return Err("插件包目录条目无效".into());
            }
            continue;
        }
        let wasm = listing.runtime == crate::Runtime::Wasm;
        if path == "plugin.json" {
            if size > MAX_MANIFEST || (wasm && size > 8192) {
                return Err("插件清单超过大小限制".into());
            }
        } else if wasm {
            if path != "plugin.wasm" || size > MAX_SCRIPTS {
                return Err("WASM 插件只允许清单和不超过 2 MiB 的 plugin.wasm".into());
            }
        } else if path.ends_with(".js") {
            let rel = path.strip_prefix(base).ok_or("脚本位于入口目录之外")?;
            count += 1;
            scripts += size;
            if count > 64 || scripts > MAX_SCRIPTS || rel.matches('/').count() > 5 {
                return Err("插件脚本超过 64 个文件、2 MiB 或 5 层目录限制".into());
            }
        } else if listing.source == crate::Source::RTools {
            return Err("RTools 插件包不能夹带无关文件".into());
        } else if (path.starts_with("src/") && (path.ends_with(".ts") || path.ends_with(".tsx")))
            || (path.starts_with("tests/") && path.ends_with(".mjs"))
            || (path.starts_with("tests/fixtures/") && path.ends_with(".swift"))
        {
            // 官方包可能附带 TypeScript 源码及测试，已计入大小上限，绝不解压或执行。
            continue;
        } else if matches!(
            path.rsplit('.').next(),
            Some(
                "png"
                    | "jpg"
                    | "jpeg"
                    | "webp"
                    | "svg"
                    | "gif"
                    | "ico"
                    | "txt"
                    | "md"
                    | "map"
                    | "json"
            )
        ) || matches!(path, "LICENSE" | "README")
        {
            // 兼容运行时不使用截图、图标或其他资源，绝不释放到磁盘。
            continue;
        } else {
            return Err("插件包包含原生组件或不支持的文件类型".into());
        }
        let name = path.to_owned();
        let mut data = Vec::with_capacity(size as usize);
        file.take(size + 1)
            .read_to_end(&mut data)
            .map_err(|_| "插件包内容损坏")?;
        let binary = wasm && name == "plugin.wasm";
        if data.len() as u64 != size
            || (!binary && (data.contains(&0) || std::str::from_utf8(&data).is_err()))
        {
            return Err("插件文件长度或 UTF-8 编码不符合要求".into());
        }
        files.insert(name, data);
    }
    let manifest = files
        .get("plugin.json")
        .ok_or("插件包根目录缺少 plugin.json")?;
    match listing.source {
        crate::Source::ZTools => catalog::verify_manifest(manifest, listing, package)?,
        crate::Source::RTools => crate::registry::verify_manifest(manifest, listing, package)?,
    }
    if listing.runtime == crate::Runtime::Wasm
        && !files
            .get("plugin.wasm")
            .is_some_and(|m| m.starts_with(b"\0asm\x01\0\0\0"))
    {
        return Err("WASM 文件头无效".into());
    }
    if files.get(&package.entry).is_none_or(Vec::is_empty) {
        return Err("找不到插件入口脚本或脚本为空".into());
    }
    Ok(files)
}

fn ensure_absent(target: &Path) -> Result<(), String> {
    match fs::symlink_metadata(target) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Ok(_) => Err("已存在同名插件，无法覆盖安装".into()),
        Err(e) => Err(format!("无法检查插件目录：{e}")),
    }
}

pub(crate) fn install(
    bytes: &[u8],
    listing: &Listing,
    package: &Package,
    root: &Path,
) -> Result<PathBuf, String> {
    // 所有下载、清单、权限、文件检查通过之后，才在磁盘上创建目录。
    let files = unpack(bytes, listing, package)?;
    fs::create_dir_all(root).map_err(|e| format!("无法创建插件目录：{e}"))?;
    let metadata = fs::symlink_metadata(root).map_err(|e| format!("无法检查插件目录：{e}"))?;
    if !metadata.is_dir() || metadata.is_symlink() {
        return Err("插件根目录必须是普通目录".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("插件根目录不能是重解析点".into());
        }
    }
    let root = root
        .canonicalize()
        .map_err(|e| format!("无法定位插件目录：{e}"))?;
    let target = root.join(&listing.id);
    ensure_absent(&target)?;

    // 隔离暂存目录，避免扫描器在写入过程中看到不完整插件。
    let stage = tempfile::Builder::new()
        .prefix(".rtools-install-")
        .tempdir_in(root.parent().ok_or("请使用独立的插件目录")?)
        .map_err(|e| format!("无法创建插件暂存目录：{e}"))?;
    for (path, data) in files {
        let out = stage.path().join(path);
        fs::create_dir_all(out.parent().ok_or("无效的插件子目录")?)
            .map_err(|e| format!("创建插件子目录失败：{e}"))?;
        File::create_new(out)
            .and_then(|mut f| f.write_all(&data))
            .map_err(|e| format!("写入插件失败：{e}"))?;
    }
    ensure_absent(&target)?;
    fs::rename(stage.path(), &target).map_err(|e| format!("安装插件失败：{e}"))?;
    let _ = stage.keep();
    Ok(target)
}
