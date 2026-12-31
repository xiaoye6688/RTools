//! 仅在用户手动选择保留副本时处理调用者传来的受限字节。不根据剪贴板路径读文件。
use super::content::{decode_png, file_image};
use super::{Content, Entry, History, MAX_BYTES, MAX_ENTRIES, now};
use image::{DynamicImage, ImageFormat, RgbaImage};
use rtools_i18n::tr;
use std::{fmt, path::Path, sync::Arc};

const INVALID: &str = "图片无效或过大";

/// 已按历史容量限制转为 PNG 的独立图像。克隆共享像素，调试输出不会打印内容。
#[derive(Clone)]
pub struct SavedImage(Arc<Content>);

impl fmt::Debug for SavedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedImage").finish_non_exhaustive()
    }
}

impl SavedImage {
    /// 在后台解码用户选择的静态 PNG 或 JPEG。输入、转换后 PNG 超过 8 MiB，
    /// 或图片无效、尺寸过大时失败。不会自行读取路径或改动系统剪贴板。
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        file_image(bytes)
            .map(|content| Self(Arc::new(content)))
            .ok_or_else(|| tr(INVALID).into())
    }
}

impl Entry {
    /// 仅按单选文件的后缀判定候选，不读取文件或授予访问权限。
    pub fn image_file(&self) -> Option<&Path> {
        let [file] = self.files()? else { return None };
        matches!(
            ImageFormat::from_path(file),
            Ok(ImageFormat::Png | ImageFormat::Jpeg)
        )
        .then_some(file.as_path())
    }

    /// 将已有历史图片解码为最长边不超过 1200 像素的 RGBA8 预览；
    /// 非图片记录或图片损坏时失败。请从工作线程调用。
    pub fn image_preview(&self) -> Result<(u32, u32, Vec<u8>), String> {
        let data = decode_png(self.png().ok_or_else(|| tr(INVALID))?)?;
        let (width, height) = (data.width as u32, data.height as u32);
        let pixels = data.bytes.into_owned();
        if width.max(height) <= 1200 {
            return Ok((width, height, pixels));
        }
        let image = RgbaImage::from_raw(width, height, pixels).ok_or_else(|| tr(INVALID))?;
        let thumbnail = DynamicImage::ImageRgba8(image)
            .thumbnail(1200, 1200)
            .into_rgba8();
        Ok((thumbnail.width(), thumbnail.height(), thumbnail.into_raw()))
    }
}

impl History {
    /// 把用户确认的图片副本加入历史，不改变原文件记录、文件或系统剪贴板。
    /// 原记录已失效、不是单张 PNG/JPEG 或历史空间不足时不写入。
    pub fn keep_image(&mut self, id: u64, image: SavedImage) -> Result<(), String> {
        let source = self
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .and_then(Entry::image_file);
        if self.is_sample() || source.is_none() {
            return Err(tr("文件记录已失效").into());
        }
        // 手动保留不会挤掉原文件条目或其他历史。重复保留仅刷新已有图片的时间。
        if !self.entries.iter().any(|entry| entry.same_as(&image.0))
            && (self.entries.len() >= MAX_ENTRIES
                || self.entries.iter().map(Entry::cost).sum::<usize>() + image.0.cost() > MAX_BYTES)
        {
            return Err(tr("历史空间不足，未保存图片").into());
        }
        self.record_at(image.0, now());
        Ok(())
    }
}
