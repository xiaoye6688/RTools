use super::{Msg, Phase, Timer, clock_text};
use crate::style::{self, BOLD, card, line, pill, secondary, selectable};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, progress_bar, row, text, text_input},
};
use rtools_i18n::{tr, trf};
use std::time::Instant;

impl Timer {
    fn clock(&self, name: &str) -> Element<'_, Msg> {
        let remaining = self.remaining(Instant::now());
        let progress = 1.0 - remaining.as_secs_f32() / self.duration().as_secs_f32().max(1.);
        let (label, toggle) = match self.phase {
            Phase::Ready => (trf!("准备{}", name), tr("开始")),
            Phase::Running(_) => (trf!("{}中", name), tr("暂停")),
            Phase::Paused(_) => (tr("已暂停").into(), tr("继续")),
            Phase::Done => (trf!("{}结束", name), tr("再来一轮")),
        };
        let start = button(text(toggle).size(15))
            .padding([9, 30])
            .style(style::primary)
            .on_press_maybe(self.value().map(|_| Msg::Toggle));
        let bar = progress_bar(
            0.0..=1.0,
            if self.value().is_none() {
                0.0
            } else {
                progress
            },
        )
        .length(280)
        .girth(6)
        .style(|theme| iced::widget::progress_bar::Style {
            background: style::palette(theme).border.into(),
            bar: theme.palette().primary.into(),
            border: iced::Border::default().rounded(5.),
        });
        let mut clock = column![
            text(label).size(16).font(BOLD).style(style::accent),
            text(clock_text(remaining)).size(64).font(BOLD),
            bar,
            Space::new().height(4),
            row![start]
                .push((self.phase != Phase::Ready).then(|| pill(tr("重置"), Msg::Reset)))
                .spacing(12)
                .align_y(Center),
        ]
        .spacing(19)
        .align_x(Center);
        if let Some(remaining) = self.before_reset {
            let label = trf!("恢复上次进度 · 剩余 {}", clock_text(remaining));
            clock = clock.push(
                button(text(label).size(13))
                    .style(style::soft)
                    .padding([6, 10])
                    .on_press(Msg::RestoreProgress),
            );
        } else if self.phase == Phase::Done {
            clock = clock.push(pill(
                if self.rest {
                    tr("返回专注")
                } else {
                    tr("准备休息")
                },
                Msg::Switch,
            ));
        } else {
            clock = clock.push(
                text(tr("隐藏窗口后继续计时，退出程序后停止"))
                    .style(secondary)
                    .size(12),
            );
        }
        clock.into()
    }

    pub(in crate::productivity) fn view(&self) -> Element<'_, Msg> {
        let rest_name = if self.long_break() {
            tr("长休息")
        } else {
            tr("休息")
        };
        let name = if self.rest { rest_name } else { tr("专注") };
        let tab = |rest: bool, label: &'static str| {
            let selected = self.rest == rest;
            let label = text(label).size(14).font(BOLD);
            let label = if !selected && !self.can_edit() {
                label.style(secondary)
            } else {
                label
            };
            button(container(label).center_x(Fill))
                .width(Fill)
                .style(selectable(selected))
                .padding([8, 5])
                .on_press_maybe((self.can_edit() && !selected).then_some(Msg::Switch))
        };
        let mode = row![tab(false, tr("专注")), tab(true, rest_name)].spacing(5);
        let mut presets = row![].spacing(5);
        let choices = if self.rest {
            [5, 10, 15, 20]
        } else {
            [15, 25, 45, 60]
        };
        for n in choices {
            presets = presets.push(
                button(container(text(n.to_string()).size(14)).center_x(Fill))
                    .width(Fill)
                    .padding([9, 6])
                    .style(selectable(self.value() == Some(n)))
                    .on_press_maybe(self.can_edit().then_some(Msg::Preset(n))),
            );
        }
        let duration = text_input(tr("时长"), &self.minutes)
            .style(style::field)
            .width(68)
            .padding(8)
            .size(14);
        let duration = if self.can_edit() {
            duration.on_input(Msg::Minutes).on_submit(Msg::Toggle)
        } else {
            duration
        };
        let tip = if self.value().is_none() {
            tr("请填写 1 到 240 的整数")
        } else if self.can_edit() {
            tr("自定义 1 到 240 分钟")
        } else {
            tr("重置后可切换模式或更改时长")
        };
        let mut controls = column![
            mode,
            presets,
            row![duration, text(tr("分钟")).size(13)]
                .align_y(Center)
                .spacing(8),
            text(tip).style(secondary).size(12),
            line(),
        ]
        .spacing(12);
        if !self.rest {
            controls = controls.push(
                text_input(tr("本轮专注目标（选填）"), &self.subject)
                    .style(style::field)
                    .on_input(Msg::Subject)
                    .on_submit_maybe(
                        (self.can_edit() && self.value().is_some()).then_some(Msg::Toggle),
                    )
                    .padding(8)
                    .size(13),
            );
        }
        controls = controls
            .push(Space::new().height(Fill))
            .push(text(tr("本次启动后已完成")).size(12).style(secondary))
            .push(
                text(trf!("{} 轮专注    {} 分钟", self.rounds, self.total))
                    .font(BOLD)
                    .size(16),
            );
        row![
            container(self.clock(name)).center(Fill),
            container(controls)
                .height(Fill)
                .width(265)
                .style(card)
                .padding(18)
        ]
        .spacing(15)
        .height(Fill)
        .padding(8)
        .into()
    }
}
