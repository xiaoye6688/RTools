mod codec;
mod fields;
mod modes;
mod reader;
mod summary;
mod wifi;

use super::{Msg, Panel};
use crate::style;
use iced::{
    Alignment, Element, Fill, Theme,
    widget::{button, column, container, pick_list, row, space, text, text_editor, text_input},
};
use rtools_i18n::tr;
use rtools_tools::modes;

impl Panel {
    pub fn view(&self) -> Element<'_, Msg> {
        if let Some(reader) = &self.reader {
            return self.reader_view(reader);
        }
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
                self.screenshot_actions(),
            ],
            "system-info" => column![
                row![
                    heading("设备信息"),
                    space().width(Fill),
                    action("进程与资源", Msg::OpenMonitor),
                    action("刷新", Msg::Run).on_press_maybe((!self.busy).then_some(Msg::Run)),
                    self.copy_button(),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                self.summary_or_text(),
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
            "qr-code" if self.wifi_mode() => column![
                self.toolbar(),
                row![self.wifi_fields(), self.output()]
                    .spacing(18)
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
                    text_input(tr("输入 PNG 文件的完整保存路径"), path)
                        .id("tool-save")
                        .style(style::field)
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
        let mut bar = self.mode_controls().align_y(Alignment::Center).spacing(8);
        let argument = match (self.id.as_str(), self.mode) {
            ("timestamp", 0 | 5) => Some(("目标时区，如 Asia/Shanghai（可选）", false)),
            ("color-picker", 6) => Some(("背景色，默认 #FFFFFF", false)),
            ("crypto-tool", 12 | 13) => Some(("HMAC 密钥", true)),
            _ => None,
        };
        if let Some((placeholder, secret)) = argument {
            bar = bar.push(
                text_input(tr(placeholder), &self.extra)
                    .secure(secret)
                    .style(style::field)
                    .on_input(Msg::Extra)
                    .on_submit(Msg::Run)
                    .padding([6, 9])
                    .size(14)
                    .width(Fill),
            );
        } else {
            bar = bar.push(space().width(Fill));
        }
        if self.id == "qr-code" {
            bar = bar.push(self.qr_screenshot());
        }
        if self.id == "file-compare" {
            bar = bar.push(
                action("交换两侧", Msg::Swap).on_press_maybe(self.can_swap().then_some(Msg::Swap)),
            );
        }
        if self.id == "color-picker" {
            if self.mode == 6 {
                bar = bar.push(
                    action("交换", Msg::SwapColors)
                        .on_press_maybe(self.output.swatch.is_some().then_some(Msg::SwapColors)),
                );
            }
            bar = bar.push(action("屏幕取色", Msg::PickColor));
        }
        let command = match self.id.as_str() {
            "calculator" if self.mode >= 2 => "转换",
            "calculator" => "计算",
            "qr-code" => "生成",
            "file-compare" => "对比",
            "crypto-tool" => self.codec_group().command(),
            "json-format" if self.mode >= 7 => "生成",
            "json-format" if self.mode == 6 => "提取路径",
            "json-format" => modes("json-format")[self.mode],
            "timestamp" if self.inputs[0].content.is_empty() => "刷新",
            _ => "转换",
        };
        bar.push(action(
            if self.id == "file-compare" {
                "全部清空"
            } else {
                "清空"
            },
            Msg::Clear,
        ))
        .push(
            action(command, Msg::Run)
                .on_press_maybe(
                    (!self.busy
                        && !self.wifi_pending()
                        && self.inputs.iter().all(|i| i.pending.is_none()))
                    .then_some(Msg::Run),
                )
                .style(style::primary),
        )
        .into()
    }

    fn screenshot_actions(&self) -> Element<'static, Msg> {
        if self.output.image.is_none() || self.save_path.is_some() || self.saving {
            return space().height(0).into();
        }
        row![
            action("提取文字", Msg::ScreenshotTo("ocr")),
            action("识别二维码", Msg::ScreenshotTo("qr-code")),
            action("转换图片", Msg::ScreenshotTo("image")),
        ]
        .spacing(8)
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
                // 仅翻译按键标题，消息中的键值始终使用原始标识。
                let label = text(tr(key)).size(if key.chars().count() > 1 { 14 } else { 17 });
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
                ("单位", example_text("5斤转公斤", "5 kg to lb")),
                (
                    "日期",
                    example_text("2024-01-31 + 1 个月", "2024-01-31 + 1 month"),
                ),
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
                text(tr(label)).size(13).style(style::secondary).width(76),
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
}

// 示例会直接写入输入框，使用工具可识别的固定语法，不能从外部语言包读取。
fn example_text(chinese: &'static str, international: &'static str) -> &'static str {
    if rtools_i18n::language() == "zh-CN" {
        chinese
    } else {
        international
    }
}

fn mode_picker<T: Clone + PartialEq + ToString + 'static>(
    options: impl std::borrow::Borrow<[T]> + 'static,
    selected: Option<T>,
    on_select: impl Fn(T) -> Msg + 'static,
    placeholder: &'static str,
) -> Element<'static, Msg> {
    pick_list(options, selected, on_select)
        .placeholder(tr(placeholder))
        .padding([6, 10])
        .text_size(14)
        .width(160)
        .style(style::picker)
        .into()
}

fn action(label: &'static str, msg: Msg) -> button::Button<'static, Msg> {
    button(text(tr(label)).size(13))
        .padding([6, 8])
        .style(style::soft)
        .on_press(msg)
}

fn heading(label: &'static str) -> Element<'static, Msg> {
    text(tr(label)).size(14).font(style::BOLD).into()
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
        text_editor::Status::Focused { .. } => palette.accent,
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
