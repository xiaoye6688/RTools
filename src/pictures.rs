//! Offline image preview, conversion and recognition. The only write is an
//! explicit export to a new file. Closing the tool drops the in-memory image.
use crate::style::{self, BOLD, action, card, pill, secondary};
use iced::{
    Center, Element, Fill, Task,
    widget::{column, container, image as view_image, row, scrollable, text, text_input},
};
use image::{ImageFormat, ImageReader};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const INPUT_LIMIT: u64 = 32 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Preview {
    handle: view_image::Handle,
    source: Arc<Vec<u8>>,
    size: (u32, u32),
}
fn load(data: Vec<u8>) -> Result<Preview, String> {
    if data.len() as u64 > INPUT_LIMIT {
        return Err("图片超过 32 MiB 限制".into());
    }
    let reader = ImageReader::new(Cursor::new(&data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png)) {
        return Err("请选择 PNG 或 JPEG 图片".into());
    }
    let size = reader.into_dimensions().map_err(|e| e.to_string())?;
    let (w, h) = size;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 || w.max(h) > 32768 {
        return Err("请使用 3200 万像素以内的图片".into());
    }
    let img = image::load_from_memory(&data).map_err(|e| e.to_string())?;
    let thumb = img.thumbnail(w.min(600), h.min(480)).into_rgba8();
    let handle = view_image::Handle::from_rgba(thumb.width(), thumb.height(), thumb.into_raw());
    Ok(Preview {
        handle,
        source: Arc::new(data),
        size,
    })
}
fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let f = fs::File::open(path).map_err(|e| e.to_string())?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err("请选择普通图片文件".into());
    }
    let mut data = Vec::new();
    f.take(INPUT_LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    Ok(data)
}
fn export(preview: &Preview, output: &Path, max: u32) -> Result<String, String> {
    let format = match ImageFormat::from_path(output) {
        Ok(f @ (ImageFormat::Jpeg | ImageFormat::Png)) => f,
        _ => return Err("输出文件名应以 .jpg 或 .png 结尾".into()),
    };
    if !output.is_absolute() || output.exists() {
        return Err("请填写一个尚未使用的绝对路径".into());
    }
    if max == 0 || max > 32768 {
        return Err("最长边应为 1 至 32768 像素".into());
    }
    let mut img = image::load_from_memory(&preview.source).map_err(|e| e.to_string())?;
    if img.width().max(img.height()) > max {
        img = img.thumbnail(max, max)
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
    let mut temp = tempfile::NamedTempFile::new_in(output.parent().ok_or("缺少目标目录")?)
        .map_err(|e| e.to_string())?;
    img.write_to(temp.as_file_mut(), format)
        .map_err(|e| e.to_string())?;
    temp.flush().map_err(|e| e.to_string())?;
    temp.persist_noclobber(output)
        .map_err(|e| e.error.to_string())?;
    Ok(format!("已导出 {} × {} 像素", img.width(), img.height()))
}
#[derive(Debug, Clone)]
pub enum Msg {
    Capture,
    Path(String),
    Load,
    Output(String),
    Size(String),
    Export,
    Recognize,
    Copy,
    Loaded(u64, Result<Preview, String>),
    Done(u64, Result<String, String>),
}
#[derive(Default)]
pub struct Panel {
    ocr: bool,
    token: u64,
    path: String,
    out: String,
    max: String,
    preview: Option<Preview>,
    busy: bool,
    result: String,
    notice: String,
}
fn work<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
    next: impl Fn(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(job)
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        next,
    )
}

async fn recognize(source: Arc<Vec<u8>>) -> Result<String, String> {
    // 原生调用无法通过丢弃异步任务中止。超时后释放界面，避免反复提交造成模型堆积。
    static ENGINE: Mutex<()> = Mutex::new(());
    let job = tokio::task::spawn_blocking(move || {
        let _guard = ENGINE
            .try_lock()
            .map_err(|_| "上一张图片还在识别，请稍后重试")?;
        rtools_ocr::recognize(&source)
    });
    tokio::time::timeout(Duration::from_secs(60), job)
        .await
        .map_err(|_| "等待本机识别超时，请稍后点击「重新识别」")?
        .map_err(|e| e.to_string())?
}

impl Panel {
    pub(super) fn recognition_result(&self) -> Option<&str> {
        (!self.busy).then_some(self.result.as_str())
    }

    pub fn reset(&mut self, ocr: bool) {
        *self = Self {
            ocr,
            token: self.token + 1,
            ..Self::default()
        };
    }
    pub fn dropped(&mut self, path: PathBuf) -> Task<Msg> {
        self.path = path.to_string_lossy().into_owned();
        self.update(Msg::Load)
    }
    pub fn captured(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        self.reset(self.ocr);
        let token = self.token;
        self.busy = true;
        work(move || load(result?), move |r| Msg::Loaded(token, r))
    }
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let token = self.token;
        match msg {
            Msg::Path(s) => {
                self.reset(self.ocr);
                self.path = s;
            }
            Msg::Load => {
                let path = PathBuf::from(self.path.trim().trim_matches('"'));
                if !path.is_absolute() {
                    self.notice = "请粘贴图片的完整路径，或将图片拖到这里".into();
                    return Task::none();
                }
                self.reset(self.ocr);
                self.path = path.to_string_lossy().into_owned();
                let token = self.token;
                if let Some(stem) = path.file_stem() {
                    self.out = path
                        .with_file_name(format!("{}-export.png", stem.to_string_lossy()))
                        .to_string_lossy()
                        .into_owned()
                }
                self.busy = true;
                return work(
                    move || load(read_file(&path)?),
                    move |r| Msg::Loaded(token, r),
                );
            }
            Msg::Output(s) => self.out = s,
            Msg::Size(s) => self.max = s,
            Msg::Loaded(id, result) if id == token => {
                self.busy = false;
                match result {
                    Ok(p) => {
                        self.max = p.size.0.max(p.size.1).to_string();
                        self.preview = Some(p);
                        if self.ocr {
                            return self.update(Msg::Recognize);
                        }
                    }
                    Err(e) => self.notice = e,
                }
            }
            Msg::Export if !self.busy => {
                if let Some(img) = self.preview.clone() {
                    let output = PathBuf::from(self.out.trim().trim_matches('"'));
                    let max = self.max.parse().unwrap_or(0);
                    self.busy = true;
                    return work(
                        move || export(&img, &output, max),
                        move |r| Msg::Done(token, r),
                    );
                }
            }
            Msg::Recognize if !self.busy => {
                if let Some(img) = self.preview.clone() {
                    self.result.clear();
                    self.notice.clear();
                    self.busy = true;
                    return Task::perform(recognize(img.source), move |r| Msg::Done(token, r));
                }
            }
            Msg::Done(id, result) if id == token => {
                self.busy = false;
                self.notice.clear();
                match result {
                    Ok(value) if self.ocr => self.result = value,
                    Ok(value) => self.notice = value,
                    Err(e) => self.notice = e,
                }
            }
            Msg::Copy if !self.result.is_empty() => {
                self.notice = rtools_clipboard::copy_text(&self.result)
                    .map(|_| "已复制".to_owned())
                    .unwrap_or_else(|e| e)
            }
            _ => {}
        }
        Task::none()
    }
    pub fn view(&self) -> Element<'_, Msg> {
        let input = row![
            text_input("拖入 PNG、JPEG，或粘贴完整文件路径", &self.path)
                .size(14)
                .padding(9)
                .on_input(Msg::Path)
                .on_submit(Msg::Load),
            pill("打开", Msg::Load),
            action("区域截图", Msg::Capture)
        ]
        .spacing(6)
        .align_y(Center);
        let preview: Element<Msg> = if let Some(p) = &self.preview {
            column![
                container(view_image(p.handle.clone()).width(Fill).height(Fill)).center(Fill),
                text(format!(
                    "{} × {}   ·   {:.1} KiB",
                    p.size.0,
                    p.size.1,
                    p.source.len() as f32 / 1024.
                ))
                .style(secondary)
                .size(12)
            ]
            .align_x(Center)
            .spacing(12)
            .into()
        } else {
            column![
                style::glyph("file", 32),
                text("等待图片").size(14).style(secondary)
            ]
            .spacing(8)
            .align_x(Center)
            .into()
        };
        let panel = if self.ocr {
            let mut heading =
                row![text("识别结果").size(15).font(BOLD).width(Fill)].align_y(Center);
            if !self.busy && self.preview.is_some() {
                heading = heading.push(pill("重新识别", Msg::Recognize));
                if !self.result.is_empty() {
                    heading = heading.push(action("复制", Msg::Copy));
                }
            }
            let content = if self.busy && self.preview.is_some() {
                "正在本机识别文字，首次使用可能需要一些时间…"
            } else if self.busy {
                "正在读取图片…"
            } else if !self.result.is_empty() {
                &self.result
            } else if !self.notice.is_empty() {
                &self.notice
            } else {
                "拖入图片或点击「区域截图」，识别结果会自动显示在这里。"
            };
            column![heading, scrollable(text(content).size(14)).height(Fill)]
        } else {
            column![
                text("调整尺寸与格式").size(16).font(BOLD),
                text("等比缩小，不放大原图。导出 JPG 时透明区域填白。")
                    .style(secondary)
                    .size(13),
                text("最长边 · 像素").size(13),
                text_input("像素", &self.max)
                    .size(14)
                    .padding(8)
                    .on_input(Msg::Size),
                text("另存为").size(13),
                text_input("新文件路径 · .png 或 .jpg", &self.out)
                    .size(13)
                    .padding(8)
                    .on_input(Msg::Output),
                action("导出新文件", Msg::Export)
            ]
        };
        column![
            input,
            row![
                container(preview)
                    .center_x(308)
                    .center_y(Fill)
                    .padding(12)
                    .style(card),
                container(panel.spacing(12))
                    .padding(12)
                    .width(Fill)
                    .height(Fill)
            ]
            .spacing(10)
            .height(Fill),
            text(
                if self.ocr && (self.result.is_empty() || self.notice.is_empty()) {
                    "图片仅在本机识别，不会上传。"
                } else if self.busy {
                    "正在处理…"
                } else {
                    &self.notice
                }
            )
            .size(13)
            .style(secondary)
        ]
        .spacing(12)
        .into()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_ocr_result_cannot_replace_a_new_capture() {
        let mut panel = Panel::default();
        panel.reset(true);
        let old = panel.token;
        panel.reset(true);
        panel.busy = true;
        let _ = panel.update(Msg::Done(old, Ok("旧图".into())));
        assert_eq!(panel.recognition_result(), None);
        let _ = panel.update(Msg::Done(panel.token, Ok("专注计时".into())));
        assert_eq!(panel.recognition_result(), Some("专注计时"));
    }
    #[test]
    fn image_roundtrip_without_overwriting() {
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(60, 40)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let p = load(bytes.into_inner()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("图像.jpg");
        export(&p, &path, 30).unwrap();
        assert_eq!(image::image_dimensions(&path).unwrap(), (30, 20));
        assert!(export(&p, &path, 30).is_err());
        assert!(load(vec![0, 1]).is_err());
    }
}
