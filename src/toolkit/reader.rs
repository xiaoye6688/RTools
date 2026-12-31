//! 识别图片是独立的本地操作，不把链接交给系统打开，也不写入历史。
use super::{Msg, Output, Panel};
use crate::task::blocking;
use iced::{
    Task,
    widget::{operation, text_editor::Content},
};
use rtools_i18n::tr;
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub(super) struct Reader {
    pub path: String,
    pub screenshot: Option<Output>,
    pub hidden: bool,
    pub sensitive: bool,
}

impl Panel {
    pub(crate) fn recognized_qr(&self) -> Option<&str> {
        (self.reader.is_some() && !self.busy && self.copy_ready())
            .then_some(self.output.text.as_str())
    }

    pub(crate) fn private_qr(&self) -> bool {
        self.has_wifi_password() || self.reader.as_ref().is_some_and(|reader| reader.sensitive)
    }

    fn enter_reader(&mut self) {
        self.invalidate();
        self.extra.clear();
        self.wifi.system_password = false;
        self.inputs[0].pending = None;
        self.reader = Some(Reader::default());
    }

    pub(super) fn update_reader(&mut self, msg: Msg) -> Task<Msg> {
        if self.id != "qr-code" {
            return Task::none();
        }
        if matches!(msg, Msg::ReadQr) && self.reader.is_none() {
            self.enter_reader();
            return operation::focus("qr-path");
        }
        if let Msg::QrScanned(ticket, path, result) = msg {
            if self.busy && ticket == self.revision {
                // 仅在识别成功后切换页面。重试失败时保留原有结果和隐藏状态。
                if result.is_ok() {
                    self.enter_reader();
                    if let (Some(path), Some(reader)) = (path, &mut self.reader) {
                        reader.path = path;
                    }
                }
                self.finish_read(result);
            }
            return Task::none();
        }
        let Some(reader) = &mut self.reader else {
            return Task::none();
        };
        match msg {
            Msg::Clear => self.enter_reader(),
            Msg::QrPath(path) if !self.busy => {
                reader.path = path;
                reader.sensitive = false;
                reader.hidden = false;
                self.invalidate();
            }
            Msg::LoadQr if !self.busy => {
                let path = PathBuf::from(reader.path.trim().trim_matches('"'));
                return self.drop_qr(path);
            }
            Msg::QrRead(ticket, result) if self.busy && ticket == self.revision => {
                self.finish_read(result);
            }
            Msg::RevealQr if reader.sensitive => {
                reader.hidden = !reader.hidden;
                self.preview = if reader.hidden {
                    Content::new()
                } else {
                    Content::with_text(&self.output.text)
                };
            }
            Msg::GenerateQr if !self.busy && !reader.sensitive && !self.output.text.is_empty() => {
                let text = std::mem::take(&mut self.output.text);
                return self.open("qr-code", &text);
            }
            _ => {}
        }
        Task::none()
    }

    fn finish_read(&mut self, result: Result<String, String>) {
        self.busy = false;
        match result {
            Ok(text) => {
                let Some(reader) = &mut self.reader else {
                    return;
                };
                // 无线网络配置可能包含密码，不在刚识别时明文展示或复制。
                reader.sensitive = text
                    .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("WIFI:"));
                reader.hidden = reader.sensitive;
                if !reader.hidden {
                    self.preview = Content::with_text(&text);
                }
                self.output.text = text;
            }
            Err(error) => self.feedback = Some(Err(error)),
        }
    }

    pub(super) fn drop_qr(&mut self, path: PathBuf) -> Task<Msg> {
        if (self.reader.is_some() && self.busy) || self.saving || self.save_path.is_some() {
            return Task::none();
        }
        self.scan_new(Some(path.to_string_lossy().into_owned()), move || {
            if !path.is_absolute() || !path.is_file() {
                return Err(tr("请拖入 PNG、JPEG 图片或输入完整路径").into());
            }
            let bytes = crate::pictures::read_file(&path)?;
            rtools_tools::read_qr_png_or_jpeg(&bytes)
        })
    }

    pub(super) fn capture_qr(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        match result {
            Ok(bytes) => self.scan_new(None, move || rtools_tools::read_qr_png_or_jpeg(&bytes)),
            Err(error) => {
                self.feedback = Some(Err(error));
                Task::none()
            }
        }
    }

    fn scan_new(
        &mut self,
        path: Option<String>,
        read: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> Task<Msg> {
        // 文件与截图都先尝试解码，成功后再替换原页面及其输入。
        self.revision += 1;
        self.feedback = None;
        self.wifi.pending = None;
        self.inputs[0].pending = None;
        self.busy = true;
        let ticket = self.revision;
        blocking(read, move |result| Msg::QrScanned(ticket, path, result))
    }

    /// 从截图页识码时保留同一份原图，识别失败也能立即回去保存或提取文字。
    pub(crate) fn read_screenshot(&mut self) -> Option<Task<Msg>> {
        self.screenshot_bytes()?;
        let original = std::mem::take(&mut self.output);
        self.read_captured_qr(original)
    }

    /// 从选区工具栏直接识码，无有效图片时保持当前面板不变。
    pub(crate) fn read_captured_qr(&mut self, original: Output) -> Option<Task<Msg>> {
        let bytes = Arc::clone(&original.image.as_ref()?.1);
        self.close();
        self.id = "qr-code".into();
        self.enter_reader();
        self.reader.as_mut()?.screenshot = Some(original);
        self.busy = true;
        let ticket = self.revision;
        Some(blocking(
            move || rtools_tools::read_qr_png_or_jpeg(&bytes),
            move |result| Msg::QrRead(ticket, result),
        ))
    }

    pub(crate) fn restore_screenshot(&mut self) -> bool {
        let Some(original) = self.reader.as_mut().and_then(|r| r.screenshot.take()) else {
            return false;
        };
        self.close();
        self.id = "screenshot".into();
        self.output = original;
        true
    }

    pub(crate) fn screenshot_bytes(&self) -> Option<Arc<Vec<u8>>> {
        if self.id != "screenshot" || self.saving || self.save_path.is_some() {
            return None;
        }
        self.output
            .image
            .as_ref()
            .map(|(_, bytes)| Arc::clone(bytes))
    }

    pub(super) fn copy_ready(&self) -> bool {
        if self.busy || self.reader.as_ref().is_some_and(|reader| reader.hidden) {
            return false;
        }
        self.output.image.is_some() || !self.output.text.is_empty()
    }
}
