//! Native desktop integration. Only the UI thread calls show, resize and hide.

/// 快捷窗边框与系统裁剪共用逻辑像素，缩放由各平台处理。
pub const LAUNCHER_RADIUS: f32 = 11.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Toggle,
    SuperPanel,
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
    RightHold,
}

mod process;
pub use process::end_process;

mod wifi;
pub use wifi::{current_password, current_ssid, request_ssid};

mod selection;
pub use selection::{Selection, read_selection};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
