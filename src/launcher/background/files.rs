//! 只在后台工作线程读取和处理用户选定的本地图片。原图不会写回磁盘。
use iced::widget::image::Handle;
use image::{DynamicImage, RgbaImage, imageops};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_EDGE: u32 = 1600;
const BLUR_EDGE: u32 = 768;

// 每个界面最多保留一份降采样后的原图，滑块每次都从同一份数据计算，避免累积模糊。
pub(super) type Source = Arc<RgbaImage>;

pub(super) fn choose() -> Result<Option<PathBuf>, String> {
    rtools_utilities::choose_background_image()
}

pub(super) fn load(path: &Path) -> Result<Source, String> {
    let bytes = rtools_utilities::read_background_image(path)?;
    let image = crate::pictures::decode(&bytes)?;
    Ok(Arc::new(reduce(image, MAX_EDGE)))
}

pub(super) fn render(source: &Source, blur: u8) -> Handle {
    let pixels = process(source, blur);
    Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw())
}

fn reduce(image: DynamicImage, edge: u32) -> RgbaImage {
    if image.width().max(image.height()) > edge {
        image.thumbnail(edge, edge).into_rgba8()
    } else {
        image.into_rgba8()
    }
}

fn process(source: &RgbaImage, blur: u8) -> RgbaImage {
    if blur == 0 {
        return source.clone();
    }
    // 先预乘透明度，防止 PNG 透明像素隐藏的颜色向外渗出。明显模糊时只在
    // 较小的缓冲区做近似高斯卷积，按实际长边缩放半径以维持相近的视觉强度。
    let mut pixels = source.clone();
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha < 255 {
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
    if blur >= 8 {
        pixels = reduce(DynamicImage::ImageRgba8(pixels), BLUR_EDGE);
    }
    let sigma = pixels.width().max(pixels.height()) as f32 * f32::from(blur.min(100)) / 2500.;
    let mut out = imageops::fast_blur(&pixels, sigma.max(1.));
    for pixel in out.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn tiny_and_narrow_sources_keep_nonzero_dimensions() {
        for (width, height) in [(1, 1), (1, 32768), (32768, 1)] {
            let source = reduce(DynamicImage::new_rgba8(width, height), MAX_EDGE);
            assert!((1..=MAX_EDGE).contains(&source.width()));
            assert!((1..=MAX_EDGE).contains(&source.height()));
            let blurred = process(&source, 100);
            assert!((1..=BLUR_EDGE).contains(&blurred.width()));
            assert!((1..=BLUR_EDGE).contains(&blurred.height()));
        }
    }

    #[test]
    fn blur_spreads_visible_pixels_without_leaking_invisible_rgb() {
        let source = RgbaImage::from_fn(128, 8, |x, _| {
            if x < 64 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 0])
            }
        });
        let blurred = process(&source, 100);
        let edge = blurred.get_pixel(64, 3);
        assert_eq!(edge[0], 255);
        assert_eq!(edge[2], 0);
        assert!((1..255).contains(&edge[3]));
        assert_ne!(blurred, process(&source, 10));
        assert_eq!(blurred, process(&source, u8::MAX));
        assert_eq!(process(&source, 0), source);
    }

    #[test]
    fn invalid_or_non_local_path_does_not_leak_to_errors() {
        let path = Path::new("private-background.png");
        let error = load(path).unwrap_err();
        assert!(!error.contains("private-background"));
    }
}
