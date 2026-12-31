use super::{Msg, Panel, action, example_text};
use crate::style;
use iced::{
    Center, Color, Element, Fill,
    widget::{column, container, row, space, text},
};
use rtools_i18n::tr;
use rtools_tools::{color_rgba, hint};

impl Panel {
    pub(super) fn example(&self) -> Option<&'static str> {
        match (self.id.as_str(), self.mode) {
            ("json-format", 4) => Some(r#""{\"name\":\"RTools\"}""#),
            ("json-format", _) => Some(example_text(
                r#"{"name":"RTools","enabled":true,"tools":["计算器","时间戳"]}"#,
                r#"{"name":"RTools","enabled":true,"tools":["calculator","timestamp"]}"#,
            )),
            ("timestamp", 1) => Some("1704067200"),
            ("timestamp", 3 | 4) => Some("2024-01-01 00:00:00.123 +00:00"),
            ("timestamp", _) => Some("1704067200123"),
            ("color-picker", _) => Some("#0D716B"),
            _ => None,
        }
    }

    pub(super) fn time_input(&self) -> (&'static str, &'static str) {
        match self.mode {
            1 => ("秒级时间戳", "输入整数秒，如 1704067200"),
            2 => ("毫秒时间戳", "输入整数毫秒，如 1704067200123"),
            3 | 4 => ("日期时间", "输入日期或 ISO 8601 时间，留空使用当前时间"),
            _ => ("时间戳或日期", hint(&self.id)),
        }
    }

    pub(super) fn summary_or_text(&self) -> Element<'_, Msg> {
        if self.output.parts.is_empty() {
            return self.output_text();
        }
        let mut list = column![].spacing(5);
        for (i, (name, value)) in self.output.parts.iter().enumerate() {
            let mut data = column![].spacing(2).width(Fill);
            if !name.is_empty() {
                data = data.push(text(tr(name)).size(12).style(style::secondary));
            }
            data = data.push(text(value).size(14).wrapping(text::Wrapping::WordOrGlyph));
            let item = row![
                data,
                action("复制", Msg::CopyPart(i))
                    .on_press_maybe(self.copy_action().map(|_| Msg::CopyPart(i)))
            ]
            .spacing(6)
            .align_y(Center);
            list = list.push(
                container(item)
                    .padding([5, 10])
                    .width(Fill)
                    .style(style::card),
            );
        }
        style::scroll::list(list.width(Fill))
    }

    pub(super) fn color_sample(&self, color: Color) -> Element<'static, Msg> {
        let preview = self.mode == 6;
        let background = if preview {
            color_rgba(&self.extra)
                .map(|[r, g, b, a]| {
                    let channel = |n| (f32::from(n) / 255. - 1.) * (f32::from(a) / 255.) + 1.;
                    Color::from_rgb(channel(r), channel(g), channel(b))
                })
                .unwrap_or(Color::WHITE)
        } else {
            color
        };
        let content: Element<'static, Msg> = if preview {
            text(tr("Aa   文字预览")).size(18).color(color).into()
        } else {
            space().into()
        };
        container(content)
            .center_x(Fill)
            .center_y(if preview { 76 } else { 48 })
            .style(move |theme| {
                container::Style::default()
                    .background(background)
                    .border(style::border(style::palette(theme).border, 8.0))
            })
            .into()
    }
}
