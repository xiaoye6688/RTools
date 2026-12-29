//! RTools 的原生系统工具。取色和截图必须由用户明确触发，隐藏主窗口后在工作线程调用。
//! 本库不维护后台屏幕监听，不会在初始化、启动或读取自启状态时写入系统设置。
//!
//! 取色和截图互斥，操作完成后由调用方恢复窗口并决定是否写入剪贴板。
//! Windows 使用虚拟桌面的物理像素坐标，在冻结画面上点击取色或拖动框选，
//! 右键和 Esc 均可取消。macOS 通过系统取色器与系统截图工具完成选择。
//!
//! 登录启动只处理当前用户的 RTools 专属配置，启动参数为 `--background`。
//! 初次读取或同步设置时使用 [auto_start_enabled]，仅在用户主动切换时调用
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

pub use platform::{auto_start_enabled, set_auto_start, system_info};

use std::sync::Mutex;

static SCREEN_SESSION: Mutex<()> = Mutex::new(());

/// 同一时刻只显示一个屏幕选择器，防止嵌套截取或重复响应鼠标操作。
fn session<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _lock = SCREEN_SESSION
        .try_lock()
        .map_err(|_| "正在取色或截图，请先结束当前选择".to_string())?;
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
