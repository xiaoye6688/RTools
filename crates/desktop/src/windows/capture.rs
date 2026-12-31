//! 专用的无边框截图窗占满虚拟桌面。普通浮窗的工作区限制和圆角不适用于它。
use super::placement::{launcher_window, prepare_floating_window};
use rtools_i18n::tr;
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        Input::KeyboardAndMouse::SetFocus,
        WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, HWND_TOPMOST,
            SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW,
            SWP_NOACTIVATE, SWP_NOOWNERZORDER, SetForegroundWindow, SetWindowPos, ShowWindow,
        },
    },
};

/// Windows 统一冻结整个虚拟桌面，保留跨显示器框选能力。
pub fn capture_display() -> usize {
    0
}

fn desktop() -> RECT {
    // SAFETY: 桌面主线程已启用每显示器 DPI 感知。只读系统物理像素边界。
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

fn relative_rect(screen: RECT, area: RECT) -> (i32, i32, i32, i32) {
    (
        area.left - screen.left,
        area.top - screen.top,
        area.right - area.left,
        area.bottom - area.top,
    )
}

/// 返回选区末端所在显示器相对整个虚拟桌面的 (x, y, 宽, 高)，各值以 0 到 1 表示。
/// 传入归一化坐标，省略则使用鼠标所在屏幕。查询失败时回退到整个桌面。
pub fn capture_monitor(position: Option<(f32, f32)>) -> (f32, f32, f32, f32) {
    let screen = desktop();
    let (_, _, width, height) = relative_rect(screen, screen);
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut point = POINT::default();
    // SAFETY: 只读鼠标位置，借用系统显示器句柄，同步填充本地固定长度结构体。
    unsafe {
        if let Some((x, y)) = position {
            point.x = screen.left.saturating_add((x * width) as i32);
            point.y = screen.top.saturating_add((y * height) as i32);
        } else {
            GetCursorPos(&mut point);
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
            let (x, y, w, h) = relative_rect(screen, info.rcMonitor);
            return (
                x as f32 / width,
                y as f32 / height,
                w as f32 / width,
                h as f32 / height,
            );
        }
    }
    (0., 0., 1., 1.)
}

/// 在 UI 线程定位、显示并请求激活当前进程的无边框截图窗口。
/// 未找到窗口、桌面尺寸无效或无法完整覆盖桌面时返回错误。
pub fn show_capture(title: &str, _display: usize) -> Result<(), String> {
    let failed = tr("无法打开屏幕选择器");
    let hwnd = launcher_window(title).ok_or(failed)?;
    let screen = desktop();
    let expected = relative_rect(screen, screen);
    let (_, _, width, height) = expected;
    if width <= 0 || height <= 0 {
        return Err(tr("无法获取显示器大小").into());
    }
    prepare_floating_window(hwnd);
    // SAFETY: 句柄属于本进程。只在所属线程操作该窗口，屏幕坐标可为负。
    unsafe {
        // 进入不同 DPI 的显示器时 WM_DPICHANGED 可能在定位过程中同步改写尺寸。
        for _ in 0..2 {
            if SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                screen.left,
                screen.top,
                width,
                height,
                SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            ) == 0
            {
                break;
            }
            let mut actual = RECT::default();
            if GetWindowRect(hwnd, &mut actual) != 0 && relative_rect(screen, actual) == expected {
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
                if GetForegroundWindow() == hwnd {
                    SetFocus(hwnd);
                }
                return Ok(());
            }
        }
    }
    Err(failed.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_bounds_use_the_same_origin_as_the_snapshot_including_offset_displays() {
        let virtual_screen = RECT {
            left: -2560,
            top: -320,
            right: 1920,
            bottom: 1120,
        };
        let left = RECT {
            right: 0,
            ..virtual_screen
        };
        let primary = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(relative_rect(virtual_screen, left), (0, 0, 2560, 1440));
        assert_eq!(
            relative_rect(virtual_screen, primary),
            (2560, 320, 1920, 1080)
        );
        assert_eq!(
            relative_rect(virtual_screen, virtual_screen),
            (0, 0, 4480, 1440)
        );
    }
}
