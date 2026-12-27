//! Native workbench for the built-in conversion, comparison and screen tools.
use crate::style;
use iced::{
    Alignment, Color, Element, Fill, Task, Theme,
    keyboard::{Key, key::Named},
    widget::{
        button, column, container, image as picture, operation, pick_list, row, space, text,
        text_editor::{self, Action, Binding, Content, Edit, Motion},
        text_input,
    },
};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use ztools_tools::{color_rgba, hint, modes, qr_png_for, run};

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
    // Keep original PNG bytes for the clipboard. Only the preview may be downscaled.
    image: Option<(picture::Handle, Arc<Vec<u8>>)>,
}

impl Output {
    fn generate(id: &str, input: &str, extra: &str, mode: usize) -> Result<Self, String> {
        if id == "system-info" {
            return Ok(Self {
                text: ztools_utilities::system_info(),
                ..Self::default()
            });
        }
        if id == "qr-code" {
            // Asking for the textual QR summary would encode the payload a second time.
            return Self::png(qr_png_for(input, extra, mode)?, false);
        }
        let text = run(id, input, extra, mode)?;
        let swatch = if id == "color-picker" {
            color_rgba(input).map(|[r, g, b, a]| Color::from_rgba8(r, g, b, f32::from(a) / 255.0))
        } else {
            None
        };
        Ok(Self {
            text,
            swatch,
            image: None,
        })
    }

    fn png(bytes: Vec<u8>, thumbnail: bool) -> Result<Self, String> {
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|_| "无法读取图片".to_string())?;
        let size = format!(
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
    output: Output,
    preview: Content,
    revision: u64,
    next_drop: usize,
    busy: bool,
    save_path: Option<String>,
    saving: bool,
    feedback: Option<Result<String, String>>,
}

#[derive(Clone)]
pub enum Msg {
    PickColor,
    Capture(bool),
    Mode(usize),
    Edit(usize, Action),
    Select(Action),
    Extra(String),
    Paste(usize),
    Loaded(usize, u64, Option<String>, Result<String, String>),
    Swap,
    Clear,
    Keypad(&'static str),
    Example(&'static str),
    Reuse,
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

fn background<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
    done: impl FnOnce(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(job)
                .await
                .map_err(|_| "操作未完成，请重试".to_string())?
        },
        done,
    )
}

impl Panel {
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
        match id {
            "screenshot" => Task::none(),
            "system-info" => self.compute(false),
            _ => {
                if query.len() > MAX_INPUT {
                    self.feedback = Some(Err("输入不能超过 1 MiB".into()));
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
        if self.id != "screenshot" {
            return Task::none();
        }
        match result {
            Ok(bytes) => {
                self.invalidate();
                self.busy = true;
                let ticket = self.revision;
                background(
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
        background(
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
            if input.is_empty() && !use_empty {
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
                self.feedback = Some(Ok("内容较长，点击右上角按钮开始处理".into()));
                return Task::none();
            }
        }
        let (id, mode, ticket) = (self.id.clone(), self.mode, self.revision);
        self.busy = true;
        background(
            move || Output::generate(&id, &input, &extra, mode),
            move |r| Msg::Ready(ticket, r),
        )
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Mode(mode) => {
                if self.mode != mode {
                    self.mode = mode;
                    self.extra.clear();
                    return self.compute(true);
                }
            }
            Msg::Edit(index, action) => {
                if matches!(&action, Action::Edit(Edit::Paste(value)) if !self.inputs[index].can_paste(value))
                {
                    self.feedback = Some(Err("粘贴内容不能超过 1 MiB".into()));
                    return Task::none();
                }
                let edited = action.is_edit();
                let field = &mut self.inputs[index];
                field.content.perform(action);
                if edited {
                    field.pending = None;
                    field.name = None;
                    return self.schedule();
                }
            }
            Msg::Select(action) if !action.is_edit() => self.preview.perform(action),
            Msg::Extra(value) => {
                self.extra = value;
                return self.schedule();
            }
            Msg::Paste(index) => {
                let ticket = self.reserve(index);
                return background(ztools_clipboard::read_text, move |r| {
                    Msg::Loaded(index, ticket, None, r)
                });
            }
            Msg::Loaded(index, ticket, name, result)
                if self.inputs[index].pending == Some(ticket) =>
            {
                let field = &mut self.inputs[index];
                field.pending = None;
                match result {
                    Ok(value) if name.is_some() || field.can_paste(&value) => {
                        if name.is_some() {
                            field.replace(&value, name);
                        } else {
                            field
                                .content
                                .perform(Action::Edit(Edit::Paste(Arc::new(value))));
                            field.name = None;
                        }
                        // Preserve a failed companion import instead of comparing against stale text.
                        if self.feedback.as_ref().is_some_and(Result::is_err) {
                            return operation::focus(INPUT_IDS[index]);
                        }
                        return Task::batch([
                            operation::focus(INPUT_IDS[index]),
                            self.compute(true),
                        ]);
                    }
                    Ok(_) => self.feedback = Some(Err("输入不能超过 1 MiB".into())),
                    Err(error) => {
                        let label = if self.id == "file-compare" {
                            ["原始文本", "修改后"][index]
                        } else {
                            "输入"
                        };
                        self.feedback = Some(Err(format!("{label}读取失败，{error}")));
                    }
                }
            }
            Msg::Swap if self.inputs.iter().all(|field| field.pending.is_none()) => {
                self.inputs.swap(0, 1);
                self.next_drop = 1 - self.next_drop;
                return self.compute(true);
            }
            Msg::Clear => {
                self.inputs = Default::default();
                self.next_drop = 0;
                self.extra.clear();
                return Task::batch([operation::focus(INPUT_IDS[0]), self.compute(true)]);
            }
            Msg::Keypad(key) => {
                let edit = match key {
                    "退格" => Edit::Backspace,
                    _ => Edit::Paste(Arc::new(key.to_owned())),
                };
                let update = self.update(Msg::Edit(0, Action::Edit(edit)));
                return Task::batch([operation::focus(INPUT_IDS[0]), update]);
            }
            Msg::Example(value) => {
                self.inputs[0].replace(value, None);
                return Task::batch([operation::focus(INPUT_IDS[0]), self.compute(true)]);
            }
            Msg::Reuse => {
                if self.output.text.len() > MAX_INPUT {
                    self.feedback = Some(Err("结果超过 1 MiB，请直接复制".into()));
                } else {
                    self.inputs[0].replace(&self.output.text, None);
                    return Task::batch([operation::focus(INPUT_IDS[0]), self.compute(true)]);
                }
            }
            Msg::Tab(true) => return operation::focus_previous(),
            Msg::Tab(false) => return operation::focus_next(),
            Msg::Run if !self.busy => return self.compute(false),
            Msg::Timer(ticket) if ticket == self.revision => return self.compute(true),
            Msg::Ready(ticket, result) if ticket == self.revision => {
                self.busy = false;
                match result {
                    Ok(output) => {
                        if output.image.is_none() {
                            let n = output
                                .text
                                .floor_char_boundary(PREVIEW_LIMIT.min(output.text.len()));
                            self.preview = Content::with_text(&output.text[..n]);
                            if n < output.text.len() {
                                self.feedback =
                                    Some(Ok("仅显示前 64 KiB，复制时包含完整结果".into()));
                            }
                        }
                        self.output = output;
                    }
                    Err(error) => self.feedback = Some(Err(error)),
                }
            }
            Msg::Copy => {
                let ticket = self.revision;
                let value = self.output.clone();
                return background(
                    move || match value.image {
                        Some((_, bytes)) => ztools_clipboard::copy_png(&bytes),
                        None => ztools_clipboard::copy_text(&value.text),
                    },
                    move |r| Msg::Copied(ticket, r),
                );
            }
            Msg::Copied(ticket, result) if ticket == self.revision => {
                self.feedback = Some(result.map(|_| "已复制到剪贴板".into()));
            }
            Msg::SaveAs if self.output.image.is_some() && !self.saving => {
                let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                let name = format!("ZTools-{}-{}.png", self.id, now.as_millis());
                self.save_path = Some(
                    std::env::var_os(home)
                        .map(|dir| PathBuf::from(dir).join("Pictures").join(name))
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                self.feedback = None;
                return Task::batch([
                    operation::focus("tool-save"),
                    operation::select_all("tool-save"),
                ]);
            }
            Msg::Path(value) if self.save_path.is_some() => self.save_path = Some(value),
            Msg::CancelSave => {
                self.save_path = None;
                self.feedback = None;
            }
            Msg::Save if !self.saving => {
                if let (Some(path), Some((_, png))) = (&self.save_path, &self.output.image) {
                    let (path, bytes, ticket) = (path.clone(), Arc::clone(png), self.revision);
                    self.saving = true;
                    self.feedback = None;
                    return background(
                        move || save_png(&path, &bytes),
                        move |r| Msg::Saved(ticket, r),
                    );
                }
            }
            Msg::Saved(ticket, result) if ticket == self.revision => {
                self.saving = false;
                if result.is_ok() {
                    self.save_path = None;
                }
                self.feedback = Some(result);
            }
            _ => {}
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let body = match self.id.as_str() {
            "screenshot" => column![
                row![
                    action("区域截图", Msg::Capture(true)).style(style::primary),
                    action("全屏截图", Msg::Capture(false)),
                    space().width(Fill),
                    text(self.output.text.as_str())
                        .size(13)
                        .style(style::secondary),
                    self.copy_button(),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                self.image_view("选择截图方式后，启动器会暂时隐藏"),
            ],
            "system-info" => column![
                row![
                    heading("设备信息"),
                    space().width(Fill),
                    action("刷新", Msg::Run),
                    self.copy_button(),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                self.output_text(),
            ],
            "file-compare" => column![
                self.toolbar(),
                row![self.input(0), self.input(1)].spacing(10).height(Fill),
                self.output(),
            ],
            "calculator" => column![
                self.toolbar(),
                row![self.input(0), self.output()].spacing(12).height(133),
                row![self.keypad(), self.examples()]
                    .spacing(12)
                    .height(Fill),
            ],
            _ => column![
                self.toolbar(),
                row![self.input(0), self.output()].spacing(12).height(Fill),
            ],
        };
        let body = if let Some(path) = &self.save_path
            && !self.saving
        {
            body.push(
                row![
                    text_input("输入 PNG 文件的完整保存路径", path)
                        .id("tool-save")
                        .padding([6, 8])
                        .size(14)
                        .on_input(Msg::Path)
                        .on_submit(Msg::Save),
                    action("取消", Msg::CancelSave),
                    action("保存", Msg::Save).style(style::primary),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
        } else {
            body
        };
        container(body.push(self.status()).spacing(9))
            .padding([9, 14])
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn toolbar(&self) -> Element<'_, Msg> {
        let options = modes(&self.id);
        let mut bar = row![
            pick_list(options, options.get(self.mode).copied(), move |selected| {
                Msg::Mode(options.iter().position(|s| *s == selected).unwrap_or(0))
            })
            .padding([6, 10])
            .text_size(14)
            .width(160)
            .style(|theme: &Theme, status| {
                let p = style::palette(theme);
                let border = match status {
                    pick_list::Status::Active => p.border,
                    pick_list::Status::Hovered => p.muted,
                    pick_list::Status::Opened { .. } => style::ACCENT,
                };
                pick_list::Style {
                    text_color: p.fg,
                    placeholder_color: p.muted,
                    handle_color: p.subtle,
                    background: p.field.into(),
                    border: style::border(border, 8.0),
                }
            }),
        ]
        .align_y(Alignment::Center)
        .spacing(8);
        let argument = match (self.id.as_str(), self.mode) {
            ("timestamp", 0 | 5) => Some(("目标时区，如 Asia/Shanghai（可选）", false)),
            ("color-picker", 6) => Some(("背景色，默认 #FFFFFF", false)),
            ("qr-code", 1) => Some(("Wi-Fi 密码", true)),
            ("crypto-tool", 12 | 13) => Some(("HMAC 密钥", true)),
            _ => None,
        };
        if let Some((placeholder, secret)) = argument {
            bar = bar.push(
                text_input(placeholder, &self.extra)
                    .secure(secret)
                    .on_input(Msg::Extra)
                    .on_submit(Msg::Run)
                    .padding([6, 9])
                    .size(14)
                    .width(Fill),
            );
        } else {
            bar = bar.push(space().width(Fill));
        }
        if self.id == "file-compare" {
            let idle = self.inputs.iter().all(|field| field.pending.is_none());
            bar = bar.push(action("交换两侧", Msg::Swap).on_press_maybe(idle.then_some(Msg::Swap)));
        }
        if self.id == "color-picker" {
            bar = bar.push(action("屏幕取色", Msg::PickColor));
        }
        let command = match self.id.as_str() {
            "calculator" if self.mode >= 2 => "转换",
            "calculator" => "计算",
            "qr-code" => "生成",
            "file-compare" => "对比",
            "crypto-tool" if self.uuid_mode() => "生成",
            "json-format" | "crypto-tool" => "运行",
            "timestamp" if self.inputs[0].content.is_empty() => "刷新",
            _ => "转换",
        };
        bar.push(action("清空", Msg::Clear))
            .push(
                action(command, Msg::Run)
                    .on_press_maybe(
                        (!self.busy && self.inputs.iter().all(|i| i.pending.is_none()))
                            .then_some(Msg::Run),
                    )
                    .style(style::primary),
            )
            .into()
    }

    fn keypad(&self) -> Element<'static, Msg> {
        let rows = if self.mode < 2 {
            [
                &["7", "8", "9", "÷", "退格"][..],
                &["4", "5", "6", "×", "("],
                &["1", "2", "3", "−", ")"],
                &["0", ".", "π", "+", "="],
            ]
        } else {
            [
                &["7", "8", "9", "退格"][..],
                &["4", "5", "6", "清空"],
                &["1", "2", "3", "-"],
                &["0", "00", ".", "="],
            ]
        };
        let mut grid = column![].spacing(6).width(Fill).height(Fill);
        for keys in rows {
            let mut line = row![].spacing(6).height(Fill);
            for &key in keys {
                let label = text(key).size(if key.chars().count() > 1 { 14 } else { 17 });
                let button = button(container(label).center(Fill))
                    .padding(0)
                    .height(Fill)
                    .width(Fill);
                line = line.push(match key {
                    "=" => button.style(style::primary).on_press(Msg::Run),
                    "清空" => button.style(key_style).on_press(Msg::Clear),
                    _ => button.style(key_style).on_press(Msg::Keypad(key)),
                });
            }
            grid = grid.push(line);
        }
        grid.into()
    }

    fn examples(&self) -> Element<'static, Msg> {
        let examples = match self.mode {
            0 => [
                ("函数", "sqrt(144) + 2^3"),
                ("单位", "5斤转公斤"),
                ("日期", "2024-01-31 + 1 个月"),
                ("进制", "255 to hex"),
            ],
            1 => [
                ("正弦", "sin(30)"),
                ("余弦", "cos(60)"),
                ("正切", "tan(45)"),
                ("开方", "sqrt(3^2 + 4^2)"),
            ],
            _ => [
                ("金额", "12345.67"),
                ("整数", "102400"),
                ("小数", "0.05"),
                ("中文", "一万二千三百四十五点六七"),
            ],
        };
        let mut list = column![heading("快捷示例")]
            .spacing(4)
            .width(Fill)
            .height(Fill);
        for (label, sample) in examples {
            let content = row![
                text(label).size(13).style(style::secondary).width(50),
                text(sample).size(14),
            ]
            .align_y(Alignment::Center);
            list = list.push(
                button(container(content).center_y(Fill))
                    .width(Fill)
                    .height(Fill)
                    .padding([0, 10])
                    .style(style::selectable(false))
                    .on_press(Msg::Example(sample)),
            );
        }
        list.into()
    }

    fn input(&self, index: usize) -> Element<'_, Msg> {
        let field = &self.inputs[index];
        let (label, placeholder) = match (self.id.as_str(), index) {
            ("file-compare", 0) => ("原始文本", "粘贴原始文本或拖入文件"),
            ("file-compare", _) => ("修改后", "粘贴修改后文本或拖入文件"),
            ("qr-code", _) if self.mode != 0 => ("网络名称", "输入 Wi-Fi 名称（SSID）"),
            ("crypto-tool", _) if self.uuid_mode() => ("生成数量", "输入 1 到 1000，默认为 1"),
            ("calculator", _) if self.mode >= 2 => {
                ("数字", "如 12345.67 或 一万二千三百四十五点六七")
            }
            ("calculator", _) => ("算式", hint(&self.id)),
            _ => ("输入", hint(&self.id)),
        };
        let mut header = row![heading(label)].spacing(8).align_y(Alignment::Center);
        if self.id == "json-format" && field.vacant() {
            header = header.push(action(
                "填入示例",
                Msg::Example(r#"{"name":"ZTools","enabled":true,"tools":["计算器","时间戳"]}"#),
            ));
        }
        if let Some(name) = field.name.as_deref() {
            let mut short = name.chars().take(13).collect::<String>();
            if short.len() < name.len() {
                short.push('…');
            }
            header = header.push(text(short).size(12).style(style::secondary));
        }
        let single_line = matches!(
            self.id.as_str(),
            "calculator" | "color-picker" | "timestamp"
        ) || self.uuid_mode()
            || (self.id == "qr-code" && self.mode != 0);
        let editor = iced::widget::text_editor(&field.content)
            .id(INPUT_IDS[index])
            .placeholder(placeholder)
            .size(14)
            .padding(10)
            .height(Fill)
            .on_action(move |event| Msg::Edit(index, event))
            .key_binding(move |key| {
                if matches!(key.status, text_editor::Status::Focused { .. }) {
                    match key.key.as_ref() {
                        Key::Named(Named::Enter) if key.modifiers.command() || single_line => {
                            return Some(Binding::Custom(Msg::Run));
                        }
                        Key::Named(Named::Tab) => {
                            return Some(Binding::Custom(Msg::Tab(key.modifiers.shift())));
                        }
                        _ => {}
                    }
                }
                Binding::from_key_press(key)
            })
            .style(editor_style);
        column![
            header
                .push(space().width(Fill))
                .push(action("粘贴", Msg::Paste(index))),
            editor,
        ]
        .width(Fill)
        .height(Fill)
        .spacing(5)
        .into()
    }

    fn output(&self) -> Element<'_, Msg> {
        let label = match self.id.as_str() {
            "file-compare" => "差异",
            "qr-code" => "预览",
            _ => "结果",
        };
        let mut header = row![heading(label), space().width(Fill)]
            .align_y(Alignment::Center)
            .spacing(6);
        let reusable = matches!(
            (self.id.as_str(), self.mode),
            ("json-format", 0 | 1 | 3..=5) | ("crypto-tool", 4..=11)
        );
        if reusable && !self.output.text.is_empty() {
            header = header.push(action("用作输入", Msg::Reuse));
        }
        let mut result = column![header.push(self.copy_button())]
            .width(Fill)
            .height(Fill)
            .spacing(5);
        if let Some(color) = self.output.swatch {
            result = result.push(
                container(space())
                    .width(Fill)
                    .height(58)
                    .style(move |theme| {
                        container::Style::default()
                            .background(color)
                            .border(style::border(style::palette(theme).border, 8.0))
                    }),
            );
        }
        if self.id == "qr-code" {
            result = result.push(self.image_view("输入后自动生成二维码"));
            if self.output.image.is_some() {
                result = result.push(
                    text(self.output.text.as_str())
                        .size(12)
                        .style(style::secondary),
                );
            }
        } else {
            result = result.push(self.output_text());
        }
        result.into()
    }

    fn output_text(&self) -> Element<'_, Msg> {
        // Keep native selection, keyboard shortcuts and scrolling, but reject edits.
        iced::widget::text_editor(&self.preview)
            .placeholder(if self.busy {
                "处理中…"
            } else {
                "结果将在这里显示"
            })
            .size(if self.id == "calculator" && !self.output.text.is_empty() {
                20
            } else {
                14
            })
            .padding(10)
            .height(Fill)
            .style(editor_style)
            .on_action(Msg::Select)
            .into()
    }

    fn image_view(&self, empty: &'static str) -> Element<'_, Msg> {
        if let Some((handle, _)) = &self.output.image {
            let qr = self.id == "qr-code";
            let image = picture(handle.clone())
                .width(Fill)
                .height(Fill)
                .filter_method(if qr {
                    picture::FilterMethod::Nearest
                } else {
                    picture::FilterMethod::Linear
                });
            container(image)
                .padding(6)
                .center(Fill)
                .style(move |theme| {
                    let frame = style::card(theme);
                    if qr {
                        frame.background(Color::WHITE)
                    } else {
                        frame
                    }
                })
                .into()
        } else {
            container(
                text(if self.busy { "处理中…" } else { empty })
                    .size(14)
                    .style(style::secondary),
            )
            .center(Fill)
            .style(style::card)
            .into()
        }
    }

    fn copy_button(&self) -> Element<'_, Msg> {
        let image = matches!(self.id.as_str(), "qr-code" | "screenshot");
        let ready = if image {
            self.output.image.is_some()
        } else {
            !self.output.text.is_empty()
        };
        let copy = action(
            if image {
                "复制图片"
            } else {
                "复制结果"
            },
            Msg::Copy,
        )
        .on_press_maybe(ready.then_some(Msg::Copy))
        .style(button::subtle);
        if image && ready && self.save_path.is_none() {
            row![action("另存为", Msg::SaveAs), copy].spacing(6).into()
        } else {
            copy.into()
        }
    }

    fn status(&self) -> Element<'_, Msg> {
        if let Some(result) = &self.feedback {
            return match result {
                Err(message) => text(message.as_str()).size(13).style(text::danger).into(),
                Ok(message) => text(message.as_str()).size(13).style(text::success).into(),
            };
        }
        let hint = if self.saving {
            "正在保存原图…"
        } else if self.save_path.is_some() {
            "保存原始 PNG 图片，已有文件不会被覆盖"
        } else if self.inputs.iter().any(|field| field.pending.is_some()) {
            "正在读取内容…"
        } else if self.busy {
            "处理中…"
        } else {
            match self.id.as_str() {
                "file-compare" => "拖入两个文本文件即可比较。差异中 − 表示删除，+ 表示新增",
                "crypto-tool" if self.uuid_mode() => "每次点击生成都会得到一组新的 UUID",
                "json-format" | "crypto-tool" => "支持拖入 UTF-8 文本文件，最大 1 MiB",
                "timestamp" => "留空使用当前时间，点击刷新更新结果",
                "color-picker" => "可直接输入颜色值，或在屏幕上选取颜色",
                "qr-code" if self.mode == 1 => "二维码包含 Wi-Fi 密码，请仅分享给可信的人",
                "qr-code" => "二维码在本机生成，可直接复制图片",
                "screenshot" => "区域截图时拖动选择范围，按 Esc 取消",
                "system-info" => "系统信息仅在本机读取",
                "calculator" if self.mode >= 2 => "支持中文数字和阿拉伯数字",
                _ => "输入算式后自动计算，可选中结果中的文字进行复制",
            }
        };
        text(hint).size(13).style(style::secondary).into()
    }
}

fn action(label: &'static str, msg: Msg) -> button::Button<'static, Msg> {
    button(text(label).size(13))
        .padding([6, 11])
        .style(style::soft)
        .on_press(msg)
}

fn heading(label: &'static str) -> Element<'static, Msg> {
    text(label).size(14).font(style::BOLD).into()
}

fn key_style(theme: &Theme, status: button::Status) -> button::Style {
    let p = style::palette(theme);
    let mut appearance = style::selectable(false)(theme, status);
    if status == button::Status::Active {
        appearance.background = Some(p.field.into());
    }
    appearance.border = style::border(p.border, 8.0);
    appearance
}

fn editor_style(theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let palette = style::palette(theme);
    let border = match status {
        text_editor::Status::Focused { .. } => style::ACCENT,
        text_editor::Status::Hovered => palette.muted,
        _ => palette.border,
    };
    text_editor::Style {
        background: palette.field.into(),
        border: style::border(border, 8.0),
        placeholder: palette.muted,
        value: palette.fg,
        selection: theme.extended_palette().primary.weak.color,
    }
}

fn save_png(path: &str, bytes: &[u8]) -> Result<String, String> {
    let mut path = PathBuf::from(path.trim().trim_matches('"'));
    if !path.is_absolute() || path.file_name().is_none() {
        return Err("请输入完整的文件路径和文件名".into());
    }
    if path.extension().is_none() {
        path.set_extension("png");
    }
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err("请使用 .png 文件名".into());
    }
    // create_new atomically rejects both existing files and dangling symlinks.
    let mut file = File::create_new(&path).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => "文件已存在，请更换文件名",
        std::io::ErrorKind::NotFound => "目录不存在，请检查保存路径",
        _ => "无法创建文件，请检查目录权限",
    })?;
    file.write_all(bytes)
        .map_err(|_| "图片未完整写入，请检查可用空间")?;
    Ok(format!("已保存到 {}", path.display()))
}

fn read_file(path: PathBuf) -> Result<String, String> {
    if !path.is_file() {
        return Err("请拖入普通文本文件".into());
    }
    let file = File::open(path).map_err(|_| "无法打开文件，请检查文件权限".to_owned())?;
    read_text(file)
}

fn read_text(reader: impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取文件，请检查文件权限".to_owned())?;
    if bytes.len() > MAX_INPUT {
        return Err("文件不能超过 1 MiB".into());
    }
    if bytes.contains(&0) {
        return Err("无法作为文本打开，请选择 UTF-8 文本文件".into());
    }
    let content = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    std::str::from_utf8(content)
        .map(str::to_owned)
        .map_err(|_| "请选择 UTF-8 编码的文本文件".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_import_preserves_line_endings_and_bounds_memory() {
        assert_eq!(
            read_text("\u{feff}一\r\n二\n".as_bytes()).unwrap(),
            "一\r\n二\n"
        );
        assert!(read_text(&b"a\0b"[..]).is_err());
        assert!(read_text(&[0xff][..]).is_err());
        assert!(read_text(std::io::repeat(b'a')).is_err());
    }

    #[test]
    fn concurrent_file_imports_keep_drop_order() {
        let mut panel = Panel::default();
        let _ = panel.open("file-compare", "");
        let _ = panel.dropped("old.txt".into());
        let _ = panel.dropped("new.txt".into());
        let first = panel.inputs[0].pending.unwrap();
        let second = panel.inputs[1].pending.unwrap();
        let _ = panel.update(Msg::Loaded(
            1,
            second,
            Some("new.txt".into()),
            Ok("乙".into()),
        ));
        assert!(!panel.busy);
        let _ = panel.update(Msg::Loaded(
            0,
            first,
            Some("old.txt".into()),
            Ok("甲".into()),
        ));
        assert_eq!(panel.inputs[0].content.text(), "甲");
        assert_eq!(panel.inputs[1].content.text(), "乙");
        assert!(panel.busy);
        let _ = panel.update(Msg::Swap);
        assert_eq!(panel.inputs[0].content.text(), "乙");
    }

    #[test]
    fn successful_second_import_does_not_hide_the_first_error() {
        let mut panel = Panel::default();
        let _ = panel.open("file-compare", "");
        let first = panel.reserve(0);
        let second = panel.reserve(1);
        let _ = panel.update(Msg::Loaded(
            0,
            first,
            Some("bad.txt".into()),
            Err("格式错误".into()),
        ));
        let _ = panel.update(Msg::Loaded(
            1,
            second,
            Some("new.txt".into()),
            Ok("乙".into()),
        ));
        assert!(matches!(panel.feedback, Some(Err(_))));
        assert_eq!(panel.inputs[1].content.text(), "乙");
        assert!(!panel.busy);
    }

    #[test]
    fn editing_or_closing_invalidates_pending_data() {
        let mut panel = Panel::default();
        let _ = panel.open("qr-code", "My Network");
        let _ = panel.update(Msg::Mode(1));
        let _ = panel.update(Msg::Extra("hidden-key".into()));
        assert!(!format!("{:?}", Msg::Extra("hidden-key".into())).contains("hidden-key"));
        let ticket = panel.reserve(0);
        let _ = panel.update(Msg::Edit(0, Action::Edit(Edit::Insert('z'))));
        let _ = panel.update(Msg::Loaded(0, ticket, None, Ok("stale".into())));
        assert_eq!(panel.inputs[0].content.text(), "My Networkz");
        let previous = panel.revision;
        panel.close();
        let _ = panel.update(Msg::Ready(
            previous,
            Ok(Output {
                text: "stale".into(),
                ..Output::default()
            }),
        ));
        assert!(panel.inputs[0].vacant());
        assert!(panel.extra.is_empty());
        assert!(panel.output.text.is_empty());
    }

    #[test]
    fn results_allow_selection_without_editing() {
        let mut panel = Panel::default();
        let _ = panel.open("calculator", "6 * 7");
        let result = Output::generate("calculator", "6 * 7", "", 0);
        let _ = panel.update(Msg::Ready(panel.revision, result));
        let _ = panel.update(Msg::Select(Action::SelectAll));
        let _ = panel.update(Msg::Select(Action::Edit(Edit::Delete)));
        assert_eq!(panel.preview.selection().as_deref(), Some("42"));
        assert_eq!(panel.output.text, "42");
    }

    #[test]
    fn keypad_edits_the_focused_expression_and_examples_are_valid() {
        let mut panel = Panel::default();
        let _ = panel.open("calculator", "");
        for key in ["1", "2", "×", "5", "退格", "3"] {
            let _ = panel.update(Msg::Keypad(key));
        }
        let expression = panel.inputs[0].content.text();
        assert_eq!(expression, "12×3");
        assert_eq!(run("calculator", &expression, "", 0).unwrap(), "36");
        for (sample, mode) in [
            ("sqrt(144) + 2^3", 0),
            ("5斤转公斤", 0),
            ("2024-01-31 + 1 个月", 0),
            ("255 to hex", 0),
            ("sin(30)", 1),
            ("一万二千三百四十五点六七", 2),
            ("一万二千三百四十五点六七", 3),
        ] {
            assert!(run("calculator", sample, "", mode).is_ok(), "{sample}");
        }
    }

    #[test]
    fn save_uses_the_original_and_rejects_overwrites() {
        assert!(save_png("relative.png", &[]).is_err());
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("ztools-export-{}-{suffix}.png", std::process::id()));
        let raw = qr_png_for("ztools", "", 0).unwrap();
        let name = path.to_str().unwrap();
        save_png(name, &raw).unwrap();
        let second = save_png(name, b"replacement");
        let saved = std::fs::read(&path);
        std::fs::remove_file(path).unwrap();
        assert!(second.is_err());
        assert_eq!(saved.unwrap(), raw);
    }

    #[test]
    fn qr_preview_keeps_copyable_png_and_is_discarded_on_close() {
        let mut panel = Panel::default();
        let _ = panel.open("qr-code", "ztools");
        let result = Output::generate("qr-code", "ztools", "", 0);
        let _ = panel.update(Msg::Ready(panel.revision, result));
        let (_, image) = panel.output.image.as_ref().unwrap();
        assert!(image.starts_with(b"\x89PNG"));
        panel.close();
        assert!(panel.output.image.is_none());
    }
}
