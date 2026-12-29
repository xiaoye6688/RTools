use crate::style::{self, ACCENT, BOLD, card, line, pill, scroll, secondary, selectable};

use super::{Calendar, Msg, TITLE_INPUT, grid_start, valid_date};
use chrono::{Datelike, Days, NaiveDate};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, row, text, text_input},
};
use rtools_i18n::{tr, trf};

const DAY_NAMES: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

const MONTH_NAMES: [&str; 12] = [
    "1 月", "2 月", "3 月", "4 月", "5 月", "6 月", "7 月", "8 月", "9 月", "10 月", "11 月",
    "12 月",
];

impl Calendar {
    pub(in crate::productivity) fn view(&self, today: NaiveDate) -> Element<'_, Msg> {
        let title = trf!(
            "{} 年 {}",
            self.date.year(),
            tr(MONTH_NAMES[self.date.month0() as usize])
        );
        let toolbar = row![
            text(title).font(BOLD).size(19),
            Space::new().width(Fill),
            pill(tr("上月"), Msg::Month(-1)),
            pill(tr("今天"), Msg::Today),
            pill(tr("下月"), Msg::Month(1))
        ]
        .spacing(4)
        .align_y(Center);
        let mut names = row![].spacing(4);
        for name in DAY_NAMES {
            names = names.push(container(text(tr(name)).size(13).style(secondary)).center_x(Fill));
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
                .style(style::field)
                .size(13)
                .padding(7)
                .width(132)
                .on_input(Msg::DateInput)
                .on_submit(Msg::Jump),
            pill(tr("跳转"), Msg::Jump),
            Space::new().width(Fill),
            text(trf!("第 {} 周", self.date.iso_week().week()))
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
            0 => tr("今天").to_owned(),
            1 => tr("明天").to_owned(),
            -1 => tr("昨天").to_owned(),
            n if n > 0 => trf!("{} 天后", n),
            n => trf!("{} 天前", -n),
        };
        let date = trf!(
            "{} 月 {} 日  星期{}",
            self.date.month(),
            self.date.day(),
            tr(DAY_NAMES[self.date.weekday().num_days_from_monday() as usize])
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
                    tr("全天")
                } else {
                    event.time.as_str()
                };
                let content = row![
                    text(time).size(12).width(70).style(secondary),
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
                container(text(tr("当天没有安排")).style(secondary).size(13))
                    .width(Fill)
                    .padding([20, 0]),
            );
        }
        let mut panel = column![header, line(), scroll::list(list), line()].spacing(10);
        if self.read_only {
            panel = panel.push(
                text(tr("日程文件无法读取，已停止写入"))
                    .size(12)
                    .color(ACCENT),
            );
        } else {
            let submit =
                (!self.confirm_delete && !self.draft.title.trim().is_empty()).then_some(Msg::Save);
            panel = panel
                .push(
                    text_input(tr("日程标题"), &self.draft.title)
                        .style(style::field)
                        .size(13)
                        .padding(8)
                        .id(TITLE_INPUT)
                        .on_input(Msg::Title)
                        .on_submit_maybe(submit.clone()),
                )
                .push(
                    row![
                        text_input("09:30", &self.draft.time)
                            .style(style::field)
                            .width(76)
                            .size(13)
                            .padding(8)
                            .on_input(Msg::Time)
                            .on_submit_maybe(submit.clone()),
                        text(tr("可填 0930，留空为全天")).size(12).style(secondary)
                    ]
                    .align_y(Center)
                    .spacing(10),
                )
                .push(self.controls(submit));
        }
        if let Some(feedback) = self.feedback {
            panel = panel.push(match feedback {
                Ok(message) => text(tr(message)).size(12).style(secondary),
                Err(message) => text(tr(message)).size(12).color(ACCENT),
            });
        }
        container(panel)
            .style(card)
            .width(295)
            .height(Fill)
            .padding(14)
            .into()
    }

    fn controls(&self, submit: Option<Msg>) -> Element<'static, Msg> {
        if self.confirm_delete {
            return row![
                pill(tr("取消删除"), Msg::Cancel),
                Space::new().width(Fill),
                button(text(tr("确认删除")).size(13))
                    .padding([7, 14])
                    .style(style::danger)
                    .on_press(Msg::Delete),
            ]
            .align_y(Center)
            .into();
        }
        let editing = self.editing.is_some();
        let save = button(
            text(if editing {
                tr("保存修改")
            } else {
                tr("添加日程")
            })
            .size(13),
        )
        .padding([7, 14])
        .style(style::primary)
        .on_press_maybe(submit);
        row![]
            .push(editing.then(|| pill(tr("删除"), Msg::Delete)))
            .push(Space::new().width(Fill))
            .push(self.has_draft().then(|| pill(tr("取消"), Msg::Cancel)))
            .push(save)
            .align_y(Center)
            .spacing(3)
            .into()
    }
}
