//! 只读取普通文件。对相对路径及内容统一按字节长度分帧，再按路径排序计算摘要。
use super::{Files, MARKER, MODIFIED, RECORD, Receipt};
use crate::archive;
use rtools_i18n::{tr, trf};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{ErrorKind, Read, Write},
    path::Path,
};

pub(super) fn metadata(path: &Path) -> Result<Option<Metadata>, String> {
    let m = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(trf!("无法读取插件文件属性：{}", e)),
        Ok(m) => m,
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(tr("插件目录或文件不能是重解析点").into());
        }
    }
    if m.is_symlink() || !(m.is_file() || m.is_dir()) {
        return Err(tr("插件目录或文件不能是链接或特殊文件").into());
    }
    Ok(Some(m))
}

pub(super) fn directory(path: &Path) -> Result<bool, String> {
    match metadata(path)? {
        None => Ok(false),
        Some(m) if m.is_dir() => Ok(true),
        Some(_) => Err(tr("需要普通插件目录").into()),
    }
}

pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    File::create_new(path)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        })
        .map_err(|e| trf!("写入插件文件失败：{}", e))
}

pub(super) fn fingerprint(record: &Receipt, files: &Files) -> String {
    // 绑定来源、运行时、权限及版本，避免更改元数据后静默更新。
    let mut identity = record.clone();
    identity.digest.clear();
    let mut digest = Sha256::new();
    digest.update(identity.encode());
    for (path, data) in files {
        digest.update((path.len() as u64).to_le_bytes());
        digest.update(path.as_bytes());
        digest.update((data.len() as u64).to_le_bytes());
        digest.update(data);
    }
    format!("{:x}", digest.finalize())
}

fn children(path: &Path) -> Result<fs::ReadDir, String> {
    fs::read_dir(path).map_err(|e| trf!("无法读取插件目录：{}", e))
}

fn check_marker(path: &Path) -> Result<(), String> {
    for item in children(path)? {
        let entry = item.map_err(|_| tr(MODIFIED))?;
        let path = entry.path();
        match entry.file_name().to_str() {
            Some(RECORD) if metadata(&path)?.is_some_and(|m| m.is_file()) => (),
            Some("disabled") if directory(&path)? && children(&path)?.next().is_none() => (),
            _ => return Err(tr(MODIFIED).into()),
        }
    }
    Ok(())
}

pub(super) fn snapshot(dir: &Path) -> Result<Files, String> {
    let mut files = Files::new();
    let mut pending = vec![String::new()];
    let mut bytes_left = 2 * 1024 * 1024 + 128 * 1024;
    let mut entries = 0;
    while let Some(prefix) = pending.pop() {
        let mut found = false;
        for item in children(&dir.join(&prefix))? {
            let entry = item.map_err(|_| tr(MODIFIED))?;
            let path = entry.path();
            let name = entry.file_name().into_string().map_err(|_| tr(MODIFIED))?;
            if prefix.is_empty() && name == MARKER {
                check_marker(&path)?;
                continue;
            }
            let key = format!("{prefix}{name}");
            entries += 1;
            if entries > 512 || !archive::safe_path(&key) {
                return Err(tr(MODIFIED).into());
            }
            found = true;
            let m = metadata(&path)?.ok_or_else(|| tr(MODIFIED))?;
            if m.is_dir() {
                pending.push(format!("{key}/"));
                continue;
            }
            if m.len() > bytes_left || files.len() >= 65 {
                return Err(tr(MODIFIED).into());
            }
            let mut data = Vec::new();
            File::open(path)
                .and_then(|f| f.take(m.len() + 1).read_to_end(&mut data))
                .map_err(|_| tr(MODIFIED))?;
            if data.len() as u64 != m.len() {
                return Err(tr(MODIFIED).into());
            }
            bytes_left -= m.len();
            files.insert(key, data);
        }
        // 安装器不会创建空目录，因此出现新的空目录也应保留。
        if !found {
            return Err(tr(MODIFIED).into());
        }
    }
    if !files.contains_key("plugin.json") {
        return Err(tr(MODIFIED).into());
    }
    Ok(files)
}
