//! 截图工具只使用一份冻结画面。选区、提示和按钮均由上层绘制。

#[cfg(any(windows, target_os = "macos"))]
pub(crate) const MAX_PIXELS: usize = 64 * 1024 * 1024;

/// 从左上角开始逐行排列的物理像素，每个像素由 R、G、B、A 各一个字节组成。
pub struct ScreenFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(any(target_os = "macos", all(test, windows)))]
impl ScreenFrame {
    pub(crate) fn read_png(reader: impl std::io::BufRead + std::io::Seek) -> Result<Self, String> {
        use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
        use rtools_i18n::tr;

        let invalid = tr("无法读取图片");
        let mut source = ImageReader::with_format(reader, ImageFormat::Png);
        let mut limits = Limits::default();
        let byte_limit = (MAX_PIXELS * 4) as u64;
        limits.max_alloc = Some(byte_limit);
        source.limits(limits);
        let decoder = source.into_decoder().map_err(|_| invalid)?;
        let (width, height) = decoder.dimensions();
        let pixels = u64::from(width) * u64::from(height);
        if pixels == 0 || pixels > MAX_PIXELS as u64 || decoder.total_bytes() > byte_limit {
            return Err(tr("虚拟桌面尺寸过大，请减少显示器数量或分辨率").into());
        }
        let image = DynamicImage::from_decoder(decoder).map_err(|_| invalid)?;
        Ok(Self {
            width,
            height,
            rgba: image.into_rgba8().into_raw(),
        })
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};
    use std::io::Cursor;

    #[test]
    fn png_freeze_uses_native_dimensions_and_rejects_truncation() {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[1, 2, 3, 4, 5, 6], 1, 2, ColorType::Rgb8.into())
            .unwrap();
        let frame = ScreenFrame::read_png(Cursor::new(&png)).unwrap();
        assert_eq!((frame.width, frame.height), (1, 2));
        assert_eq!(frame.rgba, [1, 2, 3, 255, 4, 5, 6, 255]);
        assert!(ScreenFrame::read_png(Cursor::new(&png[..12])).is_err());
    }
}
