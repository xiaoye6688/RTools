//! 常用操作直接可见，只有同类的细分格式使用下拉选择。
use super::{Msg, Panel, action, mode_picker};
use crate::style;
use iced::{
    Center, Element,
    widget::{Row, container, row},
};
use rtools_i18n::tr;
use rtools_tools::modes;
use std::fmt;

// 选择结果只依赖工具库的模式编号。译文相同也不会选错操作。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Mode {
    index: usize,
    label: &'static str,
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(tr(self.label))
    }
}

fn picker(
    labels: &'static [&'static str],
    first: usize,
    selected: usize,
    placeholder: &'static str,
) -> Element<'static, Msg> {
    let items = labels
        .iter()
        .enumerate()
        .map(|(offset, &label)| Mode {
            index: first + offset,
            label,
        })
        .collect::<Vec<_>>();
    let current = items.iter().find(|item| item.index == selected).copied();
    mode_picker(items, current, |item| Msg::Mode(item.index), placeholder)
}

fn choices(items: impl IntoIterator<Item = (&'static str, bool, Msg)>) -> Element<'static, Msg> {
    let mut tabs = row![].spacing(3);
    for (label, active, message) in items {
        tabs = tabs.push(
            action(label, message)
                .padding([5, 7])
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
        // 工具栏还需容纳下拉框和执行按钮。长译文下将两个转义操作移入下拉框。
        let units: usize = options[..5]
            .iter()
            .flat_map(|name| tr(name).chars())
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum();
        let visible = if units > 38 { 3 } else { 5 };
        let tabs = choices(
            options[..visible]
                .iter()
                .enumerate()
                .map(|(index, &label)| (label, self.mode == index, Msg::Mode(index))),
        );
        let extra = picker(&options[visible..], visible, self.mode, "更多操作");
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
            bar = bar.push(picker(options, 0, self.mode, "选择格式"));
        }
        bar
    }
}
