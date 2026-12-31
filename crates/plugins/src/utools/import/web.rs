//! 网页兼容层只接收静态文件。归档中的权限位、隐藏目录和管理标记一律不迁移。
use super::{Archive, check_file};
use rtools_i18n::tr;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use tempfile::TempDir;

const UNREADABLE: &str = "读取网页插件资源失败，请检查目录是否可访问";
const MAX_FILE: usize = 8 * 1024 * 1024;

fn asset(path: &str) -> bool {
    if path.split('/').any(|s| s.starts_with('.')) {
        return false;
    }
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "html"
                | "htm"
                | "css"
                | "js"
                | "mjs"
                | "json"
                | "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "avif"
                | "svg"
                | "ico"
                | "woff"
                | "woff2"
                | "ttf"
        )
    })
}

pub(super) fn unpack(mut archive: Archive, manifest: &str) -> Result<TempDir, String> {
    let staging = tempfile::Builder::new()
        .prefix("rtools-preview-")
        .tempdir()
        .map_err(|_| tr(UNREADABLE))?;
    let root = staging.path().canonicalize().map_err(|_| tr(UNREADABLE))?;
    super::write(&root.join("plugin.json"), manifest)?;
    for path in archive.names().into_iter().filter(|p| asset(p)) {
        if path == "plugin.json" {
            continue;
        }
        let bytes = archive.bytes(&path, MAX_FILE)?;
        let out = root.join(&path);
        let parent = out.parent().ok_or_else(|| tr(UNREADABLE))?;
        ensure_dir(&root, parent)?;
        File::create_new(out)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|_| tr(UNREADABLE))?;
    }
    Ok(staging)
}

fn ensure_dir(root: &Path, parent: &Path) -> Result<(), String> {
    let mut dir = root.to_owned();
    for part in parent.strip_prefix(root).map_err(|_| tr(UNREADABLE))? {
        dir.push(part);
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => check_file(&dir, true)?,
            Err(_) => return Err(tr(UNREADABLE).into()),
        }
    }
    Ok(())
}
