use super::Plugin;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_MANIFEST: usize = 128 * 1024;
const MAX_SCRIPT_BYTES: usize = 2 * 1024 * 1024;
const MAX_MODULES: usize = 64;

#[derive(Deserialize)]
struct Target {
    platform: String,
    runtime: String,
    arch: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    entry: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(rename = "nativeComponents", default)]
    native_components: Vec<serde_json::Value>,
    targets: Option<Vec<Target>>,
}

pub(crate) struct Bundle {
    pub id: String,
    pub name: String,
    pub entry: String,
    pub modules: BTreeMap<String, String>,
    pub clipboard: bool,
}

pub(super) fn check_file(path: &Path, directory: bool) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|e| format!("无法读取插件目录或文件：{e}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("插件不能引用重解析点".into());
        }
    }
    if metadata.is_symlink()
        || (directory && !metadata.is_dir())
        || (!directory && !metadata.is_file())
    {
        return Err("不支持链接或特殊文件".into());
    }
    Ok(())
}

fn read_file(path: &Path, limit: usize) -> Result<String, String> {
    check_file(path, false)?;
    let mut content = String::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_string(&mut content))
        .map_err(|e| format!("插件文件读取失败：{e}"))?;
    if content.len() > limit {
        return Err("插件文件超出大小限制".into());
    }
    Ok(content)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('.')
        && !value.ends_with('.')
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

fn compatible(target: &Target) -> bool {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        arch => arch,
    };
    let target_arch = target.arch.as_deref().unwrap_or("any");
    target.runtime == "electron"
        && target.platform == std::env::consts::OS
        && (target_arch == "any" || target_arch == arch)
}

fn inspect(dir: &Path) -> Result<(Manifest, PathBuf), String> {
    check_file(dir, true)?;
    let text = read_file(&dir.join("plugin.json"), MAX_MANIFEST)?;
    let manifest: Manifest = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("plugin.json 格式错误：{e}"))?;
    if !valid_id(&manifest.id) || manifest.name.trim().is_empty() || manifest.name.len() > 512 {
        return Err("插件名称或标识无效".into());
    }
    if !manifest.native_components.is_empty() {
        return Err("JS 兼容模式不加载原生插件组件".into());
    }
    if manifest
        .targets
        .as_ref()
        .is_some_and(|targets| !targets.iter().any(compatible))
    {
        return Err("该插件未声明支持当前平台".into());
    }
    let entry = manifest.entry.strip_prefix("./").unwrap_or(&manifest.entry);
    if entry.len() > 512
        || !entry.ends_with(".js")
        || entry.split('/').any(|p| !valid_id(p) || p.ends_with('.'))
    {
        return Err("插件入口必须是插件目录中的相对 .js 路径".into());
    }
    let mut entry_dir = dir.to_path_buf();
    let mut parts = entry.split('/').peekable();
    while let Some(part) = parts.next() {
        entry_dir.push(part);
        check_file(&entry_dir, parts.peek().is_some())?;
    }
    Ok((manifest, entry_dir))
}

pub(super) fn identity(dir: &Path) -> Result<String, String> {
    inspect(dir).map(|(manifest, _)| manifest.id)
}

pub(crate) fn discover(root: &Path) -> Vec<Plugin> {
    if check_file(root, true).is_err() {
        return Vec::new();
    }
    let mut plugins: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .take(512)
        .filter_map(|item| {
            let dir = item.path();
            let (manifest, _) = inspect(&dir).ok()?;
            Some(Plugin {
                id: manifest.id,
                name: manifest.name,
                dir,
                description: manifest.description.chars().take(1024).collect(),
            })
        })
        .collect();
    plugins.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    plugins
}

// The JS loader only sees this finite, in-memory snapshot. It has no file APIs,
// including for dynamic import(). Do not follow directory junctions or links.
pub(crate) fn load(dir: &Path) -> Result<Bundle, String> {
    let (manifest, entry) = inspect(dir)?;
    let root = entry.parent().ok_or("插件路径无效")?;
    let mut modules = BTreeMap::new();
    let mut stack = vec![(root.to_owned(), 0)];
    let mut budget = MAX_SCRIPT_BYTES;
    let mut scanned = 0usize;
    while let Some((current, depth)) = stack.pop() {
        let items = fs::read_dir(&current).map_err(|e| e.to_string())?;
        for item in items {
            scanned += 1;
            if scanned > 512 {
                return Err("插件目录条目过多".into());
            }
            let item = item.map_err(|e| e.to_string())?;
            let path = item.path();
            if item.file_type().map_err(|e| e.to_string())?.is_dir() {
                check_file(&path, true)?;
                if depth >= 5 {
                    return Err("插件目录嵌套过深".into());
                }
                stack.push((path, depth + 1));
            } else if path.extension().is_some_and(|ext| ext == "js") {
                if modules.len() >= MAX_MODULES {
                    return Err("插件脚本数量过多".into());
                }
                let name = path
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::to_str)
                    .ok_or("插件脚本路径无效")?
                    .replace('\\', "/");
                let script = read_file(&path, budget)?;
                budget -= script.len();
                modules.insert(name, script);
            }
        }
    }
    Ok(Bundle {
        id: manifest.id,
        name: manifest.name,
        entry: entry
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("缺少入口文件")?
            .into(),
        modules,
        clipboard: manifest.permissions.iter().any(|p| p == "clipboard"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(entry: &str) -> serde_json::Value {
        serde_json::json!({ "id": "example", "name": "Example", "entry": entry })
    }

    #[test]
    fn accepts_local_manifest_without_parsing_source_and_rejects_escaping_paths() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("example");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("index.js"), "not even valid script").unwrap();
        fs::write(root.path().join("index.js"), "outside").unwrap();
        let path = dir.join("plugin.json");
        fs::write(&path, manifest("./index.js").to_string()).unwrap();
        assert_eq!(discover(root.path()).len(), 1);
        for entry in [
            "../index.js",
            "..\\index.js",
            "/index.js",
            "file:///index.js",
            "C:/index.js",
        ] {
            fs::write(&path, manifest(entry).to_string()).unwrap();
            assert!(inspect(&dir).is_err(), "accepted {entry}");
        }
        let mut native = manifest("index.js");
        native["nativeComponents"] = serde_json::json!([{"path": "plugin.dll"}]);
        fs::write(&path, native.to_string()).unwrap();
        assert!(inspect(&dir).is_err());
    }

    #[test]
    fn caps_total_script_bytes_and_rejects_wrong_platform() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugin.json");
        fs::write(&path, manifest("index.js").to_string()).unwrap();
        fs::write(dir.path().join("index.js"), " ".repeat(MAX_SCRIPT_BYTES)).unwrap();
        fs::write(dir.path().join("extra.js"), "x").unwrap();
        assert!(load(dir.path()).is_err());
        let mut unsupported = manifest("index.js");
        unsupported["targets"] =
            serde_json::json!([{ "runtime":"electron", "platform":"unknown" }]);
        fs::write(path, unsupported.to_string()).unwrap();
        assert!(inspect(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_entry() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("plugin.json"),
            manifest("index.js").to_string(),
        )
        .unwrap();
        fs::write(dir.path().join("real.js"), "").unwrap();
        std::os::unix::fs::symlink("real.js", dir.path().join("index.js")).unwrap();
        assert!(inspect(dir.path()).is_err());
    }
}
