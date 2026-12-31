//! In-memory QR recognition. Decoded text is returned verbatim, never executed or logged.
use image::{DynamicImage, GrayImage, ImageDecoder, ImageFormat, ImageReader, Limits, Luma};
use quircs::{DataType, Eci, Quirc};
use rtools_i18n::tr;
use std::io::Cursor;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;
/// Maximum input width or height in pixels before QR decoding.
pub const MAX_EDGE: u32 = 16_384;
const MAX_ALLOC: u64 = 192 * 1024 * 1024;
const NOT_FOUND: &str = "未识别到二维码，请保留完整的二维码和四周空白后重试";
const MULTIPLE: &str = "图片中有多个二维码，请裁剪到只保留一个";
const NOT_TEXT: &str = "请使用包含 UTF-8 文本的二维码";

/// Read one UTF-8 QR code from a PNG or JPEG on a worker thread.
/// Rejects invalid or oversized images, non-text data, and ambiguous results.
pub fn read_qr_png_or_jpeg(bytes: &[u8]) -> Result<String, String> {
    let mut gray = grayscale(bytes)?;
    let mut scanner = Quirc::default();
    let mut found = None;
    // 深色界面可能显示浅色二维码。正色和反色都要检查，避免混合图片误选第一个码。
    for inverted in [false, true] {
        if inverted {
            image::imageops::invert(&mut gray);
        }
        let codes = scanner.identify(gray.width() as usize, gray.height() as usize, &gray);
        for data in codes.filter_map(|code| code.ok()?.decode().ok()) {
            if found.replace(data).is_some() {
                return Err(tr(MULTIPLE).into());
            }
        }
    }
    let data = found.ok_or_else(|| tr(NOT_FOUND))?;
    if data.data_type == Some(DataType::Kanji)
        || !matches!(data.eci, None | Some(Eci::Utf8))
        || data.payload.is_empty()
        || data.payload.contains(&0)
    {
        return Err(tr(NOT_TEXT).into());
    }
    String::from_utf8(data.payload).map_err(|_| tr(NOT_TEXT).into())
}

fn grayscale(bytes: &[u8]) -> Result<GrayImage, String> {
    if bytes.len() > MAX_BYTES {
        return Err(tr("图片超过 32 MiB，请先裁剪或压缩").into());
    }
    let format = match image::guess_format(bytes) {
        Ok(f @ (ImageFormat::Png | ImageFormat::Jpeg)) => f,
        _ => return Err(tr("二维码识别仅支持 PNG 和 JPEG 图片").into()),
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(MAX_ALLOC);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| tr("无法读取图片，请检查文件格式和尺寸"))?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS || decoder.total_bytes() > MAX_ALLOC {
        return Err(tr("图片尺寸过大，请裁剪到 3200 万像素以内").into());
    }
    let orientation = decoder.orientation().ok();
    let mut image =
        DynamicImage::from_decoder(decoder).map_err(|_| tr("图片解码失败，请检查文件是否完整"))?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    // 先合成白底，保证透明区域不会被当作黑色模块。再缩小大图以限制扫描内存和直方图累加值。
    let gray = on_white(image);
    if u64::from(width) * u64::from(height) > 8_000_000 {
        return Ok(DynamicImage::ImageLuma8(gray)
            .thumbnail(2800, 2800)
            .into_luma8());
    }
    Ok(gray)
}

fn on_white(image: DynamicImage) -> GrayImage {
    if !image.color().has_alpha() {
        return image.into_luma8();
    }
    let pixels = image.into_luma_alpha8();
    GrayImage::from_fn(pixels.width(), pixels.height(), |x, y| {
        let [luma, alpha] = pixels.get_pixel(x, y).0;
        let weight = u32::from(255 - luma) * u32::from(alpha);
        Luma([255 - ((weight + 127) / 255) as u8])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr_png;
    use image::{GrayAlphaImage, LumaA};

    fn encode(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.into().write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn sample() -> GrayImage {
        image::load_from_memory(&qr_png("RTools").unwrap())
            .unwrap()
            .thumbnail(360, 360)
            .into_luma8()
    }

    #[test]
    fn roundtrips_unicode_png_without_trimming_or_interpreting_links() {
        let text = "  你好，世界！🌍\nhttps://example.invalid/?a=一&b=二\n";
        let png = qr_png(text).unwrap();
        assert_eq!(read_qr_png_or_jpeg(&png).unwrap(), text);
    }

    #[test]
    fn reads_jpeg_and_transparent_png() {
        let gray = sample();
        let jpeg = encode(gray.clone(), ImageFormat::Jpeg);
        assert_eq!(read_qr_png_or_jpeg(&jpeg).unwrap(), "RTools");
        let transparent = GrayAlphaImage::from_fn(gray.width(), gray.height(), |x, y| {
            LumaA([0, 255 - gray.get_pixel(x, y)[0]])
        });
        let png = encode(transparent, ImageFormat::Png);
        assert_eq!(read_qr_png_or_jpeg(&png).unwrap(), "RTools");
    }

    #[test]
    fn reads_light_on_dark_and_rejects_multiple_codes_even_with_identical_payloads() {
        let gray = sample();
        let mut dark = gray.clone();
        image::imageops::invert(&mut dark);
        let png = encode(dark.clone(), ImageFormat::Png);
        assert_eq!(read_qr_png_or_jpeg(&png).unwrap(), "RTools");
        for other in [&gray, &dark] {
            let pair = GrayImage::from_fn(2 * gray.width(), gray.height(), |x, y| {
                let side = if x < gray.width() { &gray } else { other };
                *side.get_pixel(x % gray.width(), y)
            });
            let png = encode(pair, ImageFormat::Png);
            assert_eq!(read_qr_png_or_jpeg(&png).unwrap_err(), MULTIPLE);
        }
    }

    #[test]
    fn rejects_invalid_images_blank_photos_and_binary_content() {
        assert!(read_qr_png_or_jpeg(b"").is_err());
        assert!(read_qr_png_or_jpeg(b"\x89PNG\r\n\x1a\nbroken").is_err());
        let png = encode(GrayImage::new(128, 128), ImageFormat::Png);
        assert_eq!(read_qr_png_or_jpeg(&png).unwrap_err(), NOT_FOUND);
        let png = qr_png("binary\0data").unwrap();
        assert_eq!(read_qr_png_or_jpeg(&png).unwrap_err(), NOT_TEXT);
    }

    #[test]
    fn rejects_large_files_and_checks_pixel_budget_before_decompression() {
        let error = read_qr_png_or_jpeg(&vec![0; MAX_BYTES + 1]).unwrap_err();
        assert!(error.contains("32 MiB"));
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 8000, 4001);
        encoder.set_depth(png::BitDepth::One);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&vec![0; 1000 * 4001]).unwrap();
        writer.finish().unwrap();
        assert!(read_qr_png_or_jpeg(&png).unwrap_err().contains("3200 万"));
    }
}
