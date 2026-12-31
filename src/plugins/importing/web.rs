//! uTools 网页只转换为无额外权限的本地 WebView，安装与运行分开。
#[cfg(any(windows, target_os = "macos"))]
mod document;
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;

use rtools_i18n::tr;
use rtools_plugins::utools::Feature;
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[cfg(any(windows, target_os = "macos"))]
use {
    crate::plugins::webview::assets::{self, Assets},
    rtools_i18n::trf,
    rtools_plugins::utools,
    serde_json::{Value, json},
    std::{collections::HashMap, fs, io::Write, sync::Arc},
};

#[derive(Clone)]
pub(crate) struct WebImport {
    pub(in crate::plugins) id: String,
    pub(in crate::plugins) name: String,
    pub(in crate::plugins) features: Vec<Feature>,
    #[cfg(any(windows, target_os = "macos"))]
    snapshot: Arc<Snapshot>,
}

#[cfg(any(windows, target_os = "macos"))]
struct Snapshot {
    raw: String,
    entry: String,
    files: HashMap<String, Vec<u8>>,
}

impl fmt::Debug for WebImport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebImport")
            .field("features", &self.features.len())
            .finish_non_exhaustive()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(in crate::plugins) fn preview(_: &Path) -> Result<WebImport, String> {
    Err(tr("当前平台不支持自定义网页窗口").into())
}

#[cfg(not(any(windows, target_os = "macos")))]
impl WebImport {
    pub(in crate::plugins) fn install(&self, _: &Path) -> Result<PathBuf, String> {
        Err(tr("当前平台不支持自定义网页窗口").into())
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn localized(error: String) -> String {
    tr(&error).to_owned()
}

#[cfg(any(windows, target_os = "macos"))]
pub(in crate::plugins) fn preview(path: &Path) -> Result<WebImport, String> {
    if !path.is_absolute() {
        return Err(tr("请选择插件目录或完整的 plugin.json 文件路径。").into());
    }
    let root = if path.file_name().is_some_and(|n| n == "plugin.json") && !path.is_dir() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let root = assets::directory(root).map_err(localized)?;
    let raw = assets::manifest(&root).map_err(localized)?;
    let (id, name, features) = utools::web_metadata(&raw)?;
    let data: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| trf!("plugin.json 格式错误：{}", e))?;
    let entry = document::local_path(&data["main"])?;
    let mut files = Assets::for_import(&root, entry).map_err(localized)?;
    document::adapt(&mut files, entry, &data, &features)?;
    let mut commands = Vec::new();
    for cmd in features.iter().flat_map(|f| &f.cmds) {
        if !commands.contains(&cmd) {
            commands.push(cmd);
        }
        if commands.len() > 32 {
            return Err(tr("插件命令无效").into());
        }
    }
    // 从零生成清单，绝不转抄外部清单中的权限、工具路径或网络白名单。
    let manifest = json!({
        "id": id,
        "name": name,
        "description": features.first().map(|f| f.explain.as_str()).unwrap_or_default(),
        "entry": entry,
        "type": "webview",
        "commands": commands,
        "permissions": [],
    });
    files.insert("plugin.json".to_owned(), manifest.to_string().into_bytes());
    Ok(WebImport {
        id,
        name,
        features,
        snapshot: Arc::new(Snapshot {
            raw,
            entry: entry.to_owned(),
            files,
        }),
    })
}

#[cfg(any(windows, target_os = "macos"))]
fn require_absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(trf!("无法检查本地插件目录：{}", e)),
        Ok(_) => Err(tr("同名插件目录已存在，已保留原文件").into()),
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl WebImport {
    pub(in crate::plugins) fn install(&self, root: &Path) -> Result<PathBuf, String> {
        // 仅使用预览快照。安装路径和清单均以快照为准，外部展示字段不得改写它们。
        let (id, name, features) = utools::web_metadata(&self.snapshot.raw)?;
        if id != self.id || name != self.name || features != self.features {
            return Err(tr("插件预览信息已变化，请重新选择").into());
        }
        let failed = |e| trf!("导入插件失败：{}", e);
        fs::create_dir_all(root).map_err(failed)?;
        let base = assets::directory(root).map_err(localized)?;
        let target = base.join(&id);
        require_absent(&target)?;
        let parent = base.parent().ok_or_else(|| tr("请使用独立插件目录"))?;
        let stage = tempfile::Builder::new()
            .prefix(".rtools-web-import-")
            .tempdir_in(parent)
            .map_err(failed)?;
        for (key, bytes) in &self.snapshot.files {
            let output = stage.path().join(key);
            fs::create_dir_all(output.parent().ok_or_else(|| tr("preload 路径无效"))?)
                .map_err(failed)?;
            fs::File::create_new(output)
                .and_then(|mut f| f.write_all(bytes))
                .map_err(failed)?;
        }
        crate::plugins::webview::storage::initialize(stage.path()).map_err(localized)?;
        // 将转换后的入口与额外桥接脚本一起纳入运行期文件数量和容量限制。
        Assets::load(stage.path(), &self.snapshot.entry).map_err(localized)?;
        require_absent(&target)?;
        fs::rename(stage.path(), target).map_err(failed)?;
        let _ = stage.keep();
        Ok(root.join(id))
    }
}
