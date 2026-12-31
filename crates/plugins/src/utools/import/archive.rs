//! 只对内存中的有界包建立索引。用户确认前的源文件变化不影响快照。
use super::{MAX_MANIFEST, asar, check_file};
use rtools_i18n::{tr, trf};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Cursor, Read},
    path::Path,
};
use zip::ZipArchive;

pub(super) const MAX_TOTAL: usize = 32 * 1024 * 1024;
const MAX_ITEMS: usize = 1024;
const BAD_PATH: &str = "插件包路径不安全或存在同名文件";
pub(super) const DAMAGED: &str = "插件包内容损坏";
pub(super) const UNSUPPORTED: &str = "仅支持未加密的 UPX 或 ZIP 插件包";

pub(super) fn packaged(path: &Path) -> bool {
    path.extension().is_some_and(|suffix| {
        ["zip", "upx", "upxs"]
            .iter()
            .any(|s| suffix.eq_ignore_ascii_case(s))
    })
}

// 除目录穿越、绝对路径和备用数据流外，还要排除 Windows 设备名及尾部别名。
pub(super) fn valid_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains([':', '/', '\\', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    let number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !number.is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
}

#[derive(Default)]
pub(super) struct Index {
    // None 为显式目录，文件记录 ZIP 条目编号或 ASAR 字节位置及长度。
    entries: BTreeMap<String, Option<(usize, usize)>>,
    total: usize,
}

impl Index {
    pub(super) fn insert(
        &mut self,
        path: &str,
        file: Option<(usize, usize)>,
    ) -> Result<(), String> {
        if self.entries.len() >= MAX_ITEMS {
            return Err(tr("插件目录条目过多").into());
        }
        if path.len() > 1024
            || path.split('/').count() > 10
            || !path.split('/').all(valid_name)
            || self.entries.insert(path.to_owned(), file).is_some()
        {
            return Err(tr(BAD_PATH).into());
        }
        if let Some((_, len)) = file {
            if len > MAX_TOTAL - self.total {
                return Err(tr("插件包解压后超过 32 MiB").into());
            }
            self.total += len;
        }
        Ok(())
    }

    fn files(self, zip: bool) -> Result<BTreeMap<String, (usize, usize)>, String> {
        let mut names = BTreeMap::new();
        let mut root = None;
        for (name, file) in &self.entries {
            // 同时检查隐式父目录。拒绝 A/x + a/y、文件兼作目录等跨平台歧义。
            for end in name.match_indices('/').map(|(i, _)| i).chain([name.len()]) {
                let key = &name[..end];
                let current = (key, end == name.len() && file.is_some());
                if names
                    .insert(key.to_lowercase(), current)
                    .is_some_and(|old| old != current)
                {
                    return Err(tr(BAD_PATH).into());
                }
            }
            if file.is_some() && (name == "plugin.json" || name.ends_with("/plugin.json")) {
                let prefix = &name[..name.len() - "plugin.json".len()];
                if root.replace(prefix).is_some() {
                    return Err(tr(BAD_PATH).into());
                }
            }
        }
        let root = root.ok_or_else(|| tr("插件包根目录缺少 plugin.json"))?;
        let mut files = BTreeMap::new();
        for (name, &file) in &self.entries {
            // 压缩工具可能显式列出多层父目录；其他并列目录和文件仍不属于此插件。
            if file.is_none() && root.strip_prefix(name).is_some_and(|s| s.starts_with('/')) {
                continue;
            }
            if zip && finder_metadata(name, file.is_some(), root, &names)? {
                continue;
            }
            let path = name.strip_prefix(root).ok_or_else(|| tr(BAD_PATH))?;
            if let Some(location) = file {
                files.insert(path.to_owned(), location);
            }
        }
        Ok(files)
    }
}

// Finder 会把 AppleDouble 元数据放在 ZIP 顶层的 __MACOSX/ 下。只忽略原件存在的
// 配套条目；它们和普通条目一样先做路径、重名、数量和大小检查，绝不作为插件资源。
fn finder_metadata(
    name: &str,
    file: bool,
    root: &str,
    names: &BTreeMap<String, (&str, bool)>,
) -> Result<bool, String> {
    if name == "__MACOSX" && !file {
        return Ok(true);
    }
    let Some(entry) = name.strip_prefix("__MACOSX/") else {
        return Ok(file
            && name.strip_suffix(".DS_Store").is_some_and(|parent| {
                (parent.is_empty() || parent.ends_with('/'))
                    && (root.starts_with(parent) || parent.starts_with(root))
            }));
    };
    let paired = if file {
        let base = entry.rfind('/').map_or(0, |i| i + 1);
        let leaf = entry[base..]
            .strip_prefix("._")
            .ok_or_else(|| tr(BAD_PATH))?;
        let target = format!("{}{leaf}", &entry[..base]);
        names
            .get(&target.to_lowercase())
            .is_some_and(|&(path, _)| path == target)
    } else {
        names.get(&entry.to_lowercase()) == Some(&(entry, false))
    };
    paired.then_some(true).ok_or_else(|| tr(BAD_PATH).into())
}

enum Source {
    Zip(ZipArchive<Cursor<Vec<u8>>>),
    Asar(Vec<u8>),
}

pub(super) struct Archive {
    source: Source,
    files: BTreeMap<String, (usize, usize)>,
}

impl Archive {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        check_file(path, false)?;
        let upx = path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("upx"));
        if !upx
            && !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
        {
            return Err(tr(UNSUPPORTED).into());
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(MAX_TOTAL as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| trf!("插件文件读取失败：{}", e))?;
        if bytes.len() > MAX_TOTAL {
            return Err(tr("插件文件超出大小限制").into());
        }
        let mut index = Index::default();
        let source = if bytes.starts_with(b"PK\x03\x04") {
            read_zip(bytes, &mut index)?
        } else if upx {
            Source::Asar(asar::read(bytes, &mut index)?)
        } else {
            return Err(tr(UNSUPPORTED).into());
        };
        let files = index.files(matches!(source, Source::Zip(_)))?;
        Ok(Self { source, files })
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    pub(super) fn contains(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }

    pub(super) fn manifest(&mut self) -> Result<String, String> {
        self.text("plugin.json", MAX_MANIFEST)
    }

    pub(super) fn text(&mut self, name: &str, limit: usize) -> Result<String, String> {
        String::from_utf8(self.bytes(name, limit)?)
            .map_err(|_| tr("插件文件长度或 UTF-8 编码不符合要求").into())
    }

    pub(super) fn bytes(&mut self, name: &str, limit: usize) -> Result<Vec<u8>, String> {
        let &(offset, size) = self
            .files
            .get(name)
            .ok_or_else(|| tr("找不到插件入口脚本或脚本为空"))?;
        if size > limit {
            return Err(tr("插件文件超出大小限制").into());
        }
        match &mut self.source {
            Source::Asar(bytes) => Ok(bytes[offset..offset + size].to_vec()),
            Source::Zip(zip) => {
                let mut data = Vec::with_capacity(size);
                zip.by_index(offset)
                    .map_err(|_| tr(DAMAGED))?
                    .take(size as u64 + 1)
                    .read_to_end(&mut data)
                    .map_err(|_| tr(DAMAGED))?;
                if data.len() != size {
                    return Err(tr(DAMAGED).into());
                }
                Ok(data)
            }
        }
    }
}

fn read_zip(bytes: Vec<u8>, index: &mut Index) -> Result<Source, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| tr("无法解析 ZIP 插件包"))?;
    if zip.len() > MAX_ITEMS
        || zip.offset() != 0
        || zip.has_duplicate_names()
        || zip
            .has_overlapping_entries()
            .map_err(|_| tr("ZIP 目录损坏"))?
    {
        return Err(tr("插件包条目过多、重复或重叠").into());
    }
    for i in 0..zip.len() {
        let file = zip.by_index_data(i).map_err(|_| tr(DAMAGED))?;
        let mode = file.unix_mode().unwrap_or_default() & 0o170000;
        if file.encrypted() || file.is_symlink() || !matches!(mode, 0 | 0o040000 | 0o100000) {
            return Err(tr("插件包包含加密文件、链接或特殊文件").into());
        }
        let name = file.name().map_err(|_| tr("插件包文件名编码无效"))?;
        if name.as_bytes() != file.name_raw() || file.enclosed_name().is_none() {
            return Err(tr(BAD_PATH).into());
        }
        if let Some(dir) = name.strip_suffix('/') {
            if file.size() != 0 || mode == 0o100000 {
                return Err(tr("插件包目录条目无效").into());
            }
            index.insert(dir, None)?;
        } else {
            if mode == 0o040000 {
                return Err(tr("插件包目录条目无效").into());
            }
            index.insert(
                &name,
                Some((i, usize::try_from(file.size()).map_err(|_| tr(DAMAGED))?)),
            )?;
        }
    }
    Ok(Source::Zip(zip))
}

#[cfg(test)]
mod tests;
