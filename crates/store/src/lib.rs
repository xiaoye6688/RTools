//! Local data for the native launcher. The old Electron profile is never opened for writing.

use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::HashSet,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

mod background;
mod legacy;
mod search;
pub use background::{Background, Backgrounds, Surface};
pub use search::SearchSources;

/// The launcher can show a subset; older entries are retained for the expanded view.
pub const MAX_RECENT: usize = 100;
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const STATE: &str = "state.json";
const LAST_GOOD: &str = "state.previous.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub title: String,
    pub done: bool,
}

/// 面板只持久化偏好。选区、译文和密钥都不进入本地状态或备份。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuperSettings {
    pub gesture: String,
    pub tools: Vec<String>,
    pub ffmpeg: bool,
    pub yt_dlp: bool,
    pub translator: Translator,
}

impl Default for SuperSettings {
    fn default() -> Self {
        Self {
            gesture: "middle".into(),
            ffmpeg: true,
            yt_dlp: true,
            tools: [
                "screenshot",
                "ocr",
                "color-picker",
                "clipboard",
                "calculator",
            ]
            .map(String::from)
            .into(),
            translator: Translator::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Translator {
    pub service: String,
    pub target: String,
    pub automatic: bool,
    /// 关闭自动翻译或选择“不再提示”后，短选文不再出现授权入口。
    pub hide_auto_prompt: bool,
    pub libre_url: String,
    pub custom_url: String,
    pub ai: std::collections::BTreeMap<String, AiProfile>,
    /// 仅保存已配置密钥的服务账号标识，凭据由系统保管。
    pub accounts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiProfile {
    pub endpoint: String,
    pub model: String,
    pub instruction: String,
}

impl Default for Translator {
    fn default() -> Self {
        Self {
            service: "google".into(),
            target: "smart".into(),
            automatic: false,
            hide_auto_prompt: false,
            libre_url: "http://127.0.0.1:5000/translate".into(),
            custom_url: String::new(),
            ai: Default::default(),
            accounts: Vec::new(),
        }
    }
}

/// 界面配色独立于明暗偏好。旧配置与未知名称安全回退到鸢尾紫。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorScheme {
    Terra,
    Mint,
    Slate,
    #[default]
    #[serde(other)]
    Iris,
}

impl ColorScheme {
    /// 设置页面和隔离自检使用相同的展示顺序。
    pub const ALL: [Self; 4] = [Self::Iris, Self::Terra, Self::Mint, Self::Slate];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub super_panel: SuperSettings,
    pub double_alt: bool,
    /// 空值使用平台默认组合键，双击手势可独立启用。自定义值使用 Ctrl+Alt+K 形式。
    pub search_hotkey: String,
    pub panel_hotkey: String,
    pub theme: String,
    pub color_scheme: ColorScheme,
    pub backgrounds: Backgrounds,
    /// 界面语言的 BCP 47 标签。system 每次启动都重新读取当前用户的显示语言。
    pub language: String,
    pub file_search: bool,
    pub search_sources: SearchSources,
    pub clipboard: bool,
    pub check_app_updates: bool,
    /// 用户明确跳过的应用版本，不影响后续版本的提醒。
    pub skipped_app_version: Option<String>,
    /// 暂停应用更新提醒的截止时间（Unix 秒），0 表示未暂停。
    pub app_update_snoozed_until: u64,
    pub plugin_auto_update: bool,
    /// 用户主动加入超级面板的文件插件。只保存目标标识，不保存选中的文件。
    pub file_plugins: Vec<String>,
    pub launch_at_login: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            super_panel: SuperSettings::default(),
            double_alt: false,
            search_hotkey: String::new(),
            panel_hotkey: String::new(),
            theme: "system".into(),
            color_scheme: ColorScheme::default(),
            backgrounds: Backgrounds::default(),
            language: "system".into(),
            file_search: true,
            search_sources: SearchSources::default(),
            clipboard: false,
            check_app_updates: true,
            skipped_app_version: None,
            app_update_snoozed_until: 0,
            plugin_auto_update: false,
            file_plugins: Vec::new(),
            launch_at_login: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub pins: Vec<Item>,
    pub recent: Vec<Item>,
    pub notes: Vec<Note>,
    pub todos: Vec<Todo>,
    pub settings: Settings,
}

/// Compare lexical paths without resolving symlinks or touching the disk.
/// Keep plugin IDs case-sensitive on every platform.
fn target_key(target: &str) -> Cow<'_, str> {
    if cfg!(windows) && target.starts_with("shell:") {
        return Cow::Owned(target.to_ascii_lowercase());
    }
    let path = Path::new(target);
    if !path.is_absolute() {
        return Cow::Borrowed(target);
    }
    let normalized = path.components().collect::<PathBuf>();
    let path = normalized.to_string_lossy();
    Cow::Owned(if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.into_owned()
    })
}

impl State {
    pub fn record(&mut self, item: Item) {
        if item.target.trim().is_empty() {
            return;
        }
        let key = target_key(&item.target);
        self.recent.retain(|other| target_key(&other.target) != key);
        self.recent.insert(0, item);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn is_pinned(&self, target: &str) -> bool {
        let key = target_key(target);
        self.pins.iter().any(|item| target_key(&item.target) == key)
    }

    pub fn toggle_pin(&mut self, item: Item) {
        let key = target_key(&item.target);
        let len = self.pins.len();
        self.pins.retain(|other| target_key(&other.target) != key);
        if self.pins.len() == len && !item.target.trim().is_empty() {
            self.pins.push(item);
        }
    }

    /// Both indices refer to positions in the complete, unfiltered grid.
    pub fn move_pin(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.pins.len() || to >= self.pins.len() {
            return false;
        }
        let pin = self.pins.remove(from);
        self.pins.insert(to, pin);
        true
    }

    fn normalize(&mut self) {
        self.settings.backgrounds.normalize();
        for items in [&mut self.pins, &mut self.recent] {
            let mut seen = HashSet::new();
            items.retain_mut(|item| {
                // 固定项和最近使用保存了当时的标题，只迁移旧默认名。
                if let Some(id) = item.target.strip_prefix(rtools_builtin::PREFIX)
                    && matches!(
                        (id, item.name.as_str()),
                        ("crypto-tool", "编码与摘要")
                            | ("json-format", "JSON 格式化")
                            | ("qr-code", "二维码生成" | "二维码")
                            | ("archive", "ZIP 压缩")
                            | ("color-picker", "屏幕取色与配色")
                            | ("todo", "待办清单")
                    )
                    && let Some(tool) = rtools_builtin::get(id)
                {
                    item.name = tool.name.into();
                }
                !item.target.trim().is_empty() && seen.insert(target_key(&item.target).into_owned())
            });
        }
        self.recent.truncate(MAX_RECENT);
        if !matches!(self.settings.theme.as_str(), "light" | "dark" | "system") {
            self.settings.theme = "system".into();
        }
    }
}

fn custom_dir() -> Option<PathBuf> {
    ["RTOOLS_DATA_DIR", "ZTOOLS_RUST_DATA_DIR"]
        .into_iter()
        .find_map(|key| env::var_os(key).filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

fn app_data_root() -> PathBuf {
    #[cfg(windows)]
    if let Some(root) = env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(root);
    }
    let home = env::home_dir().unwrap_or_else(env::temp_dir);
    #[cfg(windows)]
    return home.join("AppData/Roaming");
    #[cfg(target_os = "macos")]
    return home.join("Library/Application Support");
    #[cfg(not(any(windows, target_os = "macos")))]
    env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
}

// 保持已安装插件和用户数据的绝对路径。新用户使用 RTools，升级时不搬移文件。
fn profile_dir(root: &Path) -> PathBuf {
    let current = root.join("RTools");
    let preview = root.join("ZTools-Rust");
    if !current.exists() && preview.is_dir() {
        preview
    } else {
        current
    }
}

pub fn data_dir() -> PathBuf {
    custom_dir().unwrap_or_else(|| profile_dir(&app_data_root()))
}

pub fn load() -> State {
    match custom_dir() {
        Some(dir) => load_from(&dir, None),
        None => {
            let root = app_data_root();
            load_from(&profile_dir(&root), Some(&root.join("ZTools")))
        }
    }
}

pub fn save(state: &State) -> Result<(), String> {
    save_to(&data_dir(), state)
        .map_err(|err| rtools_i18n::trf!("保存 RTools 设置和数据失败：{}", err))
}

fn read_bounded(file: &Path) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    fs::File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "数据文件过大"));
    }
    Ok(buf)
}

fn load_from(dir: &Path, legacy_root: Option<&Path>) -> State {
    let path = dir.join(STATE);
    let previous = dir.join(LAST_GOOD);
    for file in [&path, &previous] {
        if let Ok(bytes) = read_bounded(file)
            && let Ok(mut state) = serde_json::from_slice::<State>(&bytes)
        {
            state.normalize();
            return state;
        }
    }

    // A damaged or temporarily inaccessible profile must not re-import deleted legacy items.
    if matches!(path.try_exists(), Ok(false))
        && matches!(previous.try_exists(), Ok(false))
        && let Some(root) = legacy_root.filter(|root| root.is_dir())
    {
        let state = legacy::import(root);
        if let Err(err) = save_to(dir, &state) {
            eprintln!("首次保存 RTools 数据失败：{err}");
        }
        return state;
    }
    State::default()
}

fn save_to(dir: &Path, state: &State) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(state)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            rtools_i18n::tr("数据超出容量上限，原文件已保留"),
        ));
    }
    fs::create_dir_all(dir)?;
    let target = dir.join(STATE);
    match read_bounded(&target) {
        Ok(old) if old == bytes => return Ok(()),
        Ok(old) if serde_json::from_slice::<State>(&old).is_ok() => {
            write_atomic(&dir.join(LAST_GOOD), &old)?;
        }
        Ok(old) => {
            // Preserve damaged bytes and keep the recovery snapshot intact before any replacement.
            let mut backup = tempfile::Builder::new()
                .prefix("state.corrupt.")
                .suffix(".json")
                .tempfile_in(dir)?;
            backup.write_all(&old)?;
            backup.as_file().sync_all()?;
            backup.keep().map_err(|err| err.error)?;
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    write_atomic(&target, &bytes)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other(rtools_i18n::tr("数据目录无效")))?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|err| err.error)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests;
