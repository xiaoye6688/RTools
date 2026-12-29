use super::{Feature, check_script, parse};
use crate::package::{MAX_MANIFEST, MAX_SCRIPT_BYTES, check_entry, check_file, read_file};
use rtools_i18n::{tr, trf};
use std::{
    fmt,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

/// 用户即将导入的本地插件。清单和脚本保存在同一个只读快照，预览后不再读取来源。
#[derive(Clone)]
pub struct Import {
    pub id: String,
    pub name: String,
    pub features: Vec<Feature>,
    files: Arc<Snapshot>,
}

struct Snapshot {
    manifest: String,
    script: String,
}

impl fmt::Debug for Import {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Import")
            .field("id", &self.id)
            .field("features", &self.features.len())
            .finish_non_exhaustive()
    }
}

/// 读取插件目录或其中的 plugin.json。只允许一个自包含的脚本，预检不会执行代码。
pub fn preview(path: &Path) -> Result<Import, String> {
    let dir = if path.file_name().is_some_and(|n| n == "plugin.json") && !path.is_dir() {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    } else {
        path
    };
    check_file(dir, true)?;
    let manifest = read_file(&dir.join("plugin.json"), MAX_MANIFEST)?;
    let meta = parse(dir, &manifest)?;
    let entry = check_entry(dir, &meta.entry)?;
    let script = read_file(&entry, MAX_SCRIPT_BYTES)?;
    check_script(&script)?;
    Ok(Import {
        id: meta.id,
        name: meta.name,
        features: meta.features,
        files: Arc::new(Snapshot { manifest, script }),
    })
}

fn write(path: &Path, content: &str) -> Result<(), String> {
    File::create_new(path)
        .and_then(|mut file| {
            file.write_all(content.as_bytes())?;
            file.sync_all()
        })
        .map_err(|e| trf!("无法写入插件文件：{}", e))
}

fn absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(trf!("无法检查本地插件目录：{}", e)),
        Ok(_) => Err(tr("同名插件目录已存在，已保留原文件").into()),
    }
}

impl Import {
    /// 将已预览的清单和 preload 写入独立目录。拒绝覆盖已有目录，无需访问原始工程。
    pub fn install(&self, root: &Path) -> Result<PathBuf, String> {
        // 公开的预览字段仅用于显示，目标目录必须来自原始清单。
        let meta = parse(root, &self.files.manifest)?;
        if self.id != meta.id || self.name != meta.name || self.features != meta.features {
            return Err(tr("插件预览信息已变化，请重新选择").into());
        }
        fs::create_dir_all(root).map_err(|e| trf!("无法创建本地插件目录：{}", e))?;
        check_file(root, true)?;
        let physical_root = root.canonicalize().map_err(|e| e.to_string())?;
        let target = physical_root.join(&meta.id);
        absent(&target)?;
        // 暂存目录不在发现范围内。复制白名单内的两个文件，不迁移 HTML、依赖或托管标记。
        let stage = tempfile::Builder::new()
            .prefix(".rtools-import-")
            .tempdir_in(
                physical_root
                    .parent()
                    .ok_or_else(|| tr("请使用独立插件目录"))?,
            )
            .map_err(|e| trf!("无法暂存本地插件：{}", e))?;
        let out = stage.path().join(&meta.entry);
        fs::create_dir_all(out.parent().ok_or_else(|| tr("preload 路径无效"))?)
            .map_err(|e| e.to_string())?;
        write(&out, &self.files.script)?;
        write(&stage.path().join("plugin.json"), &self.files.manifest)?;
        check_entry(stage.path(), &meta.entry)?;
        absent(&target)?;
        fs::rename(stage.path(), &target).map_err(|e| trf!("导入插件失败：{}", e))?;
        let _ = stage.keep();
        // 返回与 discover(root) 一致的路径，避免 macOS /private 或 Windows 路径前缀差异。
        Ok(root.join(meta.id))
    }
}
