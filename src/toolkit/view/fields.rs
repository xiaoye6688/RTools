use super::super::INPUT_IDS;
use super::{Msg, Panel, action, editor_style, heading};
use crate::style;
use iced::{
    Alignment, Color, Element, Fill,
    keyboard::{Key, key::Named},
    widget::{
        button, column, container, image as picture, row, space, text,
        text_editor::{self, Binding},
    },
};
use rtools_i18n::tr;
use rtools_tools::hint;

impl Panel {
    pub(super) fn input(&self, index: usize) -> Element<'_, Msg> {
        let field = &self.inputs[index];
        let (label, placeholder) = match (self.id.as_str(), index) {
            ("file-compare", 0) => ("原始文本", "粘贴原始文本或拖入文件"),
            ("file-compare", _) => ("修改后", "粘贴修改后文本或拖入文件"),
            ("crypto-tool", _) => self.codec_input(),
            ("json-format", _) if self.mode == 3 => ("原文", "输入要转义的文本"),
            ("json-format", _) if self.mode == 4 => {
                ("转义文本", r#"输入要还原的文本，如 "\u4f60""#)
            }
            ("json-format", _) => ("JSON", hint(&self.id)),
            ("timestamp", _) => self.time_input(),
            ("color-picker", _) if self.mode == 6 => ("前景色", hint(&self.id)),
            ("color-picker", _) => ("颜色值", hint(&self.id)),
            ("qr-code", _) => ("文本 / 网址", "输入或粘贴内容，自动生成二维码"),
            ("calculator", _) if self.mode >= 2 => {
                ("数字", "如 12345.67 或 一万二千三百四十五点六七")
            }
            ("calculator", _) => ("算式", hint(&self.id)),
            _ => ("输入", hint(&self.id)),
        };
        let mut header = row![heading(label)].spacing(8).align_y(Alignment::Center);
        if field.vacant()
            && let Some(example) = self.example()
        {
            header = header.push(action("填入示例", Msg::Example(example)));
        }
        if let Some(name) = field.name.as_deref() {
            let mut short = name
                .chars()
                .take(if self.id == "file-compare" { 8 } else { 13 })
                .collect::<String>();
            if short.len() < name.len() {
                short.push('…');
            }
            let label = text(short).size(12).style(style::secondary);
            header = header.push(iced::widget::tooltip(
                label,
                container(
                    text(name.to_owned())
                        .size(13)
                        .wrapping(text::Wrapping::WordOrGlyph),
                )
                .max_width(340)
                .padding(8)
                .style(style::popup),
                iced::widget::tooltip::Position::Bottom,
            ));
        }
        let single_line = matches!(
            self.id.as_str(),
            "calculator" | "color-picker" | "timestamp"
        ) || self.uuid_mode();
        let editor = iced::widget::text_editor(&field.content)
            .id(INPUT_IDS[index])
            .placeholder(tr(placeholder))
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
        header = header.push(space().width(Fill));
        if self.id == "file-compare" && !field.vacant() {
            header = header.push(action("清空", Msg::ClearSide(index)));
        }
        column![header.push(action("粘贴", Msg::Paste(index))), editor,]
            .width(Fill)
            .height(Fill)
            .spacing(5)
            .into()
    }

    pub(super) fn output(&self) -> Element<'_, Msg> {
        let label = match self.id.as_str() {
            "file-compare" => "差异",
            "qr-code" => "预览",
            "crypto-tool" => self.codec_output(),
            "timestamp" if matches!(self.mode, 1 | 2) => "本地日期",
            "timestamp" if self.mode == 3 => "秒",
            "timestamp" if self.mode == 4 => "毫秒",
            "timestamp" if self.mode == 5 => "世界时钟",
            "json-format" if self.mode == 3 => "转义结果",
            "json-format" if self.mode == 4 => "原文",
            "color-picker" if self.mode == 6 => "对比度",
            _ => "结果",
        };
        let mut header = row![heading(label), space().width(Fill)]
            .align_y(Alignment::Center)
            .spacing(6);
        if !self.output.text.is_empty() {
            if self.reverse_mode().is_some() {
                header = header.push(action(self.reverse_label(), Msg::Reverse));
            }
            if let Some(label) = self.reuse_label() {
                header = header.push(action(label, Msg::Reuse));
            }
        }
        let mut result = column![header.push(self.copy_button())]
            .width(Fill)
            .height(Fill)
            .spacing(5);
        if let Some(color) = self.output.swatch {
            result = result.push(self.color_sample(color));
        }
        if self.id == "qr-code" {
            let empty = match self.mode {
                1 => "填写网络名称和密码后自动生成",
                2 => "填写网络名称后自动生成",
                _ => "输入后自动生成二维码",
            };
            result = result.push(self.image_view(empty));
            if self.output.image.is_some() {
                result = result.push(
                    text(self.output.text.as_str())
                        .size(12)
                        .style(style::secondary),
                );
            }
        } else {
            result = result.push(self.summary_or_text());
        }
        result.into()
    }

    pub(super) fn output_text(&self) -> Element<'_, Msg> {
        // Keep native selection, keyboard shortcuts and scrolling, but reject edits.
        iced::widget::text_editor(&self.preview)
            .placeholder(tr(if self.busy {
                "处理中…"
            } else {
                "结果将在这里显示"
            }))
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

    pub(super) fn image_view(&self, empty: &'static str) -> Element<'_, Msg> {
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
                text(tr(if self.busy { "处理中…" } else { empty }))
                    .size(14)
                    .style(style::secondary),
            )
            .center(Fill)
            .style(style::card)
            .into()
        }
    }

    pub(super) fn copy_button(&self) -> Element<'_, Msg> {
        let image = matches!(self.id.as_str(), "qr-code" | "screenshot") && self.reader.is_none();
        let copy_action = self.copy_action();
        let copy = action(
            if image {
                "复制图片"
            } else if !self.output.parts.is_empty() {
                "复制全部"
            } else {
                "复制结果"
            },
            Msg::Copy,
        )
        .on_press_maybe(copy_action)
        .style(button::subtle);
        if image && self.copy_ready() && self.save_path.is_none() {
            row![
                action("另存为", Msg::SaveAs)
                    .on_press_maybe(self.copying.is_none().then_some(Msg::SaveAs)),
                copy
            ]
            .spacing(6)
            .into()
        } else {
            copy.into()
        }
    }

    pub(super) fn status(&self) -> Element<'_, Msg> {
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
                "crypto-tool" => self.codec_hint(),
                "json-format" => "支持拖入 UTF-8 文本文件，最大 1 MiB",
                "timestamp" if self.mode == 3 => "秒级时间戳不保留毫秒。需要更高精度时请选择毫秒",
                "timestamp" => "留空使用当前时间。未指定时区的日期按本地时间转换",
                "color-picker" => "可直接输入颜色值，或在屏幕上选取颜色",
                "qr-code" if self.reader.is_some() => {
                    "在本机识别单个二维码，结果不会自动打开或执行"
                }
                "qr-code" if self.mode == 1 => "二维码包含 Wi-Fi 密码，请仅分享给可信的人",
                "qr-code" => "二维码在本机生成，可直接复制图片",
                "screenshot" => "区域截图时拖动选择范围，按 Esc 取消",
                "system-info" => "系统信息仅在本机读取",
                "calculator" if self.mode >= 2 => "支持中文数字和阿拉伯数字",
                _ => "输入算式后自动计算，可选中结果中的文字进行复制",
            }
        };
        text(tr(hint)).size(13).style(style::secondary).into()
    }
}
