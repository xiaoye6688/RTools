use super::wide;
use crate::{
    PanelDirection,
    panel_placement::{Anchor, Rect, place_panel},
};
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

fn bounds(r: RECT) -> Rect {
    Rect {
        left: f64::from(r.left),
        top: f64::from(r.top),
        width: f64::from(r.right) - f64::from(r.left),
        height: f64::from(r.bottom) - f64::from(r.top),
    }
}

fn panel_geometry(
    work: RECT,
    anchor: Anchor,
    dpi: u32,
    width: u32,
    height: u32,
) -> ((i32, i32, i32, i32), PanelDirection) {
    let (rect, direction) = place_panel(bounds(work), anchor, f64::from(dpi) / 96., width, height);
    let size = (
        rect.left as i32,
        rect.top as i32,
        rect.width as i32,
        rect.height as i32,
    );
    (size, direction)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Launcher,
    Panel,
    Resize,
    ResizePanel(PanelDirection),
}

fn place(hwnd: HWND, width: u32, height: u32, mode: Placement) -> PanelDirection {
    let mut direction = PanelDirection::default();
    // SAFETY: all buffers passed to Win32 outlive these synchronous calls.
    unsafe {
        let mut point = POINT::default();
        let current = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let opening = matches!(mode, Placement::Launcher | Placement::Panel);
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
            return direction;
        }
        let mut rect = RECT::default();
        let previous = (!opening && GetWindowRect(hwnd, &mut rect) != 0).then_some(rect);
        // Moving across monitors may synchronously deliver WM_DPICHANGED.
        // Recheck the actual window DPI and bounds before revealing it.
        let passes = if monitor == current { 1 } else { 2 };
        for pass in 0..passes {
            let dpi = GetDpiForWindow(hwnd);
            let dpi = if dpi == 0 { 96 } else { dpi };
            let anchor = match mode {
                Placement::Panel if follow => Some(Anchor::Pointer {
                    x: f64::from(point.x),
                    y: f64::from(point.y),
                }),
                Placement::ResizePanel(dir) => {
                    let Some(old) = previous else { return dir };
                    Some(Anchor::Resize(bounds(old), dir))
                }
                _ => None,
            };
            let (x, y, w, h) = if let Some(anchor) = anchor {
                let (rect, selected) = panel_geometry(info.rcWork, anchor, dpi, width, height);
                direction = selected;
                rect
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
    direction
}

pub fn show(title: &str, width: u32, height: u32) {
    reveal(title, width, height, Placement::Launcher);
}

/// UI 线程在指针所在工作区显示面板，返回内容展开方向。无法定位时默认向下。
pub fn show_panel(title: &str, width: u32, height: u32) -> PanelDirection {
    reveal(title, width, height, Placement::Panel)
}

/// UI 线程调整已显示面板的尺寸，保持标题栏所在边。窗口或原位置不可用时跳过。
pub fn resize_panel(title: &str, width: u32, height: u32, direction: PanelDirection) {
    if let Some(hwnd) = launcher_window(title) {
        place(hwnd, width, height, Placement::ResizePanel(direction));
    }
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

fn reveal(title: &str, width: u32, height: u32, mode: Placement) -> PanelDirection {
    let Some(hwnd) = launcher_window(title) else {
        return PanelDirection::default();
    };
    prepare_floating_window(hwnd);
    // SAFETY: only called from the UI thread for its own launcher. Respect
    // foreground restrictions; never synthesize input or retry after blur.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let direction = place(hwnd, width, height, mode);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        if GetForegroundWindow() == hwnd {
            SetFocus(hwnd);
        }
        direction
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
    fn panel_aligns_the_header_at_scaled_dpi_and_stays_in_the_work_area() {
        let work = RECT {
            left: -1920,
            right: 0,
            top: 40,
            bottom: 1080,
        };
        let at = |x, y| Anchor::Pointer { x, y };
        assert_eq!(
            panel_geometry(work, at(-900., 180.), 144, 400, 300),
            ((-1200, 150, 600, 450), PanelDirection::Down)
        );
        assert_eq!(
            panel_geometry(work, at(-1860., 60.), 144, 400, 300),
            ((-1920, 40, 600, 450), PanelDirection::Down)
        );
        assert_eq!(
            panel_geometry(work, at(-5., 1000.), 144, 400, 300),
            ((-600, 580, 600, 450), PanelDirection::Up)
        );
        let old = RECT {
            left: -600,
            right: 0,
            top: 580,
            bottom: 1030,
        };
        let resize = Anchor::Resize(bounds(old), PanelDirection::Up);
        assert_eq!(
            panel_geometry(work, resize, 144, 400, 600),
            ((-600, 130, 600, 900), PanelDirection::Up)
        );
        assert_eq!(
            panel_geometry(work, at(0., 10.), 192, 1024, 650),
            ((-1920, 40, 1920, 1040), PanelDirection::Down)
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
