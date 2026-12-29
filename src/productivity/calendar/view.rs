use crate::style::{self, ACCENT, BOLD, action, card, line, pill, secondary, selectable};

use super::{Calendar, Msg, TITLE_INPUT, grid_start, valid_date};
use chrono::{Datelike, Days, NaiveDate};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, row, scrollable, text, text_input},
};

const DAY_NAMES: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

impl Calendar {
    pub(in crate::productivity) fn view(&self, today: NaiveDate) -> Element<'_, Msg> {
        let title = format!("{} 年 {} 月", self.date.year(), self.date.month());
        let toolbar = row![
            text(title).font(BOLD).size(19),
            Space::new().width(Fill),
            pill("上月", Msg::Month(-1)),
            pill("今天", Msg::Today),
            pill("下月", Msg::Month(1))
        ]
        .spacing(4)
        .align_y(Center);
        let mut names = row![].spacing(4);
        for name in DAY_NAMES {
            names = names.push(container(text(name).size(13).style(secondary)).center_x(Fill));
        }
        let mut grid = column![].height(Fill).spacing(3);
        let start = grid_start(self.date);
        for week in 0..6 {
            let mut days = row![].spacing(4).height(Fill);
            for weekday in 0..7 {
                let date = start + Days::new(week * 7 + weekday);
                let selected = date == self.date;
                let now = date == today;
                let other = date.month() != self.date.month();
                let marked = self.agenda.contains_key(&date.to_string());
                let day = text(date.day().to_string()).size(15);
                let day = if selected {
                    day.font(BOLD)
                } else if other {
                    day.style(secondary)
                } else if now {
                    day.font(BOLD).color(ACCENT)
                } else {
                    day
                };
                let mark =
                    container(Space::new())
                        .width(12)
                        .height(3)
                        .style(move |_: &iced::Theme| {
                            let fill = if !marked {
                                iced::Color::TRANSPARENT
                            } else if selected {
                                iced::Color::WHITE
                            } else {
                                ACCENT
                            };
                            container::Style::default()
                                .background(fill)
                                .border(iced::Border::default().rounded(2.))
                        });
                let content = column![day, mark].spacing(2).align_x(Center);
                let cell = button(container(content).center(Fill))
                    .padding(0)
                    .width(Fill)
                    .height(Fill)
                    .style(move |theme, status| {
                        if selected {
                            style::primary(theme, status)
                        } else {
                            let mut cell = selectable(false)(theme, status);
                            if now {
                                cell.border = style::border(ACCENT, 8.)
                            }
                            cell
                        }
                    });
                days = days.push(if valid_date(&date) {
                    cell.on_press(Msg::Select(date))
                } else {
                    cell
                });
            }
            grid = grid.push(days);
        }

        let jump = row![
            text_input("YYYY-MM-DD", &self.jump)
                .size(13)
                .padding(7)
                .width(132)
                .on_input(Msg::DateInput)
                .on_submit(Msg::Jump),
            pill("跳转", Msg::Jump),
            Space::new().width(Fill),
            text(format!("第 {} 周", self.date.iso_week().week()))
                .size(12)
                .style(secondary)
        ]
        .align_y(Center)
        .spacing(5);
        let left = column![toolbar, names, grid, line(), jump]
            .spacing(12)
            .height(Fill)
            .width(Fill);
        row![left, self.detail(today)]
            .spacing(20)
            .height(Fill)
            .padding([6, 6])
            .into()
    }

    fn detail(&self, today: NaiveDate) -> Element<'_, Msg> {
        let delta = (self.date - today).num_days();
        let relative = match delta {
            0 => "今天".to_owned(),
            1 => "明天".to_owned(),
            -1 => "昨天".to_owned(),
            n if n > 0 => format!("{n} 天后"),
            n => format!("{} 天前", -n),
        };
        let date = format!(
            "{} 月 {} 日  星期{}",
            self.date.month(),
            self.date.day(),
            DAY_NAMES[self.date.weekday().num_days_from_monday() as usize]
        );
        let header = row![
            text(date).font(BOLD).size(15),
            Space::new().width(Fill),
            text(relative).size(12).color(ACCENT)
        ]
        .align_y(Center);
        let mut list = column![].spacing(5);
        if let Some(entries) = self
            .agenda
            .get(&self.date.to_string())
            .filter(|plans| !plans.is_empty())
        {
            for (index, event) in entries.iter().enumerate() {
                let time = if event.time.is_empty() {
                    "全天"
                } else {
                    event.time.as_str()
                };
                let content = row![
                    text(time).size(12).width(44).style(secondary),
                    text(&event.title).size(13).width(Fill)
                ]
                .spacing(5);
                list = list.push(
                    button(content)
                        .width(Fill)
                        .padding([8, 6])
                        .style(selectable(self.editing == Some(index)))
                        .on_press(Msg::Edit(index)),
                );
            }
        } else {
            list = list.push(
                container(text("当天没有安排").style(secondary).size(13))
                    .width(Fill)
                    .padding([20, 0]),
            );
        }
        let mut panel = column![
            header,
            line(),
            scrollable(list).height(Fill).width(Fill),
            line()
        ]
        .spacing(10);
        if self.read_only {
            panel = panel.push(text("日程文件无法读取，已停止写入").size(12).color(ACCENT));
        } else {
            let editing = self.editing.is_some();
            let mut controls = row![].spacing(3).align_y(Center);
            if editing {
                controls = controls.push(pill(
                    if self.confirm_delete {
                        "确认删除"
                    } else {
                        "删除"
                    },
                    Msg::Delete,
                ));
            }
            controls = controls.push(Space::new().width(Fill));
            if self.has_draft() {
                controls = controls.push(pill("取消", Msg::Cancel));
            }
            controls = controls.push(action(if editing { "保存" } else { "添加日程" }, Msg::Save));
            panel = panel
                .push(
                    text_input("日程标题", &self.draft.title)
                        .size(13)
                        .padding(8)
                        .id(TITLE_INPUT)
                        .on_input(Msg::Title)
                        .on_submit(Msg::Save),
                )
                .push(
                    row![
                        text_input("09:30", &self.draft.time)
                            .width(76)
                            .size(13)
                            .padding(8)
                            .on_input(Msg::Time)
                            .on_submit(Msg::Save),
                        text("时间留空表示全天").size(12).style(secondary)
                    ]
                    .align_y(Center)
                    .spacing(10),
                )
                .push(controls);
        }
        if let Some(message) = self.error {
            panel = panel.push(text(message).size(12).color(ACCENT))
        }
        container(panel)
            .style(card)
            .width(275)
            .height(Fill)
            .padding(14)
            .into()
    }
}
