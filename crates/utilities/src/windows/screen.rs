//! 先用 GDI 截取一次真实像素，再在工具窗口中选点或选区。
//! 预览图层和控件不会混入返回的数据，结束时不再读取屏幕。

mod overlay;
use overlay::choose;
use rtools_i18n::{tr, trf};

use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};
use std::ptr::{self, null, null_mut};
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};

use crate::{ScreenFrame, frame::MAX_PIXELS, hex_color};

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
            return Err(tr("无法获取显示器大小").into());
        }
        (self.w as usize)
            .checked_mul(self.h as usize)
            .filter(|&count| count <= MAX_PIXELS)
            .ok_or_else(|| tr("虚拟桌面尺寸过大，请减少显示器数量或分辨率").into())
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
        return Err(tr("截图选区超出了屏幕").into());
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
        .map_err(|e| trf!("编码 PNG 失败：{}", e))?;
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
            return Err(tr("无法获取屏幕绘图上下文").into());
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
            return Err(tr("无法创建屏幕副本").into());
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
                return Err(tr("无法分配截图缓冲区").into());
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
                return Err(tr("无法读取当前桌面的图像").into());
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

pub(crate) fn capture_frame(_: usize) -> Result<ScreenFrame, String> {
    let _dpi = Dpi::physical();
    let frame = Snapshot::take()?;
    // take 已核对尺寸与 DIB 长度。由上向下的 BI_RGB 第四字节是保留位。
    let mut rgba = frame.bytes().to_vec();
    make_opaque_rgba(&mut rgba);
    Ok(ScreenFrame {
        width: frame.size.w as u32,
        height: frame.size.h as u32,
        rgba,
    })
}

fn make_opaque_rgba(bytes: &mut [u8]) {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
}

#[cfg(test)]
mod tests;
