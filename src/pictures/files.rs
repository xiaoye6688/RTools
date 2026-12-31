//! 图片读取、尺寸计算及只写入新文件的导出逻辑。
use iced::widget::image as view_image;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use rtools_i18n::{tr, trf};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const INPUT_LIMIT: u64 = 32 * 1024 * 1024;
#[derive(Clone)]
pub struct Preview {
    pub(super) handle: view_image::Handle,
    pub(super) source: Arc<Vec<u8>>,
    pub(super) size: (u32, u32),
}

fn check_bytes(bytes: usize) -> Result<(), String> {
    if bytes as u64 > INPUT_LIMIT {
        return Err(tr("图片超过 32 MiB 限制").into());
    }
    Ok(())
}

fn check_dimensions(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 || w.max(h) > 32768 {
        return Err(tr("请使用 3200 万像素以内的图片").into());
    }
    Ok(())
}

/// 从截图转入图片工具前在原窗口检查输入，不必为预检再次解码 PNG。
pub(crate) fn validate_input_size(w: u32, h: u32, bytes: usize) -> Result<(), String> {
    check_bytes(bytes)?;
    check_dimensions(w, h)
}

pub(crate) fn decode(data: &[u8]) -> Result<DynamicImage, String> {
    check_bytes(data.len())?;
    let reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png)) {
        return Err(tr("请选择 PNG 或 JPEG 图片").into());
    }
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| tr("无法读取图片，请检查文件是否完整"))?;
    let (w, h) = decoder.dimensions();
    check_dimensions(w, h)?;
    // 与 OCR 一样应用相机的拍摄方向，预览和导出的长宽均按旋转后的像素计算。
    let orientation = decoder.orientation().ok();
    let mut img =
        DynamicImage::from_decoder(decoder).map_err(|_| tr("图片解码失败，请检查文件是否完整"))?;
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    Ok(img)
}

pub(super) fn load(data: Vec<u8>) -> Result<Preview, String> {
    let img = decode(&data)?;
    let (w, h) = (img.width(), img.height());
    let thumb = img.thumbnail(w.min(600), h.min(480)).into_rgba8();
    let handle = view_image::Handle::from_rgba(thumb.width(), thumb.height(), thumb.into_raw());
    Ok(Preview {
        handle,
        source: Arc::new(data),
        size: (w, h),
    })
}
/// 读取最大 32 MiB 的普通文件，图像格式和像素上限由解码方核对。
pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    if !path.is_file() {
        return Err(tr("请检查路径，选择可读取的普通图片文件").into());
    }
    let f = fs::File::open(path).map_err(|_| tr("无法打开图片，请检查文件权限"))?;
    let meta = f.metadata().map_err(|_| tr("无法读取图片文件信息"))?;
    if !meta.is_file() {
        return Err(tr("请选择普通图片文件").into());
    }
    if meta.len() > INPUT_LIMIT {
        return Err(tr("图片超过 32 MiB 限制").into());
    }
    let mut data = Vec::new();
    f.take(INPUT_LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > INPUT_LIMIT {
        return Err(tr("图片超过 32 MiB 限制").into());
    }
    Ok(data)
}
pub(super) fn export(preview: &Preview, output: &Path, max: u32) -> Result<String, String> {
    export_bytes(&preview.source, output, max)
}

// 批量转换直接解码原始字节，不创建缩略图或在列表中持有整张图片。
pub(super) fn export_bytes(source: &[u8], output: &Path, max: u32) -> Result<String, String> {
    let format = match ImageFormat::from_path(output) {
        Ok(f @ (ImageFormat::Jpeg | ImageFormat::Png)) => f,
        _ => return Err(tr("输出文件名应以 .jpg 或 .png 结尾").into()),
    };
    if !output.is_absolute() || output.file_name().is_none() {
        return Err(tr("请输入完整的保存路径和文件名").into());
    }
    if output.exists() {
        return Err(tr("文件已存在，请更换文件名后重试").into());
    }
    if max == 0 || max > 32768 {
        return Err(tr("最长边应为 1 至 32768 像素").into());
    }
    let mut img = decode(source)?;
    let size = (img.width(), img.height());
    let (w, h) = target_size(size, max);
    if size != (w, h) {
        img = img.thumbnail_exact(w, h);
    }
    if format == ImageFormat::Jpeg {
        let mut rgba = img.to_rgba8();
        for p in rgba.pixels_mut() {
            let alpha = u32::from(p[3]);
            for c in p.0.iter_mut().take(3) {
                *c = ((u32::from(*c) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
            }
        }
        img = image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(rgba).into_rgb8())
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(output.parent().ok_or_else(|| tr("缺少目标目录"))?)
            .map_err(|e| e.to_string())?;
    img.write_to(temp.as_file_mut(), format)
        .map_err(|e| e.to_string())?;
    temp.flush().map_err(|e| e.to_string())?;
    temp.persist_noclobber(output)
        .map_err(|e| e.error.to_string())?;
    Ok(trf!("已导出 {} × {} 像素", img.width(), img.height()))
}

pub(super) fn target_size(size: (u32, u32), max: u32) -> (u32, u32) {
    let longest = size.0.max(size.1);
    if longest <= max {
        return size;
    }
    // 加载和导出都限制单边不超过 32768，窄边至少保留 1 像素。
    let scale = |n: u32| ((n * max + longest / 2) / longest).max(1);
    (scale(size.0), scale(size.1))
}

pub(super) fn export_path(path: &Path, target: ImageFormat, index: usize) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push("-export");
    if index > 1 {
        name.push(format!("-{index}"));
    }
    name.push(if target == ImageFormat::Jpeg {
        ".jpg"
    } else {
        ".png"
    });
    path.with_file_name(name)
}

pub(super) fn suggested_output(source: Option<&Path>, target: ImageFormat) -> String {
    let output = if let Some(path) = source {
        path.file_stem().map(|_| export_path(path, target, 1))
    } else {
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let name = format!(
            "RTools-{}.png",
            chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
        );
        std::env::var_os(home).map(|dir| PathBuf::from(dir).join("Pictures").join(name))
    };
    output
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn clean_path(s: &str) -> PathBuf {
    PathBuf::from(s.trim().trim_matches('"'))
}
