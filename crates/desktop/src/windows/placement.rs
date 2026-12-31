use super::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    },
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

pub(super) fn launcher_window(title: &str) -> Option<HWND> {
    if title.is_empty() || title.contains('\0') {
        return None;
    }
    let title = wide(title);
    let mut after = null_mut();
    // 隔离自检和正式实例可同时拥有同名快捷窗，首个匹配项不一定属于本进程。
    // SAFETY: 标题缓冲区在整个查找期间有效，返回前校验 HWND 所属进程。
    unsafe {
        loop {
            after = FindWindowExW(null_mut(), after, null(), title.as_ptr());
            if after.is_null() {
                return None;
            }
            let mut pid = 0;
            if GetWindowThreadProcessId(after, &mut pid) != 0 && pid == std::process::id() {
                return Some(after);
            }
        }
    }
}

/// 隔离自检使用。窗口不可见、不能激活或仍带任务栏样式时返回 false。
pub fn launcher_is_tool_window(title: &str) -> bool {
    let Some(hwnd) = launcher_window(title) else {
        return false;
    };
    // SAFETY: 只同步查询当前进程快捷窗的可见性和扩展样式。
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as WINDOW_EX_STYLE;
        IsWindowVisible(hwnd) != 0
            && style & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_NOACTIVATE) == WS_EX_TOOLWINDOW
    }
}

/// Place the first row on the upper quarter of the cursor's work area.
/// Subsequent resizes keep the top edge anchored on the window's monitor.
/// The requested dimensions are logical pixels; Win32 coordinates are physical.
fn geometry(
    work: RECT,
    previous: Option<RECT>,
    dpi: u32,
    width: u32,
    height: u32,
) -> (i32, i32, i32, i32) {
    let scale = |dip: u32| ((dip as f64 * dpi as f64 / 96.0).round() as i32).max(1);
    let available_width = (work.right - work.left).max(1);
    let available_height = (work.bottom - work.top).max(1);
    let quarter = available_height / 4;
    let w = scale(width).min(available_width);
    let h = scale(height).min(available_height - quarter);
    let (left, top) = match previous {
        Some(old) => (old.left + (old.right - old.left - w) / 2, old.top),
        None => (work.left + (available_width - w) / 2, work.top + quarter),
    };
    (
        left.clamp(work.left, work.left + available_width - w),
        top.clamp(work.top, work.top + available_height - h),
        w,
        h,
    )
}

/// 超级面板在光标旁展开，遇到工作区边缘时优先翻到另一侧。
fn panel_geometry(
    work: RECT,
    cursor: POINT,
    dpi: u32,
    width: u32,
    height: u32,
) -> (i32, i32, i32, i32) {
    let scale = |dip: u32| ((dip as f64 * dpi as f64 / 96.0).round() as i32).max(1);
    let gap = scale(12);
    let axis = |start: i32, end: i32, pos: i32, dip: u32| {
        let size = scale(dip).min((end - start).max(1));
        let limit = (end - size).max(start);
        let after = pos.saturating_add(gap);
        let before = pos.saturating_sub(gap).saturating_sub(size);
        let origin = if after <= limit { after } else { before };
        (origin.clamp(start, limit), size)
    };
    let (x, w) = axis(work.left, work.right, cursor.x, width);
    let (y, h) = axis(work.top, work.bottom, cursor.y, height);
    (x, y, w, h)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Launcher,
    Panel,
    Resize,
}

fn place(hwnd: HWND, width: u32, height: u32, mode: Placement) {
    // SAFETY: all buffers passed to Win32 outlive these synchronous calls.
    unsafe {
        let mut point = POINT::default();
        let current = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let opening = mode != Placement::Resize;
        let follow = opening && GetCursorPos(&mut point) != 0;
        let monitor = if follow {
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
        } else {
            current
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let mut rect = RECT::default();
        let previous = (!opening && GetWindowRect(hwnd, &mut rect) != 0).then_some(rect);
        // Moving across monitors may synchronously deliver WM_DPICHANGED.
        // Recheck the actual window DPI and bounds before revealing it.
        let passes = if monitor == current { 1 } else { 2 };
        for pass in 0..passes {
            let dpi = GetDpiForWindow(hwnd);
            let dpi = if dpi == 0 { 96 } else { dpi };
            let (x, y, w, h) = if mode == Placement::Panel && follow {
                panel_geometry(info.rcWork, point, dpi, width, height)
            } else {
                geometry(info.rcWork, previous, dpi, width, height)
            };
            if (pass > 0 || !opening)
                && GetWindowRect(hwnd, &mut rect) != 0
                && (rect.left, rect.top, rect.right, rect.bottom) == (x, y, x + w, y + h)
            {
                break;
            }
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | if opening { 0 } else { SWP_NOZORDER };
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, flags);
        }
    }
}

pub fn show(title: &str, width: u32, height: u32) {
    reveal(title, width, height, Placement::Launcher);
}

/// 在鼠标所在显示器的可用工作区内显示超级面板。仅在 UI 线程调用。
pub fn show_panel(title: &str, width: u32, height: u32) {
    reveal(title, width, height, Placement::Panel);
}

fn floating_style(style: WINDOW_EX_STYLE) -> WINDOW_EX_STYLE {
    (style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW
}

pub(super) fn prepare_floating_window(hwnd: HWND) {
    // winit 的 skip_taskbar 通过 ITaskbarList 移除按钮，窗口仍带有 WS_EX_APPWINDOW。
    // 在原生 ShowWindow 前修正这个样式，避免重新显示时 Shell 又创建按钮。
    // SAFETY: 调用方已确认 HWND 为本进程的快捷窗，所有样式操作在窗口线程同步执行。
    unsafe {
        let current = GetWindowLongW(hwnd, GWL_EXSTYLE) as WINDOW_EX_STYLE;
        let style = floating_style(current);
        if style == current || IsWindowVisible(hwnd) != 0 {
            return;
        }
        SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn reveal(title: &str, width: u32, height: u32, mode: Placement) {
    let Some(hwnd) = launcher_window(title) else {
        return;
    };
    prepare_floating_window(hwnd);
    // SAFETY: only called from the UI thread for its own launcher. Respect
    // foreground restrictions; never synthesize input or retry after blur.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        place(hwnd, width, height, mode);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        if GetForegroundWindow() == hwnd {
            SetFocus(hwnd);
        }
    }
}

pub fn resize(title: &str, width: u32, height: u32) {
    if let Some(hwnd) = launcher_window(title) {
        place(hwnd, width, height, Placement::Resize);
    }
}

pub fn hide(title: &str) {
    if let Some(hwnd) = launcher_window(title) {
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_window_stays_activatable_without_a_taskbar_button() {
        let preserved = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_ACCEPTFILES;
        let style = floating_style(preserved | WS_EX_APPWINDOW);
        assert_eq!(style, preserved | WS_EX_TOOLWINDOW);
        assert_eq!(style & WS_EX_NOACTIVATE, 0);
        assert_eq!(floating_style(style), style);
    }

    #[test]
    fn panel_follows_mouse_flips_near_edges_and_clamps_on_small_monitors() {
        let work = RECT {
            left: -1920,
            right: 0,
            top: 40,
            bottom: 1080,
        };
        assert_eq!(
            panel_geometry(work, POINT { x: -1860, y: 60 }, 144, 400, 300),
            (-1842, 78, 600, 450)
        );
        assert_eq!(
            panel_geometry(work, POINT { x: -5, y: 1050 }, 144, 400, 300),
            (-623, 582, 600, 450)
        );
        assert_eq!(
            panel_geometry(work, POINT { x: 0, y: 10 }, 192, 1024, 650),
            (-1920, 40, 1920, 1040)
        );
    }

    #[test]
    fn positions_on_negative_origin_monitor_with_dpi_and_taskbar() {
        let work = RECT {
            left: -2560,
            right: 0,
            top: 40,
            bottom: 1440,
        };
        assert_eq!(geometry(work, None, 144, 750, 480), (-1843, 390, 1125, 720));
    }

    #[test]
    fn expanding_on_short_screen_keeps_top_and_stays_in_work_area() {
        let work = RECT {
            left: 12,
            right: 812,
            top: 15,
            bottom: 615,
        };
        let original = RECT {
            left: 62,
            right: 762,
            top: 165,
            bottom: 378,
        };
        assert_eq!(
            geometry(work, Some(original), 96, 700, 620),
            (62, 165, 700, 450)
        );
        assert_eq!(geometry(work, None, 192, 700, 620), (12, 165, 800, 450));
    }

    #[test]
    fn a_moved_window_keeps_its_center_and_recovers_if_outside() {
        let work = RECT {
            left: 0,
            right: 1920,
            top: -1080,
            bottom: -40,
        };
        let moved = RECT {
            left: 50,
            right: 800,
            top: -900,
            bottom: -460,
        };
        assert_eq!(
            geometry(work, Some(moved), 96, 650, 500),
            (100, -900, 650, 500)
        );
        let offscreen = RECT {
            left: 2100,
            right: 2850,
            top: -100,
            bottom: 340,
        };
        assert_eq!(
            geometry(work, Some(offscreen), 96, 750, 500),
            (1170, -540, 750, 500)
        );
    }
}
