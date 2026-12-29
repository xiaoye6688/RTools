//! 常用操作直接可见，只有同类的细分格式使用下拉选择。
use super::{Msg, Panel, action, mode_picker};
use crate::style;
use iced::{
    Center, Element,
    widget::{Row, container, row},
};
use rtools_tools::modes;

fn choices(items: impl IntoIterator<Item = (&'static str, bool, Msg)>) -> Element<'static, Msg> {
    let mut tabs = row![].spacing(3);
    for (label, active, message) in items {
        tabs = tabs.push(
            action(label, message)
                .padding([5, 10])
                .style(style::selectable(active)),
        );
    }
    container(tabs).padding(3).style(style::card).into()
}

impl Panel {
    fn tabs(&self, items: &[(&'static str, usize)]) -> Element<'static, Msg> {
        choices(
            items
                .iter()
                .map(|&(label, index)| (label, self.mode == index, Msg::Mode(index))),
        )
    }

    pub(super) fn mode_controls(&self) -> Row<'static, Msg> {
        match self.id.as_str() {
            "crypto-tool" => self.codec_controls(),
            "json-format" => self.json_controls(),
            "timestamp" => self.time_controls(),
            "color-picker" => self.color_controls(),
            "qr-code" => {
                let selected = self.reader.is_none();
                row![choices([
                    ("文本 / 网址", selected && self.mode == 0, Msg::Mode(0)),
                    ("Wi-Fi", selected && self.mode == 1, Msg::Mode(1)),
                    ("开放 Wi-Fi", selected && self.mode == 2, Msg::Mode(2)),
                    ("识别二维码", !selected, Msg::ReadQr)
                ])]
            }
            _ => {
                let options = modes(&self.id);
                row![choices(options.iter().enumerate().map(
                    |(index, &label)| { (label, self.mode == index, Msg::Mode(index)) }
                ))]
            }
        }
    }

    fn json_controls(&self) -> Row<'static, Msg> {
        let options = modes("json-format");
        let tabs = choices(
            options[..5]
                .iter()
                .enumerate()
                .map(|(index, &label)| (label, self.mode == index, Msg::Mode(index))),
        );
        let more = &options[5..];
        let extra = mode_picker(
            more,
            (self.mode >= 5).then(|| options[self.mode]),
            move |selected| Msg::Mode(5 + more.iter().position(|&s| s == selected).unwrap_or(0)),
            "更多操作",
        );
        row![tabs, extra].spacing(8).align_y(Center)
    }

    fn time_controls(&self) -> Row<'static, Msg> {
        let millis = matches!(self.mode, 2 | 4);
        let mut controls = row![choices([
            ("自动", self.mode == 0, Msg::Mode(0)),
            (
                "转日期",
                matches!(self.mode, 1 | 2),
                Msg::Mode(if millis { 2 } else { 1 })
            ),
            (
                "转时间戳",
                matches!(self.mode, 3 | 4),
                Msg::Mode(if millis { 4 } else { 3 })
            ),
            ("世界时钟", self.mode == 5, Msg::Mode(5)),
        ])];
        if matches!(self.mode, 1..=4) {
            let first = if self.mode <= 2 { 1 } else { 3 };
            controls = controls.push(self.tabs(&[("秒", first), ("毫秒", first + 1)]));
        }
        controls
    }

    fn color_controls(&self) -> Row<'static, Msg> {
        let tabs = choices([
            (
                "格式转换",
                self.mode != 6,
                Msg::Mode(if self.mode == 6 { 0 } else { self.mode }),
            ),
            ("对比度", self.mode == 6, Msg::Mode(6)),
        ]);
        let mut bar = row![tabs];
        if self.mode < 6 {
            let options = &modes("color-picker")[..6];
            bar = bar.push(mode_picker(
                options,
                Some(options[self.mode]),
                move |selected| Msg::Mode(options.iter().position(|&s| s == selected).unwrap_or(0)),
                "选择格式",
            ));
        }
        bar
    }
}
