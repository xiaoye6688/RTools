//! Offline image preview, conversion and recognition. The only write is an
//! explicit export to a new file. Closing the tool drops the in-memory image.

mod batch;
mod files;
#[cfg(test)]
mod tests;
mod view;

use crate::task::blocking;
use files::{Preview, clean_path, export, load, suggested_output};
pub(crate) use files::{decode, read_file, validate_input_size};
use iced::Task;
use image::ImageFormat;
use rtools_i18n::{tr, trf};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
pub enum Msg {
    Capture,
    Switch,
    Clear,
    Path(String),
    Load,
    Output(String),
    Format(ImageFormat),
    OriginalSize,
    Size(String),
    Export,
    Recognize,
    Copy,
    Loaded(u64, Option<PathBuf>, Result<Preview, String>),
    Done(u64, Result<String, String>),
    Exported(u64, Result<String, String>),
    BatchExported(u64, Result<(), String>),
}

// 消息可能包含截图、文件名或识别文本，调试输出只记录操作。
impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("pictures::Msg")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

#[derive(PartialEq, Eq)]
enum Job {
    Loading(ImageFormat),
    Exporting,
}

#[derive(Default)]
pub struct Panel {
    ocr: bool,
    token: u64,
    path: String,
    out: String,
    max: String,
    preview: Option<Preview>,
    from_screenshot: bool,
    batch: Option<batch::Batch>,
    job: Option<Job>,
    recognizing: bool,
    result: String,
    ocr_error: String,
    notice: String,
}

async fn recognize(source: Arc<Vec<u8>>) -> Result<String, String> {
    // 原生调用无法通过丢弃异步任务中止。超时后释放界面，避免反复提交造成模型堆积。
    static ENGINE: Mutex<()> = Mutex::new(());
    let job = tokio::task::spawn_blocking(move || {
        let _guard = ENGINE
            .try_lock()
            .map_err(|_| tr("上一张图片还在识别，请稍后重试"))?;
        rtools_ocr::recognize(&source)
    });
    tokio::time::timeout(Duration::from_secs(60), job)
        .await
        .map_err(|_| tr("等待本机识别超时，请稍后点击「重新识别」"))?
        .map_err(|e| e.to_string())?
}

impl Panel {
    pub(crate) fn copy_action(&self) -> Option<Msg> {
        (self.ocr
            && self.batch.is_none()
            && self.recognition_result().is_some_and(|s| !s.is_empty()))
        .then_some(Msg::Copy)
    }

    pub(super) fn recognition_result(&self) -> Option<&str> {
        (self.job.is_none() && !self.recognizing).then_some(self.result.as_str())
    }

    pub(crate) fn tool_id(&self) -> &'static str {
        if self.ocr { "ocr" } else { "image" }
    }

    pub fn reset(&mut self, ocr: bool) {
        *self = Self {
            ocr,
            token: self.token + 1,
            ..Self::default()
        };
    }

    pub fn dropped(&mut self, path: PathBuf) -> Task<Msg> {
        self.load_file(path, ImageFormat::Png)
    }

    /// 超级面板选中图片后预选另一种格式，仍由用户确认文件名并导出。
    pub(crate) fn convert_selected(&mut self, path: PathBuf) -> Task<Msg> {
        let target = match ImageFormat::from_path(&path) {
            Ok(ImageFormat::Png) => ImageFormat::Jpeg,
            _ => ImageFormat::Png,
        };
        self.load_file(path, target)
    }

    fn load_file(&mut self, path: PathBuf, target: ImageFormat) -> Task<Msg> {
        if !path.is_absolute() {
            self.notice = tr("请粘贴图片的完整路径，或将图片拖到这里").into();
            return Task::none();
        }
        let source = path.clone();
        self.start_load(Some(path), target, move || read_file(&source))
    }

    pub fn captured(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        match result {
            Ok(bytes) => self.start_load(None, ImageFormat::Png, move || Ok(bytes)),
            Err(message) => {
                self.notice = message;
                Task::none()
            }
        }
    }

    /// 截图页进入识别或转换时复用原图。换成文件或主动清空后解除返回关系。
    pub(crate) fn open_screenshot(&mut self, png: Vec<u8>) -> Task<Msg> {
        self.from_screenshot = true;
        self.captured(Ok(png))
    }

    pub(crate) fn previous_screenshot(&self) -> Option<Arc<Vec<u8>>> {
        if !self.from_screenshot || self.job.is_some() {
            return None;
        }
        Some(Arc::clone(&self.preview.as_ref()?.source))
    }

    fn start_load(
        &mut self,
        path: Option<PathBuf>,
        target: ImageFormat,
        read: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
    ) -> Task<Msg> {
        if self.batch.is_some() || self.job == Some(Job::Exporting) {
            return Task::none();
        }
        // 下一张图片解码完成后再替换预览，失败仍能使用原图与先前的识别结果。
        self.token += 1;
        self.recognizing = false;
        self.notice.clear();
        self.job = Some(Job::Loading(target));
        let token = self.token;
        blocking(move || load(read()?), move |r| Msg::Loaded(token, path, r))
    }

    fn loaded(
        &mut self,
        path: Option<PathBuf>,
        target: ImageFormat,
        result: Result<Preview, String>,
    ) -> Task<Msg> {
        self.job = None;
        match result {
            Ok(p) => {
                self.from_screenshot &= path.is_none();
                self.max = p.size.0.max(p.size.1).to_string();
                self.out = suggested_output(path.as_deref(), target);
                self.path = path
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.preview = Some(p);
                self.ocr_error.clear();
                self.result.clear();
                if self.ocr {
                    return self.update(Msg::Recognize);
                }
            }
            Err(error) if self.preview.is_some() => {
                self.notice = trf!("仍保留上一张图片。{}", error);
            }
            Err(error) => self.notice = error,
        }
        Task::none()
    }

    fn set_format(&mut self, format: ImageFormat) {
        let mut path = clean_path(&self.out);
        if path.file_name().is_none() {
            self.notice = tr("请先填写文件名").into();
            return;
        }
        let extension = match format {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            _ => return,
        };
        path.set_extension(extension);
        self.out = path.to_string_lossy().into_owned();
        self.notice.clear();
    }

    fn max_edge(&self) -> Option<u32> {
        self.max
            .trim()
            .parse()
            .ok()
            .filter(|n| (1..=32768).contains(n))
    }

    fn start_export(&mut self) -> Task<Msg> {
        let Some(img) = self.preview.clone() else {
            return Task::none();
        };
        let Some(max) = self.max_edge() else {
            self.notice = tr("最长边应为 1 至 32768 像素").into();
            return Task::none();
        };
        let output = clean_path(&self.out);
        self.job = Some(Job::Exporting);
        self.notice.clear();
        let token = self.token;
        blocking(
            move || export(&img, &output, max),
            move |r| Msg::Exported(token, r),
        )
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        if self.batch.is_some() {
            return self.update_batch(msg);
        }
        let token = self.token;
        match msg {
            Msg::Done(id, result) if id == token && self.recognizing => {
                self.recognizing = false;
                match result {
                    Ok(value) => self.result = value,
                    Err(e) => self.ocr_error = e,
                }
            }
            Msg::Loaded(id, path, result) if id == token => {
                if let Some(Job::Loading(target)) = self.job {
                    return self.loaded(path, target, result);
                }
            }
            Msg::Exported(id, result) if id == token && self.job == Some(Job::Exporting) => {
                self.job = None;
                self.notice = result.unwrap_or_else(|e| e);
            }
            _ if self.job.is_some() => {}
            Msg::Switch => {
                self.ocr = !self.ocr;
                self.notice.clear();
                if self.ocr && self.result.is_empty() && self.ocr_error.is_empty() {
                    return self.update(Msg::Recognize);
                }
            }
            Msg::Clear => self.reset(self.ocr),
            Msg::Path(s) => {
                self.notice.clear();
                if self.preview.is_some() && !s.is_empty() {
                    self.notice = tr("按回车或点击「打开」替换当前图片。").into();
                }
                self.path = s;
            }
            Msg::Load => return self.dropped(clean_path(&self.path)),
            Msg::Output(s) => {
                self.notice.clear();
                self.out = s;
            }
            Msg::Size(s) => {
                self.notice.clear();
                self.max = s;
            }
            Msg::OriginalSize => {
                if let Some(p) = &self.preview {
                    self.notice.clear();
                    self.max = p.size.0.max(p.size.1).to_string();
                }
            }
            Msg::Format(format) => self.set_format(format),
            Msg::Export if !self.ocr => return self.start_export(),
            Msg::Recognize if self.ocr && !self.recognizing => {
                if let Some(img) = &self.preview {
                    self.notice.clear();
                    self.ocr_error.clear();
                    self.recognizing = true;
                    return Task::perform(recognize(Arc::clone(&img.source)), move |r| {
                        Msg::Done(token, r)
                    });
                }
            }
            Msg::Copy if self.copy_action().is_some() => {
                self.notice = rtools_clipboard::copy_text(&self.result)
                    .map(|_| tr("已复制").to_owned())
                    .unwrap_or_else(|e| e)
            }
            _ => {}
        }
        Task::none()
    }
}
