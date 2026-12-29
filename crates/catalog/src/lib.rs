//! Desktop application discovery, native icons and direct OS open/reveal operations.
//!
//! The host should run scans and icon reads off the UI thread. No shell command
//! line is assembled from targets. These calls are for trusted host actions,
//! not raw plugin requests; the host must authorize any plugin access first.

pub mod provenance;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub target: String,
}

impl App {
    #[cfg(any(windows, target_os = "macos"))]
    fn new(name: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            target: target.into(),
        }
    }
}

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as platform;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as platform;
#[cfg(not(any(windows, target_os = "macos")))]
mod other;
#[cfg(not(any(windows, target_os = "macos")))]
use other as platform;

/// 可启动程序，按名称排序。平台级系统工具另见 system_apps。
pub fn scan_apps() -> Vec<App> {
    let mut apps = platform::scan_apps();
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps
}

pub fn system_apps() -> Vec<App> {
    platform::system_apps()
}

/// 将旧版固定项中的 system-tool ID 解析为本机支持的系统工具。
pub fn legacy_system_app(id: &str) -> Option<App> {
    #[cfg(windows)]
    {
        platform::legacy_system_app(id)
    }
    #[cfg(not(windows))]
    {
        let _ = id;
        None
    }
}

/// 在专用图标线程中包裹整个工作循环，避免 Windows 反复装载 Shell 组件。
/// 单次查询可直接调用 `icon_png`。回调退出或发生 panic 后由 RAII 释放 COM。
pub fn with_icon_session<T>(worker: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    let _session = platform::Apartment::init();
    worker()
}

/// 原生图标的 PNG 文件数据。非法目标和读取失败均由调用方展示占位图。
pub fn icon_png(target: &str, size: u32) -> Option<Vec<u8>> {
    if target.is_empty() || target.contains('\0') {
        return None;
    }
    platform::icon_png(target, size.clamp(16, 256))
}

/// 按原始目标打开文件、目录或已安装程序，不解析命令行。
pub fn open(target: &str) -> Result<(), String> {
    if target.is_empty() || target.contains('\0') {
        return Err(rtools_i18n::tr("无效的启动目标").into());
    }
    platform::open(target)
}

/// 在文件管理器中选中目标。
pub fn reveal(target: &str) -> Result<(), String> {
    if target.is_empty() || target.contains('\0') {
        return Err(rtools_i18n::tr("无效的文件位置").into());
    }
    platform::reveal(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_truncated_targets_are_rejected_before_native_calls() {
        for invalid in ["", "\0", "shell:MyComputerFolder\0other"] {
            assert_eq!(icon_png(invalid, 32), None);
            assert!(open(invalid).is_err());
            assert!(reveal(invalid).is_err());
        }
    }

    #[test]
    fn unknown_legacy_id_is_not_a_launch_target() {
        assert_eq!(legacy_system_app("not_a_builtin"), None);
        assert_eq!(legacy_system_app("ms-settings:"), None);
    }
}
