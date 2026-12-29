//! 负责显示快照和收集鼠标、键盘输入，不重复读取屏幕。

use super::{Area, Canvas, Snapshot, pixel};
use rtools_i18n::tr;

use std::{
    ptr::{null, null_mut},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, POINT},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, VK_ESCAPE},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

use crate::hex_color;

const OVERLAY_CLASS: PCWSTR = w!("RTools.Snapshot");
const CANCELLED: &str = "已取消选择";

struct Overlay(HWND);

impl Overlay {
    fn open(area: Area) -> Result<Self, String> {
        static CLASS: OnceLock<u16> = OnceLock::new();
        let instance: HINSTANCE = unsafe { GetModuleHandleW(null()) };
        let atom = CLASS.get_or_init(|| unsafe {
            RegisterClassW(&WNDCLASSW {
                hInstance: instance,
                lpszClassName: OVERLAY_CLASS,
                lpfnWndProc: Some(DefWindowProcW),
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                ..Default::default()
            })
        });
        if *atom == 0 {
            return Err(tr("无法注册选择窗口").into());
        }
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                OVERLAY_CLASS,
                w!("RTools"),
                WS_POPUP,
                area.x,
                area.y,
                area.w,
                area.h,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            return Err(tr("无法打开屏幕选择器").into());
        }
        unsafe {
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
            UpdateWindow(window);
        }
        Ok(Self(window))
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn label(canvas: HDC, rect: Area, message: &str, color: u32) {
    let text: Vec<u16> = message.encode_utf16().collect();
    unsafe {
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(canvas, 0x0027_211b);
        FillRect(canvas, &rect.rect(), brush);
        SetDCBrushColor(canvas, color);
        FrameRect(canvas, &rect.rect(), brush);
        SetBkMode(canvas, TRANSPARENT as i32);
        SetTextColor(canvas, 0x00ff_ffff);
        DrawTextW(
            canvas,
            text.as_ptr(),
            text.len() as i32,
            &mut rect.rect(),
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
    }
}

// 为较长的本地化操作提示留出宽度，取色时仍让放大镜贴近指针。
pub(super) fn preview_panel(monitor: Area, p: (i32, i32), selecting: bool) -> Area {
    if selecting {
        monitor.panel(p, 284, 34)
    } else {
        monitor.panel(p, 224, 98)
    }
}

fn preview(
    frame: &Snapshot,
    canvas: HDC,
    p: (i32, i32),
    selecting: bool,
    start: Option<(i32, i32)>,
) -> Area {
    let (x, y) = p;
    let monitor = frame.size.monitor(p);
    let panel = preview_panel(monitor, p, selecting);
    if selecting {
        let message = if let Some(a) = start {
            let area = Area::between(a, p);
            unsafe {
                SetDCBrushColor(canvas, 0x00ff_aa33);
                FrameRect(canvas, &area.rect(), GetStockObject(DC_BRUSH));
            }
            format!("{} × {}    Esc", area.w, area.h)
        } else {
            tr("拖动框选    Esc 取消").into()
        };
        label(canvas, panel, &message, 0x00ff_aa33);
    } else {
        let rgb = pixel(frame.bytes(), frame.size.w as usize, p);
        let color = u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]);
        label(canvas, panel, "", 0x0066_6059);
        let pane = Area {
            x: panel.x + 92,
            y: panel.y + 8,
            w: panel.w - 98,
            h: 38,
        };
        label(canvas, pane, &hex_color(rgb), color);
        label(
            canvas,
            Area {
                y: pane.y + 43,
                ..pane
            },
            tr("Esc 取消"),
            0x0027_211b,
        );
        // 放大指针周围 11 × 11 像素；光标在边缘时局部裁剪。
        let left = (x - 5).max(monitor.x);
        let top = (y - 5).max(monitor.y);
        let sw = (x + 6).min(monitor.x + monitor.w) - left;
        let sh = (y + 6).min(monitor.y + monitor.h) - top;
        let center = Area {
            x: panel.x + 43,
            y: panel.y + 46,
            w: 7,
            h: 7,
        };
        unsafe {
            SetStretchBltMode(canvas, COLORONCOLOR);
            StretchBlt(
                canvas,
                center.x - (x - left) * 7,
                center.y - (y - top) * 7,
                sw * 7,
                sh * 7,
                frame.dc,
                left,
                top,
                sw,
                sh,
                SRCCOPY,
            );
            SetDCBrushColor(canvas, if rgb[1] > 128 { 0 } else { 0x00ff_ffff });
            FrameRect(canvas, &center.rect(), GetStockObject(DC_BRUSH));
        }
    }
    panel
}

pub(super) fn choose(frame: &Snapshot, selecting: bool) -> Result<Area, String> {
    let overlay = Overlay::open(frame.size)?;
    let canvas = Canvas::acquire(overlay.0)?;
    let mut start = None;
    let mut last = None;
    let mut old_panel = None;
    let began = Instant::now();
    let mut focused = false;
    let mut msg = MSG::default();
    loop {
        if began.elapsed() >= Duration::from_secs(90) {
            return Err(tr("选择超时，请重试").into());
        }
        let active = unsafe { GetForegroundWindow() == overlay.0 };
        if focused && !active {
            return Err(tr(CANCELLED).into());
        }
        focused |= active;
        if unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) } < 0 {
            return Err(tr(CANCELLED).into());
        }
        while unsafe { PeekMessageW(&mut msg, overlay.0, 0, 0, PM_REMOVE) } != 0 {
            match msg.message {
                WM_RBUTTONDOWN | WM_CLOSE | WM_DISPLAYCHANGE | WM_QUIT => {
                    return Err(tr(CANCELLED).into());
                }
                WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize => return Err(tr(CANCELLED).into()),
                WM_PAINT => {
                    unsafe {
                        ValidateRect(overlay.0, null());
                    }
                    last = None;
                }
                WM_LBUTTONDOWN => {
                    start = Some(frame.size.local(msg.pt));
                    unsafe {
                        SetCapture(overlay.0);
                    }
                    last = None;
                }
                WM_LBUTTONUP if start.is_some() => {
                    unsafe {
                        ReleaseCapture();
                    }
                    let point = frame.size.local(msg.pt);
                    let from = start.unwrap_or(point);
                    if selecting && from == point {
                        start = None;
                        last = None;
                        continue;
                    }
                    return Ok(Area::between(if selecting { from } else { point }, point));
                }
                _ => unsafe {
                    DispatchMessageW(&msg);
                },
            }
        }
        let mut pos = POINT::default();
        if unsafe { IsWindow(overlay.0) == 0 || GetCursorPos(&mut pos) == 0 } {
            return Err(tr(CANCELLED).into());
        }
        let current = frame.size.local(pos);
        if last != Some(current) {
            if last.is_none() {
                frame.restore(canvas.1, frame.size.full());
            } else {
                if let Some(old) = old_panel {
                    frame.restore(canvas.1, old);
                }
                if let (true, Some(from), Some(to)) = (selecting, start, last) {
                    let a = Area::between(from, to);
                    // 仅重绘旧边框，避免拖拽时每帧复制整块 4K 桌面。
                    for edge in [
                        Area { w: 1, ..a },
                        Area {
                            x: a.x + a.w - 1,
                            w: 1,
                            ..a
                        },
                        Area { h: 1, ..a },
                        Area {
                            y: a.y + a.h - 1,
                            h: 1,
                            ..a
                        },
                    ] {
                        frame.restore(canvas.1, edge);
                    }
                }
            }
            old_panel = Some(preview(frame, canvas.1, current, selecting, start));
            last = Some(current);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
