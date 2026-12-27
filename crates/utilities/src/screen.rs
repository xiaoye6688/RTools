//! 先用 GDI 截取一次真实像素，再在工具窗口中选点或选区。
//! 预览图层和控件不会混入返回的数据，结束时不再读取屏幕。
use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};
use std::{
    ptr::{self, null, null_mut},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, POINT, RECT},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, VK_ESCAPE},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

use crate::hex_color;

const OVERLAY_CLASS: PCWSTR = w!("ZToolsRust.Snapshot");
const CANCELLED: &str = "已取消选择";
const MAX_PIXELS: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    fn screen() -> Result<Self, String> {
        let area = unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        };
        area.pixel_count()?;
        Ok(area)
    }

    fn pixel_count(self) -> Result<usize, String> {
        if self.w <= 0 || self.h <= 0 {
            return Err("无法获取显示器大小".into());
        }
        (self.w as usize)
            .checked_mul(self.h as usize)
            .filter(|&count| count <= MAX_PIXELS)
            .ok_or_else(|| "虚拟桌面尺寸过大，请减少显示器数量或分辨率".into())
    }

    // 支持副屏位于主屏左侧、上方。鼠标用消息记录的屏幕坐标，不使用截断到 16 位的 lParam。
    fn local(self, point: POINT) -> (i32, i32) {
        (
            point.x.saturating_sub(self.x).clamp(0, self.w - 1),
            point.y.saturating_sub(self.y).clamp(0, self.h - 1),
        )
    }

    fn full(self) -> Self {
        Self { x: 0, y: 0, ..self }
    }

    // 虚拟桌面可能包含不可见区域，提示框只在指针所在的物理显示器内定位。
    fn monitor(self, (x, y): (i32, i32)) -> Self {
        let point = POINT {
            x: x + self.x,
            y: y + self.y,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
        if monitor.is_null() || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return self.full();
        }
        let rect = info.rcMonitor;
        Self {
            x: rect.left - self.x,
            y: rect.top - self.y,
            w: rect.right - rect.left,
            h: rect.bottom - rect.top,
        }
    }

    fn panel(self, (x, y): (i32, i32), w: i32, h: i32) -> Self {
        fn place(position: i32, extent: i32, origin: i32, span: i32) -> i32 {
            if position + extent + 20 <= origin + span {
                position + 18
            } else {
                (position - extent - 18).max(origin)
            }
        }
        Self {
            x: place(x, w, self.x, self.w),
            y: place(y, h, self.y, self.h),
            w,
            h,
        }
    }

    fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs() + 1,
            h: (a.1 - b.1).abs() + 1,
        }
    }

    fn rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

fn pixel(data: &[u8], stride: usize, (x, y): (i32, i32)) -> [u8; 3] {
    let i = (y as usize * stride + x as usize) * 4;
    [data[i + 2], data[i + 1], data[i]]
}

fn encode(data: &[u8], size: Area, region: Area) -> Result<Vec<u8>, String> {
    let count = region.pixel_count()?;
    if data.len() != size.pixel_count()? * 4
        || region.x < 0
        || region.y < 0
        || region.x > size.w - region.w
        || region.y > size.h - region.h
    {
        return Err("截图选区超出了屏幕".into());
    }
    let mut rgb = Vec::with_capacity(count * 3);
    for row in region.y..region.y + region.h {
        let from = (row as usize * size.w as usize + region.x as usize) * 4;
        for bgra in data[from..from + region.w as usize * 4].as_chunks::<4>().0 {
            // BI_RGB 的第 4 个字节是保留位，不能当成透明度。
            rgb.extend_from_slice(&[bgra[2], bgra[1], bgra[0]]);
        }
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            &rgb,
            region.w as u32,
            region.h as u32,
            ColorType::Rgb8.into(),
        )
        .map_err(|e| format!("编码 PNG 失败：{e}"))?;
    Ok(png)
}

struct Dpi(DPI_AWARENESS_CONTEXT);

impl Dpi {
    fn physical() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Dpi {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

struct Canvas(HWND, HDC);

impl Canvas {
    fn acquire(window: HWND) -> Result<Self, String> {
        let dc = unsafe { GetDC(window) };
        if dc.is_null() {
            return Err("无法获取屏幕绘图上下文".into());
        }
        Ok(Self(window, dc))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(self.0, self.1);
        }
    }
}

struct Snapshot {
    size: Area,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *const u8,
    length: usize,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

impl Snapshot {
    fn take() -> Result<Self, String> {
        // 给桌面合成器时间隐藏发起操作的启动器窗口。
        std::thread::sleep(Duration::from_millis(120));
        let size = Area::screen()?;
        let desktop = Canvas::acquire(null_mut())?;
        let dc = unsafe { CreateCompatibleDC(desktop.1) };
        if dc.is_null() {
            return Err("无法创建屏幕副本".into());
        }
        let mut frame = Self {
            size,
            dc,
            bitmap: null_mut(),
            previous: null_mut(),
            pixels: null(),
            length: size.pixel_count()? * 4,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.w,
                biHeight: -size.h, // 负高度表示自上而下存储
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        // SAFETY: 各资源均由 frame 持有，失败时 Drop 释放。32 位像素每行无需补齐。
        unsafe {
            frame.bitmap =
                CreateDIBSection(desktop.1, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if frame.bitmap.is_null() || bits.is_null() {
                return Err("无法分配截图缓冲区".into());
            }
            frame.pixels = bits.cast();
            ptr::write_bytes(bits.cast::<u8>(), 0, frame.length);
            frame.previous = SelectObject(dc, frame.bitmap);
            if frame.previous.is_null()
                || BitBlt(
                    dc,
                    0,
                    0,
                    size.w,
                    size.h,
                    desktop.1,
                    size.x,
                    size.y,
                    SRCCOPY | CAPTUREBLT,
                ) == 0
                || GdiFlush() == 0
            {
                return Err("无法读取当前桌面的图像".into());
            }
        }
        Ok(frame)
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: DIB 已同步完成，从此只作为复制源；借用范围不超过其所有者生命周期。
        unsafe { std::slice::from_raw_parts(self.pixels, self.length) }
    }

    fn restore(&self, canvas: HDC, rect: Area) {
        unsafe {
            BitBlt(
                canvas, rect.x, rect.y, rect.w, rect.h, self.dc, rect.x, rect.y, SRCCOPY,
            );
        }
    }
}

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
            return Err("无法注册选择窗口".into());
        }
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                OVERLAY_CLASS,
                w!("ZTools Rust"),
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
            return Err("无法打开屏幕选择器".into());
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

fn preview(
    frame: &Snapshot,
    canvas: HDC,
    p: (i32, i32),
    selecting: bool,
    start: Option<(i32, i32)>,
) -> Area {
    let (x, y) = p;
    let monitor = frame.size.monitor(p);
    let panel = monitor.panel(p, 186, if selecting { 34 } else { 98 });
    if selecting {
        let message = if let Some(a) = start {
            let area = Area::between(a, p);
            unsafe {
                SetDCBrushColor(canvas, 0x00ff_aa33);
                FrameRect(canvas, &area.rect(), GetStockObject(DC_BRUSH));
            }
            format!("{} × {}    Esc", area.w, area.h)
        } else {
            "拖动框选    Esc 取消".into()
        };
        label(canvas, panel, &message, 0x00ff_aa33);
    } else {
        let rgb = pixel(frame.bytes(), frame.size.w as usize, p);
        let color = u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]);
        label(canvas, panel, "", 0x0066_6059);
        let pane = Area {
            x: panel.x + 92,
            y: panel.y + 8,
            w: 88,
            h: 38,
        };
        label(canvas, pane, &hex_color(rgb), color);
        label(
            canvas,
            Area {
                y: pane.y + 43,
                ..pane
            },
            "Esc 取消",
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

fn choose(frame: &Snapshot, selecting: bool) -> Result<Area, String> {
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
            return Err("选择超时，请重试".into());
        }
        let active = unsafe { GetForegroundWindow() == overlay.0 };
        if focused && !active {
            return Err(CANCELLED.into());
        }
        focused |= active;
        if unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) } < 0 {
            return Err(CANCELLED.into());
        }
        while unsafe { PeekMessageW(&mut msg, overlay.0, 0, 0, PM_REMOVE) } != 0 {
            match msg.message {
                WM_RBUTTONDOWN | WM_CLOSE | WM_DISPLAYCHANGE | WM_QUIT => {
                    return Err(CANCELLED.into());
                }
                WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize => return Err(CANCELLED.into()),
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
            return Err(CANCELLED.into());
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

pub(crate) fn pick_color() -> Result<String, String> {
    let _dpi = Dpi::physical();
    let frame = Snapshot::take()?;
    let p = choose(&frame, false)?;
    Ok(hex_color(pixel(
        frame.bytes(),
        frame.size.w as usize,
        (p.x, p.y),
    )))
}

pub(crate) fn capture(interactive: bool) -> Result<Vec<u8>, String> {
    let _dpi = Dpi::physical();
    let frame = Snapshot::take()?;
    let region = if interactive {
        choose(&frame, true)?
    } else {
        frame.size.full()
    };
    encode(frame.bytes(), frame.size, region)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_stays_inside_a_shorter_offset_monitor() {
        let monitor = Area {
            x: 1920,
            y: 200,
            w: 1920,
            h: 1080,
        };
        for point in [(1920, 200), (3839, 200), (1920, 1279), (3839, 1279)] {
            let panel = monitor.panel(point, 186, 98);
            assert!(panel.x >= monitor.x && panel.y >= monitor.y);
            assert!(panel.x + panel.w <= 3840 && panel.y + panel.h <= 1280);
            assert!(panel.x > point.0 || panel.x + panel.w < point.0);
            assert!(panel.y > point.1 || panel.y + panel.h < point.1);
        }
    }

    #[test]
    fn reversed_drag_and_negative_monitor_origin() {
        let desktop = Area {
            x: -1920,
            y: -1080,
            w: 4480,
            h: 2520,
        };
        let p = desktop.local(POINT { x: -1800, y: -1060 });
        assert_eq!(p, (120, 20));
        let q = desktop.local(POINT { x: -1900, y: -1070 });
        assert_eq!(
            Area::between(p, q),
            Area {
                x: 20,
                y: 10,
                w: 101,
                h: 11
            }
        );
        assert_eq!(desktop.local(POINT { x: 4000, y: 2200 }), (4479, 2519));
    }

    #[test]
    fn png_uses_snapshot_channel_order_and_top_to_bottom_rows() {
        let data = [1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 128, 10, 11, 12, 0];
        let size = Area {
            x: 0,
            y: 0,
            w: 2,
            h: 2,
        };
        assert_eq!(pixel(&data, 2, (1, 1)), [12, 11, 10]);
        let bytes = encode(
            &data,
            size,
            Area {
                x: 1,
                y: 0,
                w: 1,
                h: 2,
            },
        )
        .unwrap();
        let png = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!(png.dimensions(), (1, 2));
        assert_eq!(png.as_raw(), &[6, 5, 4, 12, 11, 10]);
    }

    #[test]
    fn invalid_or_oversized_bounds_are_rejected() {
        let size = Area {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        };
        assert!(encode(&[1, 2, 3, 0], size, Area { x: 1, ..size }).is_err());
        assert!(encode(&[1, 2, 3], size, size).is_err());
        assert!(
            Area {
                w: i32::MAX,
                h: i32::MAX,
                ..size
            }
            .pixel_count()
            .is_err()
        );
        assert!(Area { h: 0, ..size }.pixel_count().is_err());
    }
}
