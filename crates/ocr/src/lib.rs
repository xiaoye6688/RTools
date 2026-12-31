//! Offline OCR. Images stay in memory, and no clipboard, paths, or network
//! access are involved. Invoke from a blocking task, never the UI event loop.

use image::{DynamicImage, GrayImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use rtools_i18n::tr;
use std::io::Cursor;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;
/// Maximum input width or height in pixels before OCR decoding.
pub const MAX_EDGE: u32 = 16_384;

fn within_limits(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_EDGE
        && height <= MAX_EDGE
        && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

/// Decode into a bounded grayscale raster. Transparent pixels are composited
/// over white, so a transparent PNG with black lettering remains legible.
fn decode(bytes: &[u8]) -> Result<GrayImage, String> {
    if bytes.is_empty() {
        return Err(tr("请先提供图片").into());
    }
    if bytes.len() > MAX_BYTES {
        return Err(tr("图片超过 32 MiB，请先裁剪或压缩").into());
    }
    let format = match image::guess_format(bytes) {
        Ok(f @ (ImageFormat::Jpeg | ImageFormat::Png)) => f,
        _ => return Err(tr("文字识别仅支持 PNG 和 JPEG 图片").into()),
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| tr("无法读取图片，请检查文件大小和格式"))?;
    let (width, height) = decoder.dimensions();
    if !within_limits(width, height) || decoder.total_bytes() > 192 * 1024 * 1024 {
        return Err(tr("图片尺寸过大，请裁剪到 3200 万像素以内").into());
    }
    let orientation = decoder.orientation().ok();
    let mut image =
        DynamicImage::from_decoder(decoder).map_err(|_| tr("图片解码失败，请检查文件是否完整"))?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    if !image.color().has_alpha() {
        return Ok(image.into_luma8());
    }
    let pixels = image.into_luma_alpha8();
    Ok(GrayImage::from_fn(
        pixels.width(),
        pixels.height(),
        |x, y| {
            let [luma, alpha] = pixels.get_pixel(x, y).0;
            let weight = u32::from(255 - luma) * u32::from(alpha);
            image::Luma([255 - ((weight + 127) / 255) as u8])
        },
    ))
}

fn lines_to_text(lines: Vec<String>) -> Result<String, String> {
    let text = lines
        .iter()
        .map(|line| line.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        Err(tr("未识别到文字，请尝试截取更清晰的区域").into())
    } else {
        Ok(text)
    }
}

/// Recognize a PNG or JPEG using locally available operating system models.
/// The call blocks until the system engine returns. No files are written.
pub fn recognize(png_or_jpeg: &[u8]) -> Result<String, String> {
    let raster = decode(png_or_jpeg)?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        lines_to_text(platform::read(raster)?)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = raster;
        Err(tr("当前系统暂不支持本地文字识别").into())
    }
}

#[cfg(test)]
mod tests;
