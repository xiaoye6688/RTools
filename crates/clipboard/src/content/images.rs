//! 图片尺寸检查、受限解码和缩略图生成。

use super::{Content, MAX_PNG};
use arboard::ImageData;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
};
use rtools_i18n::tr;
use std::io::Cursor;

const MAX_SIDE: usize = 8192;
const MAX_PIXELS: usize = 16 * 1024 * 1024;

pub(crate) fn dimensions_allowed(width: usize, height: usize) -> bool {
    (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && width * height <= MAX_PIXELS
}

pub(super) fn thumbnail_dimensions(width: usize, height: usize) -> (usize, usize) {
    let scale = (width as f64 / 48.).max(height as f64 / 32.).max(1.);
    (
        (width as f64 / scale).round().max(1.) as usize,
        (height as f64 / scale).round().max(1.) as usize,
    )
}

pub(crate) fn encode_image(image: ImageData<'_>) -> Option<Content> {
    let ImageData {
        width,
        height,
        bytes,
    } = image;
    if !dimensions_allowed(width, height) || bytes.len() != width * height * 4 {
        return None;
    }
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            &bytes,
            width as u32,
            height as u32,
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    if png.len() > MAX_PNG {
        return None;
    }
    let (w, h) = thumbnail_dimensions(width, height);
    let mut thumbnail = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let offset = (y * height / h * width + x * width / w) * 4;
            thumbnail.extend_from_slice(&bytes[offset..offset + 4]);
        }
    }
    Some(Content::Image {
        width,
        height,
        png,
        thumbnail,
    })
}

pub(crate) fn decode_png(data: &[u8]) -> Result<ImageData<'static>, String> {
    if data.len() > MAX_PNG {
        return Err(tr("PNG 超过 8 MiB").into());
    }
    decode_image(data, ImageFormat::Png).ok_or_else(|| tr("图片无效或过大").into())
}

pub(crate) fn file_image(bytes: &[u8]) -> Option<Content> {
    if bytes.len() > MAX_PNG {
        return None;
    }
    let decoded = match image::guess_format(bytes).ok()? {
        ImageFormat::Png => {
            let decoder =
                image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), image_limits())
                    .ok()?;
            if decoder.is_apng().ok()? {
                return None;
            }
            decode_pixels(decoder)?
        }
        ImageFormat::Jpeg => decode_image(bytes, ImageFormat::Jpeg)?,
        _ => return None,
    };
    encode_image(decoded)
}

fn image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE as u32);
    limits.max_image_height = Some(MAX_SIDE as u32);
    limits.max_alloc = Some((MAX_PIXELS * 4) as u64);
    limits
}

pub(crate) fn decode_image(data: &[u8], format: ImageFormat) -> Option<ImageData<'static>> {
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(image_limits());
    decode_pixels(reader.into_decoder().ok()?)
}

#[cfg(windows)]
pub(crate) fn decode_dib(data: &[u8]) -> Option<ImageData<'static>> {
    let decoder =
        image::codecs::bmp::BmpDecoder::new_without_file_header(Cursor::new(data)).ok()?;
    decode_pixels(decoder)
}

fn decode_pixels(mut decoder: impl ImageDecoder) -> Option<ImageData<'static>> {
    let (width, height) = decoder.dimensions();
    let (width, height) = (width as usize, height as usize);
    if !dimensions_allowed(width, height) || decoder.total_bytes() > (MAX_PIXELS * 4) as u64 {
        return None;
    }
    decoder.set_limits(image_limits()).ok()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let rgba = image.into_rgba8();
    Some(ImageData {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        bytes: rgba.into_raw().into(),
    })
}
