//! Native desktop integration. Only the UI thread calls show, resize and hide.

// 仅翻译操作失败的提示，平台返回的选文、路径、网络名称和凭据原样交还。
fn localize_error(reason: String) -> String {
    let message = rtools_i18n::tr(&reason);
    if message == reason {
        reason
    } else {
        message.to_owned()
    }
}

/// 快捷窗边框与系统裁剪共用逻辑像素，缩放由各平台处理。
pub const LAUNCHER_RADIUS: f32 = 11.0;

/// 交互式启动唤起已有的主窗口。登录启动只确保有一个后台实例。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaunchMode {
    Interactive,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Toggle,
    SuperPanel,
    #[cfg(windows)]
    PanelFrom(SelectionSource),
    /// 只收起产生该次外部点击的浮窗，避免过期通知关闭下一次会话。
    #[cfg(windows)]
    OutsidePanel(u64),
    PanelError(&'static str),
    Show,
    Main,
    Settings,
    Quit,
}

/// 鼠标手势可关闭。独立的面板快捷键仍可使用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTrigger {
    Off,
    Middle,
    MiddleHold,
    RightHold,
}

/// 超级面板的标题栏高度。定位和 UI 使用相同的逻辑尺寸。
pub const PANEL_HEADER_HEIGHT: u32 = 40;

/// 内容从光标处的标题栏向哪一侧展开。在本次打开期间保持不变。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PanelDirection {
    #[default]
    Down,
    Up,
}

#[cfg(any(windows, target_os = "macos", test))]
mod panel_placement;

mod hotkeys;
pub use hotkeys::{Hotkeys, KeyChord};

mod process;
pub use process::end_process;

mod wifi;
pub use wifi::{current_password, current_ssid, request_ssid};

mod selection;
#[cfg(windows)]
pub use selection::SelectionSource;
pub use selection::{Selection, read_selection};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
