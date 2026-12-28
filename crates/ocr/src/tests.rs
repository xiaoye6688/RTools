use super::*;
use image::{ImageBuffer, Luma, Rgba};

fn encoded(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    image.write_to(&mut output, format).unwrap();
    output.into_inner()
}

#[test]
fn rejects_invalid_or_truncated_data() {
    for bytes in [&b""[..], b"<html>", b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff"] {
        assert!(recognize(bytes).is_err());
    }
}

#[test]
fn bounds_both_axes_and_pixel_count() {
    assert!(within_limits(8000, 4000));
    assert!(!within_limits(8000, 4001));
    assert!(!within_limits(u32::MAX, u32::MAX));
    assert!(!within_limits(16_385, 4));
    assert!(!within_limits(0, 1));
}

#[test]
fn composites_black_text_over_white_and_keeps_partial_alpha() {
    let rgba = ImageBuffer::from_fn(3, 1, |x, _| Rgba([0, 0, 0, [0, 128, 255][x as usize]]));
    let png = encoded(DynamicImage::ImageRgba8(rgba), ImageFormat::Png);
    assert_eq!(decode(&png).unwrap().as_raw(), &[255, 127, 0]);
}

#[test]
fn reads_jpeg_without_files() {
    let jpeg = encoded(DynamicImage::new_rgb8(37, 24), ImageFormat::Jpeg);
    assert_eq!(decode(&jpeg).unwrap().dimensions(), (37, 24));
}

#[test]
fn preserves_lines_and_reports_empty_results() {
    assert_eq!(
        lines_to_text(vec![" 中文  ".into(), "".into(), "🌿 OCR  A".into()]).unwrap(),
        "中文\n🌿 OCR  A"
    );
    assert!(lines_to_text(vec!["\n".into()]).is_err());
}

/// 192 × 60 深色背景、浅色小标题，固定测试素材，不含真实桌面内容。
#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires the macOS Vision Chinese recognition model"]
fn local_engine_reads_small_chinese_screenshot() {
    let text = recognize(include_bytes!("../tests/data/focus-timer.png")).unwrap();
    assert_eq!(text, "专注计时");
}

/// Draw a synthetic word with proportional spacing and a curved O. No access
/// to desktop pixels, fonts, or files. Downsampling approximates antialiasing.
#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "requires a working local OCR language pack"]
fn local_engine_reads_generated_text() {
    let raster = GrayImage::from_fn(970, 420, |x, y| {
        let (x, y) = (x as i32 - 110, y as i32 - 120);
        let ink = (0..180).contains(&y)
            && match x {
                0..130 => !(21..109).contains(&x) || (78..99).contains(&y),
                170..292 => x < 191 || !(20..160).contains(&y) || (78..98).contains(&y) && x < 281,
                330..435 => x < 351 || y >= 160,
                465..570 => x < 486 || y >= 160,
                590..750 => {
                    let ellipse = |a: f32, b: f32| {
                        ((x - 670) as f32 / a).powi(2) + ((y - 90) as f32 / b).powi(2)
                    };
                    ellipse(80., 90.) <= 1. && ellipse(59., 70.) >= 1.
                }
                _ => false,
            };
        Luma([if ink { 0 } else { 255 }])
    });
    let sample = image::imageops::resize(&raster, 243, 105, image::imageops::FilterType::Triangle);
    let png = encoded(DynamicImage::ImageLuma8(sample), ImageFormat::Png);
    let text = recognize(&png).unwrap();
    println!("Synthetic test result: {text}");
    assert!(text.to_ascii_uppercase().contains("HELLO"));
}
