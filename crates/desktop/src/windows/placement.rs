use super::wide;
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    },
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

fn launcher_window(title: &str) -> Option<HWND> {
    if title.is_empty() || title.contains('\0') {
        return None;
    }
    // SAFETY: do not operate on a window from another process, even if its
    // caption happens to match our launcher.
    unsafe {
        let hwnd = FindWindowW(null(), wide(title).as_ptr());
        let mut pid = 0;
        if !hwnd.is_null()
            && GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == std::process::id()
        {
            Some(hwnd)
        } else {
            None
        }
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

fn place(hwnd: HWND, width: u32, height: u32, opening: bool) {
    // SAFETY: all buffers passed to Win32 outlive these synchronous calls.
    unsafe {
        let mut point = POINT::default();
        let current = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let monitor = if opening && GetCursorPos(&mut point) != 0 {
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
            let (x, y, w, h) = geometry(
                info.rcWork,
                previous,
                if dpi == 0 { 96 } else { dpi },
                width,
                height,
            );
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
    let Some(hwnd) = launcher_window(title) else {
        return;
    };
    // SAFETY: only called from the UI thread for its own launcher. Respect
    // foreground restrictions; never synthesize input or retry after blur.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        place(hwnd, width, height, true);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        if GetForegroundWindow() == hwnd {
            SetFocus(hwnd);
        }
    }
}

pub fn resize(title: &str, width: u32, height: u32) {
    if let Some(hwnd) = launcher_window(title) {
        place(hwnd, width, height, false);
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
