//! Native workbench for the built-in conversion, comparison and screen tools.

mod codec;
mod export;
mod files;
mod modes;
mod reader;
mod update;
mod view;
mod wifi;

use crate::task::blocking;
use files::read_file;
pub(crate) use files::save_png_path;
use iced::{
    Color, Task,
    widget::{
        image as picture, operation,
        text_editor::{Action, Content, Motion},
    },
};
use rtools_i18n::{tr, trf};
use rtools_tools::{color_rgba, qr_png_for, run};
use std::{path::PathBuf, sync::Arc, time::Duration};

const MAX_INPUT: usize = 1024 * 1024;
const LIVE_LIMIT: usize = 32 * 1024;
const PREVIEW_LIMIT: usize = 64 * 1024;
const INPUT_IDS: [&str; 2] = ["tool-input", "tool-compare"];

#[derive(Default)]
struct Input {
    content: Content,
    name: Option<String>,
    pending: Option<u64>,
}

impl Input {
    fn replace(&mut self, value: &str, name: Option<String>) {
        self.content = Content::with_text(value);
        if name.is_none() {
            self.content.perform(Action::Move(Motion::DocumentEnd));
        }
        self.name = name;
        self.pending = None;
    }

    fn vacant(&self) -> bool {
        self.pending.is_none() && self.name.is_none() && self.content.is_empty()
    }

    fn can_paste(&self, value: &str) -> bool {
        let selected = self.content.selection().map_or(0, |s| s.len());
        self.content.text().len().saturating_sub(selected) + value.len() <= MAX_INPUT
    }
}

#[derive(Clone, Default)]
pub struct Output {
    text: String,
    swatch: Option<Color>,
    parts: Vec<(String, String)>,
    // Keep original PNG bytes for the clipboard. Only the preview may be downscaled.
    image: Option<(picture::Handle, Arc<Vec<u8>>)>,
}

impl Output {
    fn system_summary(text: String) -> Self {
        Self {
            parts: text
                .lines()
                .map(|line| (String::new(), line.to_owned()))
                .collect(),
            text,
            ..Self::default()
        }
    }

    fn generate(id: &str, input: &str, extra: &str, mode: usize) -> Result<Self, String> {
        if id == "system-info" {
            return Ok(Self::system_summary(rtools_utilities::system_info()));
        }
        if id == "qr-code" {
            // Asking for the textual QR summary would encode the payload a second time.
            return Self::png(qr_png_for(input, extra, mode)?, false);
        }
        if id == "timestamp" && matches!(mode, 0 | 5) {
            let summary = rtools_tools::timestamp_summary(input, extra, mode == 5)?;
            return Ok(Self {
                text: summary.text,
                parts: summary.fields,
                ..Self::default()
            });
        }
        let text = run(id, input, extra, mode)?;
        let parts = if id == "color-picker" && mode == 0 {
            rtools_tools::modes(id)[1..=5]
                .iter()
                .zip(text.lines())
                .map(|(name, value)| ((*name).to_owned(), value.to_owned()))
                .collect()
        } else {
            Vec::new()
        };
        let swatch = if id == "color-picker" {
            color_rgba(input).map(|[r, g, b, a]| Color::from_rgba8(r, g, b, f32::from(a) / 255.0))
        } else {
            None
        };
        Ok(Self {
            text,
            swatch,
            parts,
            image: None,
        })
    }

    pub(crate) fn png(bytes: Vec<u8>, thumbnail: bool) -> Result<Self, String> {
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|_| tr("无法读取图片").to_owned())?;
        let size = trf!(
            "{} × {} 像素 · {} KiB",
            decoded.width(),
            decoded.height(),
            bytes.len().div_ceil(1024)
        );
        let preview = if thumbnail && (decoded.width() > 1440 || decoded.height() > 720) {
            decoded.thumbnail(1440, 720)
        } else {
            decoded
        };
        let handle = picture::Handle::from_rgba(
            preview.width(),
            preview.height(),
            preview.into_rgba8().into_raw(),
        );
        Ok(Self {
            text: size,
            image: Some((handle, Arc::new(bytes))),
            ..Self::default()
        })
    }
}

#[derive(Default)]
pub struct Panel {
    id: String,
    mode: usize,
    inputs: [Input; 2],
    extra: String,
    wifi: wifi::State,
    reader: Option<reader::Reader>,
    output: Output,
    preview: Content,
    revision: u64,
    next_drop: usize,
    busy: bool,
    copying: Option<u64>,
    save_path: Option<String>,
    saving: bool,
    feedback: Option<Result<String, String>>,
}

#[derive(Clone)]
pub enum Msg {
    PickColor,
    ScreenshotTo(&'static str),
    OpenMonitor,
    ClearSide(usize),
    SwapColors,
    CopyPart(usize),
    ReadQr,
    QrPath(String),
    LoadQr,
    QrRead(u64, Result<String, String>),
    QrScanned(u64, Option<String>, Result<String, String>),
    RevealQr,
    GenerateQr,
    Capture(bool),
    Mode(usize),
    Edit(usize, Action),
    Select(Action),
    Extra(String),
    NetworkName(String),
    ReadNetwork,
    ReadPassword,
    WifiReady(u64, Result<String, String>),
    Paste(usize),
    Loaded(usize, u64, Option<String>, Result<String, String>),
    Swap,
    Clear,
    Keypad(&'static str),
    Example(&'static str),
    Reuse,
    Reverse,
    Tab(bool),
    Run,
    Timer(u64),
    Ready(u64, Result<Output, String>),
    Copy,
    Copied(u64, Result<(), String>),
    SaveAs,
    Path(String),
    CancelSave,
    Save,
    Saved(u64, Result<String, String>),
}

// Messages may contain a Wi-Fi password, a key, clipboard data or a full screenshot.
impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("toolkit::Msg")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

impl Panel {
    /// 以固定样本检查按行显示与复制入口，截图不包含本机硬件配置。
    pub(crate) fn smoke_system_info(&mut self) -> Task<Msg> {
        assert_eq!(self.id, "system-info");
        let text = "操作系统    示例系统\n处理器    8 个逻辑核心\n物理内存    16 GiB";
        self.update(Msg::Ready(
            self.revision,
            Ok(Output::system_summary(text.into())),
        ))
    }

    // Drop pasted content, private arguments and screenshots along with the old panel.
    // Tickets survive tool switches so a previous tool cannot write into a new one.
    pub fn close(&mut self) {
        *self = Self {
            revision: self.revision + 1,
            ..Self::default()
        };
    }

    pub fn open(&mut self, id: &str, query: &str) -> Task<Msg> {
        self.close();
        self.id = id.to_owned();
        if id == "crypto-tool" {
            self.mode = codec::BASE64_ENCODE;
        }
        match id {
            "screenshot" => Task::none(),
            "system-info" => self.compute(false),
            _ => {
                if query.len() > MAX_INPUT {
                    self.feedback = Some(Err(tr("输入不能超过 1 MiB").into()));
                    return operation::focus(INPUT_IDS[0]);
                }
                self.inputs[0].replace(query, None);
                Task::batch([operation::focus(INPUT_IDS[0]), self.compute(true)])
            }
        }
    }

    pub fn picked(&mut self, result: Result<String, String>) -> Task<Msg> {
        if self.id != "color-picker" {
            return Task::none();
        }
        match result {
            Ok(color) => {
                self.inputs[0].replace(&color, None);
                Task::batch([operation::focus(INPUT_IDS[0]), self.compute(false)])
            }
            Err(error) => {
                self.feedback = Some(Err(error));
                Task::none()
            }
        }
    }

    pub fn captured(&mut self, result: Result<Vec<u8>, String>) -> Task<Msg> {
        if self.id == "qr-code" {
            return self.capture_qr(result);
        }
        if self.id != "screenshot" {
            return Task::none();
        }
        match result {
            Ok(bytes) => {
                self.invalidate();
                self.busy = true;
                let ticket = self.revision;
                blocking(
                    move || Output::png(bytes, true),
                    move |r| Msg::Ready(ticket, r),
                )
            }
            Err(error) => {
                self.feedback = Some(Err(error));
                Task::none()
            }
        }
    }

    pub fn dropped(&mut self, path: PathBuf) -> Task<Msg> {
        if self.id == "qr-code" {
            return self.drop_qr(path);
        }
        let index = match self.id.as_str() {
            "file-compare" => self
                .inputs
                .iter()
                .position(Input::vacant)
                .unwrap_or(self.next_drop),
            "json-format" | "crypto-tool" => 0,
            _ => return Task::none(),
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        // Reserve the side before starting I/O. Two files can finish in the opposite order.
        let ticket = self.reserve(index);
        blocking(
            move || read_file(path),
            move |r| Msg::Loaded(index, ticket, name, r),
        )
    }

    fn reserve(&mut self, index: usize) -> u64 {
        self.invalidate();
        self.inputs[index].pending = Some(self.revision);
        self.next_drop = 1 - index;
        self.revision
    }

    fn invalidate(&mut self) {
        self.revision += 1;
        self.wifi.pending = None;
        self.output = Output::default();
        self.preview = Content::new();
        self.feedback = None;
        self.busy = false;
        self.save_path = None;
        self.saving = false;
    }

    fn schedule(&mut self) -> Task<Msg> {
        self.invalidate();
        let ticket = self.revision;
        Task::perform(
            async { tokio::time::sleep(Duration::from_millis(210)).await },
            move |_| Msg::Timer(ticket),
        )
    }

    fn uuid_mode(&self) -> bool {
        self.id == "crypto-tool" && matches!(self.mode, 14 | 15)
    }

    fn compute(&mut self, automatic: bool) -> Task<Msg> {
        if self.reader.is_some() {
            return Task::none();
        }
        if self.inputs.iter().any(|field| field.pending.is_some()) {
            return Task::none();
        }
        self.invalidate();
        let input = self.inputs[0].content.text();
        let extra = if self.id == "file-compare" {
            self.inputs[1].content.text()
        } else {
            self.extra.clone()
        };
        if automatic {
            let use_empty = self.id == "timestamp"
                || self.uuid_mode()
                || (self.id == "file-compare" && !extra.is_empty());
            if (input.is_empty() && !use_empty)
                || (self.id == "qr-code" && self.mode == 1 && extra.is_empty())
            {
                return Task::none();
            }
            if self.id == "calculator"
                && self.mode < 2
                && input
                    .trim_end()
                    .ends_with(['+', '-', '−', '×', '*', '÷', '/', '^', '('])
            {
                return Task::none();
            }
            if input.len() + extra.len() > LIVE_LIMIT {
                self.feedback = Some(Ok(tr("内容较长，点击右上角按钮开始处理").into()));
                return Task::none();
            }
        }
        let (id, mode, ticket) = (self.id.clone(), self.mode, self.revision);
        self.busy = true;
        blocking(
            move || Output::generate(&id, &input, &extra, mode),
            move |r| Msg::Ready(ticket, r),
        )
    }
}

#[cfg(test)]
mod tests;
