//! 每次显式打开才创建一个系统 WebView。窗口和浏览器上下文随工作进程退出。
#[cfg(any(windows, target_os = "macos"))]
pub(super) mod assets;
#[cfg(any(windows, target_os = "macos"))]
mod page;
#[cfg(any(windows, target_os = "macos"))]
pub(super) mod storage;
#[cfg(any(windows, target_os = "macos"))]
mod window;
#[cfg(any(windows, target_os = "macos"))]
mod worker;

use rtools_i18n::tr;
use serde_json::Value;
use std::path::Path;

/// 须在单实例锁、托盘和主窗口启动之前调用。网页进程拥有独立的主线程。
pub(crate) fn run_if_requested() -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    return worker::run_if_requested();
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

/// 仅从后台任务调用。返回值是网页请求主程序询问用户是否固定，并不授予固定权限。
pub(super) fn open(
    dir: &Path,
    entry: &str,
    title: &str,
    input: &Value,
    origins: &[String],
    size: (u32, u32),
) -> Result<bool, String> {
    // 工作进程只返回宿主错误文案。主进程按当前语言显示，不让子进程读取用户设置。
    #[cfg(any(windows, target_os = "macos"))]
    return worker::open(dir, entry, title, input, origins, size)
        .map_err(|error| tr(&error).to_owned());
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (dir, entry, title, input, origins, size);
        Err(tr("当前平台不支持自定义网页窗口").into())
    }
}
