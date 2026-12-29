use super::Msg;
use crate::style::{self, ACCENT, BOLD, card, line, pill, secondary, selectable, soft};
use iced::{
    Center, Element, Fill,
    widget::{Space, button, column, container, progress_bar, row, text, text_input},
};
use std::time::{Duration, Instant};

const MAX_MINUTES: u32 = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Running(Instant),
    Paused(Duration),
    Done,
}

pub(super) struct Timer {
    phase: Phase,
    rest: bool,
    minutes: String,
    last_focus: u32,
    subject: String,
    notice: Option<String>,
    rounds: u32,
    total: u32,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            phase: Phase::Ready,
            rest: false,
            minutes: "25".into(),
            last_focus: 25,
            subject: String::new(),
            notice: None,
            rounds: 0,
            total: 0,
        }
    }
}

fn clock_text(remaining: Duration) -> String {
    let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0);
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl Timer {
    pub(super) fn running(&self) -> bool {
        matches!(self.phase, Phase::Running(_))
    }
    pub(super) fn due(&self, now: Instant) -> bool {
        matches!(self.phase,Phase::Running(end) if end<=now)
    }
    pub(super) fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn value(&self) -> Option<u32> {
        self.minutes
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_MINUTES).contains(n))
    }

    fn can_edit(&self) -> bool {
        matches!(self.phase, Phase::Ready | Phase::Done)
    }

    fn duration(&self) -> Duration {
        Duration::from_secs(u64::from(self.value().unwrap_or_default()) * 60)
    }

    fn remaining(&self, now: Instant) -> Duration {
        match self.phase {
            Phase::Ready => self.duration(),
            Phase::Running(end) => end.saturating_duration_since(now),
            Phase::Paused(value) => value,
            Phase::Done => Duration::ZERO,
        }
    }

    // Deadline-based timing avoids drifting when the window is hidden or a tick is delayed.
    fn observe(&mut self, now: Instant) -> bool {
        if self.due(now) {
            self.phase = Phase::Done;
            if self.rest {
                self.notice = Some("休息结束，可以开始下一轮专注".into());
            } else {
                self.rounds = self.rounds.saturating_add(1);
                self.total = self.total.saturating_add(self.last_focus);
                self.notice = Some(format!("已完成 {} 分钟专注，休息一下吧", self.last_focus));
            }
            return true;
        }
        false
    }

    pub(super) fn update(&mut self, msg: Msg, now: Instant) {
        if self.observe(now) {
            return;
        }
        match msg {
            Msg::Minutes(raw) if self.can_edit() => {
                if raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) {
                    self.minutes = raw;
                    self.phase = Phase::Ready;
                }
            }
            Msg::Preset(n) if self.can_edit() && (1..=MAX_MINUTES).contains(&n) => {
                self.minutes = n.to_string();
                self.phase = Phase::Ready;
            }
            Msg::Subject(value) => self.subject = value.chars().take(60).collect(),
            Msg::Switch if self.can_edit() => {
                if !self.rest
                    && let Some(minutes) = self.value()
                {
                    self.last_focus = minutes;
                }
                self.rest = !self.rest;
                self.phase = Phase::Ready;
                self.minutes = if self.rest {
                    if self.rounds > 0 && self.rounds.is_multiple_of(4) {
                        "15".into()
                    } else {
                        "5".into()
                    }
                } else {
                    self.last_focus.to_string()
                };
            }
            Msg::Toggle => {
                self.phase = match self.phase {
                    Phase::Ready | Phase::Done => {
                        let Some(minutes) = self.value() else { return };
                        if !self.rest {
                            self.last_focus = minutes;
                        }
                        Phase::Running(now + self.duration())
                    }
                    Phase::Running(end) => Phase::Paused(end.saturating_duration_since(now)),
                    Phase::Paused(remaining) => Phase::Running(now + remaining),
                };
            }
            Msg::Reset => self.phase = Phase::Ready,
            _ => {}
        }
    }

    fn clock(&self, name: &str) -> Element<'_, Msg> {
        let remaining = self.remaining(Instant::now());
        let progress = 1.0 - remaining.as_secs_f32() / self.duration().as_secs_f32().max(1.);
        let (label, toggle) = match self.phase {
            Phase::Ready => (format!("准备{name}"), "开始"),
            Phase::Running(_) => (format!("{name}中"), "暂停"),
            Phase::Paused(_) => ("已暂停".into(), "继续"),
            Phase::Done => (format!("{name}结束"), "再来一轮"),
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
            bar: ACCENT.into(),
            border: iced::Border::default().rounded(5.),
        });
        let mut clock = column![
            text(label).size(16).font(BOLD).color(ACCENT),
            text(clock_text(remaining)).size(64).font(BOLD),
            bar,
            Space::new().height(4),
            row![start, pill("重置", Msg::Reset)]
                .spacing(12)
                .align_y(Center),
        ]
        .spacing(19)
        .align_x(Center);
        if self.phase == Phase::Done {
            clock = clock.push(pill(
                if self.rest {
                    "返回专注"
                } else {
                    "准备休息"
                },
                Msg::Switch,
            ));
        } else {
            clock = clock.push(
                text("隐藏窗口后继续计时，退出程序后停止")
                    .style(secondary)
                    .size(12),
            );
        }
        clock.into()
    }

    pub(super) fn view(&self) -> Element<'_, Msg> {
        let name = if self.rest { "休息" } else { "专注" };
        let mode = row![
            text(format!("{name}时长")).font(BOLD).size(16),
            Space::new().width(Fill),
            button(
                text(if self.rest {
                    "切换到专注"
                } else {
                    "切换到休息"
                })
                .size(13)
            )
            .style(soft)
            .padding([6, 8])
            .on_press_maybe(self.can_edit().then_some(Msg::Switch))
        ]
        .align_y(Center);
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
        let duration = text_input("25", &self.minutes)
            .width(68)
            .padding(8)
            .size(14);
        let duration = if self.can_edit() {
            duration.on_input(Msg::Minutes).on_submit(Msg::Toggle)
        } else {
            duration
        };
        let tip = if self.value().is_none() {
            "请填写 1 到 240 的整数"
        } else if self.can_edit() {
            "自定义 1 到 240 分钟"
        } else {
            "重置后可更改时长"
        };
        let mut controls = column![
            mode,
            presets,
            row![duration, text("分钟").size(13)]
                .align_y(Center)
                .spacing(8),
            text(tip).style(secondary).size(12),
            line(),
        ]
        .spacing(12);
        if !self.rest {
            controls = controls.push(
                text_input("本轮专注目标（选填）", &self.subject)
                    .on_input(Msg::Subject)
                    .padding(8)
                    .size(13),
            );
        }
        controls = controls
            .push(Space::new().height(Fill))
            .push(text("本次启动后已完成").size(12).style(secondary))
            .push(
                text(format!("{} 轮专注    {} 分钟", self.rounds, self.total))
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

#[cfg(test)]
mod tests {
    use super::super::Panel;
    use super::*;
    #[test]
    fn timer_resume_preserves_subseconds_and_notifies_once() {
        let start = Instant::now();
        let mut panel = Panel::default();
        let timer = &mut panel.timer;
        timer.update(Msg::Preset(1), start);
        timer.update(Msg::Toggle, start);
        timer.update(Msg::Toggle, start + Duration::from_millis(1250));
        assert_eq!(timer.remaining(start), Duration::from_millis(58750));
        assert_eq!(clock_text(timer.remaining(start)), "00:59");
        let resumed = start + Duration::from_secs(200);
        timer.update(Msg::Toggle, resumed);
        timer.update(Msg::Minutes("15".into()), resumed);
        assert_eq!(timer.value(), Some(1));
        timer.update(Msg::Tick, resumed + Duration::from_secs(120));
        assert_eq!(timer.phase, Phase::Done);
        assert_eq!((timer.rounds, timer.total), (1, 1));
        assert!(panel.take_notice().is_some());
        panel
            .timer
            .update(Msg::Tick, resumed + Duration::from_secs(140));
        assert!(panel.take_notice().is_none());
    }

    #[test]
    fn reopening_at_deadline_delivers_notice_through_update() {
        let mut panel = Panel::default();
        panel.timer.phase = Phase::Running(Instant::now());
        let _ = panel.open("focus");
        assert!(matches!(panel.timer.phase, Phase::Running(_)));
        let _ = panel.update(Msg::Tick);
        assert!(panel.take_notice().is_some());
        let _ = panel.update(Msg::Tick);
        assert!(panel.take_notice().is_none());
    }

    #[test]
    fn empty_minutes_and_breaks_cannot_inflate_counts() {
        let mut timer = Timer::default();
        let now = Instant::now();
        for invalid in ["", "0", "241"] {
            timer.update(Msg::Minutes(invalid.into()), now);
            timer.update(Msg::Toggle, now);
            assert_eq!(timer.phase, Phase::Ready);
        }
        timer.update(Msg::Preset(45), now);
        timer.update(Msg::Switch, now);
        timer.update(Msg::Toggle, now);
        timer.observe(now + Duration::from_secs(300));
        assert_eq!(timer.phase, Phase::Done);
        assert_eq!(timer.rounds, 0);
        timer.update(Msg::Switch, now);
        assert_eq!(timer.value(), Some(45));
        timer.update(Msg::Toggle, now);
        timer.update(Msg::Reset, now);
        assert!(!timer.observe(now + Duration::from_secs(4000)));
    }
}
