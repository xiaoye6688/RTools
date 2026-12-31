//! 只给需要半透明的本进程窗口添加分层；不改变 DWM 圆角、置顶、激活或显隐状态。
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM},
    Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow},
    System::Threading::GetCurrentThreadId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetLayeredWindowAttributes, GetPropW, GetWindowLongW,
            GetWindowThreadProcessId, LWA_ALPHA, LWA_COLORKEY, RemovePropW,
            SetLayeredWindowAttributes, SetPropW, SetWindowLongW, WM_NCDESTROY, WM_STYLECHANGED,
            WS_EX_LAYERED,
        },
    },
};

// 不依赖仅部分 comctl32 版本按名称导出的 GetWindowSubclass。
// 非零的属性值保存本模块管理的 alpha，不包含借用或需要释放的指针。
const OPACITY: *const u16 = windows_sys::w!("RTools.ManagedOpacity");

fn alpha(percent: u8) -> u8 {
    ((u16::from(percent.clamp(30, 100)) * 255 + 50) / 100) as u8
}

/// 在创建窗口的 UI 线程同步调整当前 HWND 的不透明度（30%～100%）。
/// 句柄无效、非本进程、逐像素分层或系统拒绝调整时返回 false。
pub fn set_window_opacity(handle: usize, percent: u8) -> bool {
    let hwnd = handle as HWND;
    if hwnd.is_null() {
        return false;
    }
    let mut pid = 0;
    // SAFETY: 只向系统查询句柄，不解引用。先确认进程和 UI 线程，输出变量在栈上。
    let (style, previous) = unsafe {
        let thread = GetWindowThreadProcessId(hwnd, &mut pid);
        if thread != GetCurrentThreadId() || pid != std::process::id() {
            return false;
        }
        (
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
            GetPropW(hwnd, OPACITY),
        )
    };
    let opacity = alpha(percent);
    let managed = !previous.is_null();
    if managed && opacity == 255 {
        return release_layer(hwnd);
    }
    if style & WS_EX_LAYERED == 0 {
        return opacity == 255 || add_layer(hwnd, style, opacity);
    }
    if !managed {
        return update_existing_layer(hwnd, opacity);
    }
    if previous as usize == usize::from(opacity) {
        return true;
    }
    // SAFETY: 属性仅携带非零的不透明度数值，不借用任何 Rust 对象。
    unsafe {
        if SetPropW(hwnd, OPACITY, usize::from(opacity) as _) == 0 {
            return false;
        }
        if SetLayeredWindowAttributes(hwnd, 0, opacity, LWA_ALPHA) == 0 {
            SetPropW(hwnd, OPACITY, previous);
            return false;
        }
    }
    true
}

fn update_existing_layer(hwnd: HWND, opacity: u8) -> bool {
    let (mut key, mut old, mut flags) = (0, 0, 0);
    // SAFETY: 输出参数仅在当前调用中写入。已有色键不能丢失，逐像素分层窗口
    // 不支持 GetLayeredWindowAttributes，强设全局 alpha 会破坏后续逐像素提交。
    unsafe {
        if GetLayeredWindowAttributes(hwnd, &mut key, &mut old, &mut flags) == 0 {
            return opacity == 255;
        }
        let effective = if flags & LWA_ALPHA != 0 { old } else { 255 };
        let flags = (flags & LWA_COLORKEY) | LWA_ALPHA;
        effective == opacity || SetLayeredWindowAttributes(hwnd, key, opacity, flags) != 0
    }
}

fn set_style(hwnd: HWND, style: u32) -> bool {
    // SAFETY: 只写本 UI 线程窗口的扩展样式。旧样式恰好为零时也可能成功。
    unsafe {
        SetLastError(0);
        SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32) != 0 || GetLastError() == 0
    }
}

fn add_layer(hwnd: HWND, style: u32, opacity: u8) -> bool {
    if !set_style(hwnd, style | WS_EX_LAYERED) {
        return false;
    }
    // SAFETY: 回调为静态函数。子类只附着于本模块新加分层的窗口，恢复时解除，
    // 销毁时随 HWND 清理，即使系统复用同一整数句柄也不会继承旧值。
    unsafe {
        if SetLayeredWindowAttributes(hwnd, 0, opacity, LWA_ALPHA) != 0
            && SetPropW(hwnd, OPACITY, usize::from(opacity) as _) != 0
            && SetWindowSubclass(hwnd, Some(keep_layer), 0, 0) != 0
        {
            return true;
        }
        RemovePropW(hwnd, OPACITY);
    }
    set_style(hwnd, style);
    false
}

fn release_layer(hwnd: HWND) -> bool {
    // SAFETY: 在所有者线程先移除回调，避免收到 WM_STYLECHANGED 后再次添加分层。
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(keep_layer), 0) == 0 {
            return false;
        }
        RemovePropW(hwnd, OPACITY);
        let current = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if !set_style(hwnd, current & !WS_EX_LAYERED) {
            return SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) != 0;
        }
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN,
        );
    }
    true
}

unsafe extern "system" fn keep_layer(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: winit 在窗口状态变化时可能重写整个扩展样式。只在分层位丢失时
    // 恢复，重入时分层位已经存在。消息和参数原样转发，不读取 lParam 指针。
    unsafe {
        if msg == WM_NCDESTROY {
            RemovePropW(hwnd, OPACITY);
            RemoveWindowSubclass(hwnd, Some(keep_layer), id);
        } else if msg == WM_STYLECHANGED && w as i32 == GWL_EXSTYLE {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let opacity = GetPropW(hwnd, OPACITY) as usize;
            if style & WS_EX_LAYERED == 0 && opacity != 0 && set_style(hwnd, style | WS_EX_LAYERED)
            {
                SetLayeredWindowAttributes(hwnd, 0, opacity as u8, LWA_ALPHA);
            }
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_clamps_and_rounds_without_making_the_window_invisible() {
        assert_eq!(alpha(0), 77);
        assert_eq!(alpha(30), 77);
        assert_eq!(alpha(50), 128);
        assert_eq!(alpha(100), 255);
        assert_eq!(alpha(u8::MAX), 255);
        assert!((30..100).all(|p| alpha(p) < alpha(p + 1)));
    }

    #[test]
    fn rejects_null_without_calling_window_apis() {
        assert!(!set_window_opacity(0, 70));
        assert!(!set_window_opacity(0, 100));
    }

    #[test]
    fn hidden_popup_applies_alpha_and_releases_its_layer() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, IsWindowVisible, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_POPUP,
        };
        struct Hidden(HWND);
        impl Drop for Hidden {
            fn drop(&mut self) {
                // SAFETY: 仅销毁本测试线程创建的未显示窗口。
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        // SAFETY: 使用系统内置 STATIC 类，不指定 WS_VISIBLE，也不激活或挂接日常窗口。
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                32,
                32,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        let _guard = Hidden(hwnd);
        for percent in [85, 30, 71, 100, 65, 100] {
            assert!(set_window_opacity(hwnd as usize, percent));
            // SAFETY: 窗口由 guard 保活，输出变量仅在同步调用中借用。
            unsafe {
                assert_eq!(IsWindowVisible(hwnd), 0);
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                assert_eq!(style & WS_EX_LAYERED != 0, percent < 100);
                if percent == 85 {
                    // 模拟窗口库因显示状态变化整段改写扩展样式，随后仍应读回原来的 alpha。
                    assert!(set_style(hwnd, style & !WS_EX_LAYERED));
                }
                if percent < 100 {
                    let mut actual = 0;
                    assert_ne!(
                        GetLayeredWindowAttributes(hwnd, null_mut(), &mut actual, null_mut()),
                        0
                    );
                    assert_eq!(actual, alpha(percent));
                }
            }
        }
    }
}
