use super::*;
use image::DynamicImage;
use std::{borrow::Cow, fs, path::Path};

#[test]
fn picker_paths_are_consistent_with_supported_input_and_output_formats() {
    let mut panel = panel_with_image();
    for format in [
        ImageFormat::WebP,
        ImageFormat::Bmp,
        ImageFormat::Png,
        ImageFormat::Jpeg,
    ] {
        let _ = panel.update(Msg::Format(format));
        assert!(can_convert(Path::new(&panel.out)));
        assert_eq!(ImageFormat::from_path(&panel.out).unwrap(), format);
    }
    for path in ["photo.WeBP", "photo.BmP", "a.b.jpeg"] {
        assert!(can_convert(Path::new(path)));
    }
    for path in ["photo.gif", "photo.bmp.exe", "photo", "photo.tiff"] {
        assert!(!can_convert(Path::new(path)));
    }
    let _ = panel.update(Msg::Format(ImageFormat::Gif));
    assert_eq!(panel.out, "sample-export.jpg");
}

#[test]
fn webp_preserves_alpha_bmp_uses_white_and_both_can_be_recognized_offline() {
    let source = sample();
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        ocr_input(&source.source).unwrap(),
        Cow::Borrowed(_)
    ));
    for (ext, color) in [("webp", [0, 0, 0, 0]), ("bmp", [255, 255, 255, 255])] {
        let path = dir.path().join(format!("缩略图.{ext}"));
        export(&source, &path, 30).unwrap();
        let bytes = fs::read(&path).unwrap();
        let img = decode(&bytes).unwrap().into_rgba8();
        assert_eq!(img.dimensions(), (30, 20));
        assert_eq!(img.get_pixel(0, 0).0, color);
        let png = ocr_input(&bytes).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), ImageFormat::Png);
        assert_eq!(decode(&png).unwrap().into_rgba8(), img);
        assert!(export(&source, &path, 20).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn webp_and_bmp_accept_sixteen_bit_grayscale_png() {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::new_luma16(6, 4)
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    for ext in ["webp", "bmp"] {
        let path = dir.path().join(format!("gray.{ext}"));
        export_bytes(bytes.get_ref(), &path, 6).unwrap();
        assert_eq!(image::image_dimensions(&path).unwrap(), (6, 4));
    }
}

#[test]
fn animated_inputs_never_silently_export_one_frame() {
    // 为 60 × 40 的测试图片添加 acTL、fcTL 控制块，生成一帧循环 APNG。
    let mut png = (*sample().source).clone();
    let control = [
        0, 0, 0, 8, 97, 99, 84, 76, 0, 0, 0, 1, 0, 0, 0, 0, 180, 45, 233, 160, 0, 0, 0, 26, 102,
        99, 84, 76, 0, 0, 0, 0, 0, 0, 0, 60, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0,
        170, 112, 43, 225,
    ];
    png.splice(33..33, control);
    let dir = tempfile::tempdir().unwrap();
    for input in [png, animated_webp()] {
        let path = dir.path().join("still.png");
        let error = export_bytes(&input, &path, 30).unwrap_err();
        assert!(error.contains("动画"), "{error}");
        assert!(!path.exists());
    }
}

fn animated_webp() -> Vec<u8> {
    // 把 1 × 1 的 WebP 位图放进带时间信息的动画帧，不依赖外部素材或编码程序。
    let mut frame = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(1, 1)
        .write_to(&mut frame, ImageFormat::WebP)
        .unwrap();
    let mut body = vec![0; 16];
    body[12] = 50;
    body.extend_from_slice(&frame.get_ref()[12..]);
    let mut raw =
        b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0\0\0\0\0\0\0ANIM\x06\0\0\0\0\0\0\0\0\0ANMF"
            .to_vec();
    raw.extend_from_slice(&(body.len() as u32).to_le_bytes());
    raw.extend_from_slice(&body);
    let len = raw.len() as u32 - 8;
    raw[4..8].copy_from_slice(&len.to_le_bytes());
    raw
}
