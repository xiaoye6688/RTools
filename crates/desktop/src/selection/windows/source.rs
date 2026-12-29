//! 手势确认时记录前台身份，跨线程只传标识，不传窗口所有权、COM 对象或选文。
use super::{Foreground, Selection, read_from};
#[cfg(test)]
mod tests;
use crate::selection::read_with_timeout;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SelectionSource {
    window: usize,
    focus: usize,
    process: u32,
}

impl std::fmt::Debug for SelectionSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SelectionSource(…)")
    }
}

impl SelectionSource {
    pub(crate) fn capture() -> Option<Self> {
        Foreground::capture().map(Self::from)
    }

    /// 托盘菜单临时接管了前台。只在菜单仍为前台时归还给原来那个窗口。
    pub(crate) fn restore_after_menu(self, menu: HWND) {
        let window = self.window as HWND;
        let mut pid = 0;
        // SAFETY: HWND 仅用于同步查询。重新核对进程后才请求恢复，失败不强制抢焦点。
        unsafe {
            if GetForegroundWindow() == menu
                && GetWindowThreadProcessId(window, &mut pid) != 0
                && self.process == pid
            {
                SetForegroundWindow(window);
            }
        }
    }

    /// 在工作线程读取这次触发对应的选区。焦点切换或超时后拒绝读取其他窗口。
    pub fn read(self) -> Result<Selection, String> {
        read_with_timeout(move || {
            let current = Foreground::capture()
                .filter(|current| Self::from(*current) == self)
                .ok_or("焦点已变化，请重新选择内容")?;
            read_from(current)
        })
        .map_err(crate::localize_error)
    }
}

impl From<Foreground> for SelectionSource {
    fn from(value: Foreground) -> Self {
        Self {
            window: value.window.0 as usize,
            focus: value.focus.0 as usize,
            process: value.process,
        }
    }
}
