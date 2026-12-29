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
                self.busy = false;
                match result {
                    Ok(text) => {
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
            Msg::RevealQr if reader.sensitive => {
                reader.hidden = !reader.hidden;
                self.preview = if reader.hidden {
                    Content::new()
                } else {
                    Content::with_text(&self.output.text)
                };
            }
            Msg::GenerateQr if !reader.sensitive && !self.output.text.is_empty() => {
                let text = std::mem::take(&mut self.output.text);
                return self.open("qr-code", &text);
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn drop_qr(&mut self, path: PathBuf) -> Task<Msg> {
        if self.reader.is_some() && self.busy {
            return Task::none();
        }
        self.enter_reader();
        if let Some(reader) = &mut self.reader {
            reader.path = path.to_string_lossy().into_owned();
        }
        self.start_read(move || {
            if !path.is_absolute() || !path.is_file() {
                return Err(tr("请拖入 PNG、JPEG 图片或输入完整路径").into());
            }
            let bytes = crate::pictures::read_file(&path)?;
            rtools_tools::read_qr_png_or_jpeg(&bytes)
        })
    }

    pub(super) fn capture_qr(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        match result {
            Ok(bytes) => self.scan_image(Arc::new(bytes)),
            Err(error) => {
                self.feedback = Some(Err(error));
                Task::none()
            }
        }
    }

    fn scan_image(&mut self, bytes: Arc<Vec<u8>>) -> Task<Msg> {
        self.enter_reader();
        self.start_read(move || rtools_tools::read_qr_png_or_jpeg(&bytes))
    }

    fn start_read(
        &mut self,
        read: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> Task<Msg> {
        self.busy = true;
        let ticket = self.revision;
        blocking(read, move |result| Msg::QrRead(ticket, result))
    }

    /// 从截图页识码时保留同一份原图，识别失败也能立即回去保存或提取文字。
    pub(crate) fn read_screenshot(&mut self) -> Option<Task<Msg>> {
        let bytes = self.screenshot_bytes()?;
        let original = std::mem::take(&mut self.output);
        self.close();
        self.id = "qr-code".into();
        let task = self.scan_image(bytes);
        self.reader.as_mut()?.screenshot = Some(original);
        Some(task)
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
        if self.reader.as_ref().is_some_and(|reader| reader.hidden) {
            return false;
        }
        self.output.image.is_some() || !self.output.text.is_empty()
    }
}
