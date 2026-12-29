use super::{Msg, Panel, ROW_HEIGHT, SEARCH, Sort, TABLE, memory_label, percent, row_range};
use crate::style::{self, BOLD, card, glyph, line, pointer, scroll, secondary, soft};
use iced::widget::{
    Space, button, column, container, progress_bar, row, text, text_input, toggler,
};
use iced::{Border, Center, Element, Fill, Right, Theme};

impl Panel {
    fn sort_button(&self, title: &str, sort: Sort, width: iced::Length) -> Element<'static, Msg> {
        let current = self.sort == sort;
        let suffix = if !current {
            ""
        } else if self.descending {
            " ↓"
        } else {
            " ↑"
        };
        let mut label = text(format!("{title}{suffix}")).size(13).width(Fill);
        if sort != Sort::Name {
            label = label.align_x(Right)
        }
        button(label)
            .padding([5, 8])
            .style(style::selectable(current))
            .width(width)
            .on_press(Msg::Sort(sort))
            .into()
    }

    fn rows(&self) -> Element<'_, Msg> {
        if self.filtered.is_empty() {
            let message = if self.busy && self.data.processes.is_empty() {
                "正在采集进程与资源占用…"
            } else if self.data.processes.is_empty() {
                "暂无进程数据"
            } else {
                "没有匹配的进程"
            };
            return container(text(message).size(14).style(secondary))
                .center(Fill)
                .into();
        }
        // Only shape the visible names plus a few rows of overscan. Spacers
        // preserve the scroll extent even with thousands of system processes.
        let n = self.filtered.len();
        let (start, end) = row_range(self.first, n);
        let mut list = column![Space::new().height(start as f32 * ROW_HEIGHT)].width(Fill);
        for &i in &self.filtered[start..end] {
            let entry = &self.data.processes[i];
            let name = container(
                text(entry.name.as_str())
                    .size(13)
                    .wrapping(text::Wrapping::None),
            )
            .width(Fill)
            .height(21)
            .clip(true)
            .align_y(Center);
            let cpu = text(format!("{:.1}%", entry.cpu))
                .size(13)
                .align_x(Right)
                .width(104);
            let row = row![
                name,
                text(entry.pid.to_string())
                    .width(88)
                    .size(13)
                    .align_x(Right)
                    .style(secondary),
                cpu,
                text(memory_label(entry.memory))
                    .size(13)
                    .align_x(Right)
                    .width(120)
            ]
            .width(Fill)
            .height(ROW_HEIGHT)
            .padding([0, 8])
            .align_y(Center);
            let selected = self.selected(entry);
            let item = container(row).style(move |theme: &Theme| container::Style {
                background: selected.then(|| style::palette(theme).selected.into()),
                border: Border::default().rounded(6.),
                ..Default::default()
            });
            list = list.push(pointer::right_click(
                item,
                pointer::Space::Scrolled,
                move |point| Msg::MenuAt(entry.pid, entry.started, point),
            ));
        }
        list = list.push(Space::new().height((n - end) as f32 * ROW_HEIGHT));
        scroll::table(TABLE, list, |view| {
            Msg::FirstRow((view.absolute_offset().y / ROW_HEIGHT) as usize)
        })
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let data = &self.data;
        let ready = !data.processes.is_empty();
        let memory = if data.total > 0 {
            percent(data.used as f32 * 100. / data.total as f32)
        } else {
            0.
        };
        let pair = row![
            meter("CPU", data.cpu, ready, "整机占用".to_owned()),
            meter(
                "内存",
                memory,
                data.total > 0,
                if data.total == 0 {
                    String::new()
                } else {
                    format!("{} / {}", memory_label(data.used), memory_label(data.total))
                }
            ),
        ]
        .spacing(10)
        .width(Fill);
        let search = container(
            row![
                glyph("search", 16),
                text_input("进程名或 PID，使用 #123 精确查找", &self.query)
                    .id(SEARCH)
                    .style(style::search)
                    .size(13)
                    .padding([4, 6])
                    .on_input(Msg::Search),
            ]
            .push(style::clear_search(&self.query, Msg::Search(String::new())))
            .spacing(3)
            .align_y(Center),
        )
        .padding([4, 10])
        .width(Fill)
        .style(card);
        let controls = row![
            search,
            text("每 2 秒刷新").size(13).style(secondary),
            toggler(self.automatic).size(17).on_toggle(Msg::Automatic),
            button(
                text(if self.busy { "采集中" } else { "刷新" })
                    .size(13)
                    .align_x(Center)
                    .width(Fill)
            )
            .style(soft)
            .padding([6, 5])
            .width(64)
            .on_press_maybe((!self.busy).then_some(Msg::Refresh))
        ]
        .spacing(10)
        .align_y(Center);
        let header = row![
            self.sort_button("进程名称", Sort::Name, Fill),
            self.sort_button("PID", Sort::Pid, 88.into()),
            self.sort_button("CPU", Sort::Cpu, 104.into()),
            self.sort_button("内存", Sort::Memory, 120.into()),
        ]
        .padding(scroll::TABLE_INSET);
        let status: Element<'_, Msg> = if self.ending.is_some() {
            text("正在发送结束请求…").size(12).style(secondary).into()
        } else if let Some(Err(reason)) = &self.outcome {
            text(reason).size(12).style(text::danger).into()
        } else if let Some(error) = &self.error {
            text(error).size(12).color(style::ACCENT).into()
        } else if let Some(Ok(message)) = &self.outcome {
            text(message).size(12).style(secondary).into()
        } else if ready {
            text(format!("{} 更新", data.time))
                .size(12)
                .style(secondary)
                .into()
        } else {
            Space::new().into()
        };
        let count = if self.query.trim().is_empty() {
            format!("{} 个进程", data.processes.len())
        } else {
            format!(
                "匹配 {} / {} 个进程",
                self.filtered.len(),
                data.processes.len()
            )
        };
        column![
            pair,
            controls,
            header,
            line(),
            self.rows(),
            line(),
            row![
                text(count).size(12).style(secondary),
                text(if self.filtered.is_empty() {
                    ""
                } else {
                    "   ·   右键管理进程"
                })
                .size(12)
                .style(secondary),
                Space::new().width(Fill),
                status
            ]
            .align_y(Center),
        ]
        .spacing(7)
        .padding([0, 4])
        .width(Fill)
        .height(Fill)
        .into()
    }
}

fn meter(label: &'static str, value: f32, ready: bool, detail: String) -> Element<'static, Msg> {
    let amount = if ready {
        format!("{value:.1}%")
    } else {
        "—".into()
    };
    let bar = progress_bar(0.0..=100., value)
        .length(Fill)
        .girth(5)
        .style(move |theme: &Theme| {
            let p = style::palette(theme);
            progress_bar::Style {
                background: p.border.into(),
                bar: if value >= 80. {
                    style::ACCENT
                } else {
                    theme.palette().primary
                }
                .into(),
                border: Border::default().rounded(3.),
            }
        });
    container(
        column![
            row![
                text(label).size(13),
                text(amount).font(BOLD).size(17),
                Space::new().width(Fill),
                text(detail).size(12).style(secondary)
            ]
            .spacing(8)
            .align_y(Center),
            bar
        ]
        .spacing(7),
    )
    .padding([9, 12])
    .style(card)
    .width(Fill)
    .into()
}
