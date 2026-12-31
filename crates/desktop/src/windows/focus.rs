//! 快捷搜索只在一次明确唤起后短暂检查激活结果，不模拟输入，也不附加其他线程的输入队列。
use super::placement::launcher_window;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{GetFocus, GetLastInputInfo, LASTINPUTINFO, SetFocus},
        WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible, SetForegroundWindow},
    },
};

/// UI 线程上一次唤起的快照。只记窗口标识与时间，不记录按键或前台内容。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchActivation {
    window: usize,
    previous: usize,
    input: u32,
    started: Instant,
}

fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: 系统只在本次同步调用中写入已初始化的结构。
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}

impl SearchActivation {
    /// 在显示前采样。无法定位本进程搜索窗或获取输入时间时跳过后续重试。
    pub fn begin(title: &str) -> Option<Self> {
        Some(Self {
            window: launcher_window(title)? as usize,
            // SAFETY: 只保存当前前台窗口标识用于比较，不访问其内容。
            previous: unsafe { GetForegroundWindow() } as usize,
            input: last_input()?,
            started: Instant::now(),
        })
    }

    /// 用于区分已激活的搜索窗和仅置顶的搜索窗。
    pub fn is_foreground(title: &str) -> bool {
        // SAFETY: 只比较本进程窗口与前台窗口的标识。
        launcher_window(title).is_some_and(|hwnd| unsafe { GetForegroundWindow() == hwnd })
    }

    /// 必须在窗口线程检查原生键盘焦点，控件内部的焦点由界面单独设置。
    pub fn has_focus(self) -> bool {
        let hwnd = self.window as HWND;
        // SAFETY: 两个查询都不解引用窗口句柄，不修改窗口。
        unsafe { GetForegroundWindow() == hwnd && GetFocus() == hwnd }
    }

    fn current(self, front: usize, input: Option<u32>, elapsed: Duration) -> bool {
        elapsed <= Duration::from_millis(150)
            && input == Some(self.input)
            && (front == self.window || front == self.previous)
    }

    /// 界面最多调用一次。用户已继续操作、切换窗口或窗口已关闭时不重新激活。
    pub fn finish(self, title: &str) -> bool {
        let hwnd = self.window as HWND;
        if launcher_window(title) != Some(hwnd) {
            return false;
        }
        // SAFETY: 在窗口所属线程重新验证 HWND，严格限制在当前可见的本进程搜索窗。
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return false;
            }
            let front = GetForegroundWindow();
            if !self.current(front as usize, last_input(), self.started.elapsed()) {
                return false;
            }
            if front != hwnd {
                SetForegroundWindow(hwnd);
            }
            if GetForegroundWindow() == hwnd && GetFocus() != hwnd {
                SetFocus(hwnd);
            }
        }
        self.has_focus()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_only_during_the_same_gesture_and_window() {
        let request = SearchActivation {
            window: 12,
            previous: 7,
            input: u32::MAX,
            started: Instant::now(),
        };
        let delay = Duration::from_millis(36);
        let time = Some(request.input);
        assert!(request.current(7, time, delay));
        assert!(request.current(12, time, delay));
        assert!(!request.current(8, time, delay));
        assert!(!request.current(7, Some(0), delay));
        assert!(!request.current(7, None, delay));
        assert!(!request.current(7, time, Duration::from_millis(210)));
    }
}
