//! RTools 的原生系统工具。取色和截图必须由用户明确触发，隐藏主窗口后在工作线程调用。
//! 本库不维护后台屏幕监听，不会在初始化、启动或读取自启状态时写入系统设置。
//!
//! 取色和截图互斥，操作完成后由调用方恢复窗口并决定是否写入剪贴板。
//! Windows 使用虚拟桌面的物理像素坐标，在冻结画面上点击取色或拖动框选，
//! 右键和 Esc 均可取消。macOS 通过系统取色器与系统截图工具完成选择。
//!
//! 登录启动只处理当前用户的 RTools 专属配置，启动参数为 `--background`。
//! 初次读取或同步设置时使用 [auto_start_status]，仅在用户主动切换时调用
//! [set_auto_start]。已被其他可执行文件占用的同名配置会被保留。

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as platform;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod unsupported;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
use unsupported as platform;

pub mod credentials;
mod frame;
pub use frame::ScreenFrame;
#[cfg(any(target_os = "macos", test))]
mod launch_agent;
mod save_dialog;
pub use save_dialog::{choose_screenshot_path, choose_settings_destination};
mod selected_files;
#[cfg(target_os = "macos")]
pub use platform::open_login_settings;
pub use platform::{auto_start_status, system_info};
pub use selected_files::{
    MAX_INPUT_BYTES, MAX_INPUT_FILES, choose_background_image, choose_plugin_files,
    choose_settings_file, open_selected_file, read_background_image, read_selected_file,
    selected_file_size,
};

use rtools_i18n::{tr, trf};
use std::{path::PathBuf, sync::Mutex};

static SCREEN_SESSION: Mutex<()> = Mutex::new(());
static FILE_DIALOG: Mutex<()> = Mutex::new(());

/// 当前用户的登录启动项。配置存在时仍可能被系统禁用或尚未得到确认。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutoStartStatus {
    Disabled,
    Enabled,
    RequiresApproval,
    Unconfirmed,
}

/// 兼容只关心是否已启用的调用方。需要展示错误或审批状态时请使用 auto_start_status。
pub fn auto_start_enabled() -> bool {
    matches!(auto_start_status(), Ok(AutoStartStatus::Enabled))
}

/// 只在用户主动操作时写入或移除本程序的启动项，并回读核验。
/// 失败或同名项被占用时返回错误。登记成功后仍以返回的系统授权状态为准。
pub fn set_auto_start(enabled: bool) -> Result<AutoStartStatus, String> {
    platform::write_auto_start(enabled)?;
    let status = auto_start_status()?;
    if (status != AutoStartStatus::Disabled) != enabled {
        return Err(tr("开机启动写入后校验失败").into());
    }
    Ok(status)
}

/// 从工作线程选择一个本地目录，取消返回 None。由调用方校验可访问性与范围。
pub fn choose_search_folder() -> Result<Option<PathBuf>, String> {
    let _dialog = FILE_DIALOG
        .try_lock()
        .map_err(|_| tr("文件选择窗口已打开，请先完成选择"))?;
    #[cfg(any(windows, target_os = "macos"))]
    return platform::choose_search_folder();
    #[cfg(not(any(windows, target_os = "macos")))]
    Err(tr("系统未能显示文件选择窗口").into())
}

/// 从工作线程调用原生文件选择器。只返回清单或本地安装包路径，不导入或执行插件。
/// 取消返回 Ok(None)。对话框已打开、系统调用失败或选择无效时返回错误。
pub fn choose_plugin_manifest() -> Result<Option<PathBuf>, String> {
    let _dialog = FILE_DIALOG
        .try_lock()
        .map_err(|_| tr("插件选择窗口已打开，请先完成选择"))?;
    selected_manifest(platform::choose_plugin_manifest()?)
}

fn is_plugin_source(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|name| name == "plugin.json")
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("upx") || ext.eq_ignore_ascii_case("zip"))
}

fn selected_manifest(path: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    if !path.is_absolute() || !is_plugin_source(&path) {
        return Err(tr("请选择 uTools 插件目录、plugin.json、.upx 或 .zip 文件。").into());
    }
    let meta = path
        .symlink_metadata()
        .map_err(|e| trf!("无法访问插件清单，{}", e))?;
    if !meta.is_file() {
        return Err(tr("请选择普通文件，不能是目录或链接。").into());
    }
    Ok(Some(path))
}

/// 同一时刻只显示一个屏幕选择器，防止嵌套截取或重复响应鼠标操作。
fn session<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _lock = SCREEN_SESSION
        .try_lock()
        .map_err(|_| tr("正在取色或截图，请先结束当前选择").to_string())?;
    f()
}

/// 返回 #RRGGBB。用户取消时返回错误，不覆盖剪贴板。
pub fn pick_color() -> Result<String, String> {
    session(platform::pick_color)
}

/// 返回 PNG 数据。Windows 截取整个虚拟桌面，macOS 截取主屏。
pub fn screenshot() -> Result<Vec<u8>, String> {
    session(|| platform::capture(false))
}

/// 等待用户拖动选区，返回选区的 PNG 数据。
pub fn screenshot_region() -> Result<Vec<u8>, String> {
    session(|| platform::capture(true))
}

/// 在工作线程按用户请求冻结一帧原图，供交互选区反复裁切，不修改剪贴板。
/// Windows 使用虚拟桌面，macOS 使用从 1 开始的屏幕序号。忙、无权限或超限时返回错误。
pub fn capture_frame(display: usize) -> Result<ScreenFrame, String> {
    session(|| platform::capture_frame(display))
}

fn logical_cores() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
}

#[cfg(any(windows, target_os = "macos", test))]
fn hex_color(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[cfg(any(windows, target_os = "macos", test))]
fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1_u64 << 30) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_and_invalid_manifest_names_do_not_start_an_import() {
        assert_eq!(selected_manifest(None), Ok(None));
        assert!(selected_manifest(Some("plugin.json".into())).is_err());
        let root = std::env::temp_dir();
        for name in ["package.json", "plugin.json.txt", "plugin.json.bak"] {
            assert!(selected_manifest(Some(root.join(name))).is_err());
        }
    }

    #[test]
    fn selection_only_returns_existing_regular_files_and_preserves_their_contents() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("中文 插件");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("plugin.json");
        assert!(selected_manifest(Some(path.clone())).is_err());
        std::fs::create_dir(&path).unwrap();
        assert!(selected_manifest(Some(path.clone())).is_err());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"not parsed by the dialog").unwrap();
        assert_eq!(
            selected_manifest(Some(path.clone())),
            Ok(Some(path.clone()))
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"not parsed by the dialog");
        for name in ["示例.UPX", "示例.zip"] {
            let package = folder.join(name);
            std::fs::write(&package, b"preview later").unwrap();
            assert_eq!(selected_manifest(Some(package.clone())), Ok(Some(package)));
        }
        #[cfg(unix)]
        {
            let link = dir.path().join("plugin.json");
            std::os::unix::fs::symlink(path, &link).unwrap();
            assert!(selected_manifest(Some(link)).is_err());
        }
    }

    #[test]
    fn display_values() {
        assert_eq!(hex_color([1, 170, 255]), "#01AAFF");
        assert_eq!(gib(1 << 30), "1.0 GiB");
    }

    #[test]
    fn selection_is_exclusive_and_unlocked_after_cancellation() {
        let denied = session(|| session(|| Ok(())));
        assert!(denied.is_err());
        assert_eq!(session(|| Ok(7)), Ok(7));
    }
}
