mod archive;
mod asar;
pub(crate) mod modules;
#[cfg(test)]
mod tests;
mod web;

use super::{Feature, parse};
use crate::package::{MAX_MANIFEST, MAX_SCRIPT_BYTES, check_entry, check_file, read_file};
use archive::Archive;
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
    modules: std::collections::BTreeMap<String, String>,
}

impl fmt::Debug for Import {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Import")
            .field("id", &self.id)
            .field("features", &self.features.len())
            .finish_non_exhaustive()
    }
}

/// 读取目录、plugin.json 或未加密的 UPX / ZIP。仅保留清单和可达的模块，不执行代码。
pub fn preview(path: &Path) -> Result<Import, String> {
    if !path.is_dir() && archive::packaged(path) {
        let mut archive = Archive::open(path)?;
        let manifest = archive.manifest()?;
        return prepare(path, manifest, |name| modules::packed(&mut archive, name));
    }
    let dir = if path.file_name().is_some_and(|n| n == "plugin.json") && !path.is_dir() {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    } else {
        path
    };
    check_file(dir, true)?;
    let manifest = read_file(&dir.join("plugin.json"), MAX_MANIFEST)?;
    prepare(dir, manifest, |name| modules::local(dir, name))
}

fn prepare(
    dir: &Path,
    manifest: String,
    collect: impl FnOnce(&str) -> Result<modules::Graph, String>,
) -> Result<Import, String> {
    let meta = parse(dir, &manifest)?;
    let modules = collect(&meta.entry)?.files;
    Ok(Import {
        id: meta.id,
        name: meta.name,
        features: meta.features,
        files: Arc::new(Snapshot { manifest, modules }),
    })
}

/// 从同一个包快照分派到文本导入或网页兼容层，均不运行代码。
pub enum PackagePreview {
    Text(Import),
    /// 只包含清单和静态文件的临时目录。调用方仍须复核网页入口和能力。
    Web(tempfile::TempDir),
}

/// 读取未加密的 UPX 或 ZIP，遇到链接、歧义路径、无效清单或超出限制时返回错误。
/// 有 main 入口时写入新的隔离目录，该目录随 Web 结果的释放而删除。
pub fn preview_package(path: &Path) -> Result<PackagePreview, String> {
    let mut archive = Archive::open(path)?;
    let manifest = archive.manifest()?;
    let data = super::checked_manifest(&manifest)?;
    if let Some(main) = data.get("main").filter(|v| !v.is_null()) {
        let entry = main
            .as_str()
            .ok_or_else(|| tr("网页插件入口必须是插件目录内的 HTML 文件"))?;
        if !entry.trim().is_empty() {
            return web::unpack(archive, &manifest).map(PackagePreview::Web);
        }
    }
    prepare(path, manifest, |name| modules::packed(&mut archive, name)).map(PackagePreview::Text)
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
        // 只写入预览时实际引用的模块，不遍历源目录，不迁移托管标记。
        let stage = tempfile::Builder::new()
            .prefix(".rtools-import-")
            .tempdir_in(
                physical_root
                    .parent()
                    .ok_or_else(|| tr("请使用独立插件目录"))?,
            )
            .map_err(|e| trf!("无法暂存本地插件：{}", e))?;
        for (name, contents) in &self.files.modules {
            if name == "plugin.json" {
                continue;
            }
            let out = stage.path().join(name);
            fs::create_dir_all(out.parent().ok_or_else(|| tr("preload 路径无效"))?)
                .map_err(|e| e.to_string())?;
            write(&out, contents)?;
        }
        write(&stage.path().join("plugin.json"), &self.files.manifest)?;
        check_entry(stage.path(), &meta.entry)?;
        absent(&target)?;
        fs::rename(stage.path(), &target).map_err(|e| trf!("导入插件失败：{}", e))?;
        let _ = stage.keep();
        // 返回与 discover(root) 一致的路径，避免 macOS /private 或 Windows 路径前缀差异。
        Ok(root.join(meta.id))
    }
}
