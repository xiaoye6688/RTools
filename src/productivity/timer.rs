mod view;

use super::Msg;
use rtools_i18n::{tr, trf};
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
    break_minutes: [u32; 2],
    before_reset: Option<Duration>,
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
            break_minutes: [5, 15],
            before_reset: None,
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

    fn long_break(&self) -> bool {
        self.rounds > 0 && self.rounds.is_multiple_of(4)
    }

    fn switch(&mut self) {
        // 每四轮的长休息有独立时长。切换模式不让空值覆盖上一次有效设置。
        let index = usize::from(self.long_break());
        if let Some(minutes) = self.value() {
            if self.rest {
                self.break_minutes[index] = minutes;
            } else {
                self.last_focus = minutes;
            }
        }
        self.rest = !self.rest;
        self.phase = Phase::Ready;
        self.before_reset = None;
        self.minutes = if self.rest {
            self.break_minutes[index]
        } else {
            self.last_focus
        }
        .to_string();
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
                self.notice = Some(tr("休息结束，可以开始下一轮专注").into());
            } else {
                self.rounds = self.rounds.saturating_add(1);
                self.total = self.total.saturating_add(self.last_focus);
                self.notice = Some(trf!("已完成 {} 分钟专注，休息一下吧", self.last_focus));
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
                    self.before_reset = None;
                    self.phase = Phase::Ready;
                }
            }
            Msg::Preset(n) if self.can_edit() && (1..=MAX_MINUTES).contains(&n) => {
                self.minutes = n.to_string();
                self.before_reset = None;
                self.phase = Phase::Ready;
            }
            Msg::Subject(value) => self.subject = value.chars().take(60).collect(),
            Msg::Switch if self.can_edit() => self.switch(),
            Msg::Toggle => {
                self.before_reset = None;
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
            Msg::Reset if self.phase != Phase::Ready => {
                self.before_reset = (!self.can_edit()).then(|| self.remaining(now));
                self.phase = Phase::Ready;
            }
            Msg::RestoreProgress => {
                // 重置后经过的时间不计入专注。恢复到暂停状态，由用户决定何时继续。
                if let Some(remaining) = self.before_reset.take() {
                    self.phase = Phase::Paused(remaining);
                }
            }
            _ => {}
        }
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

    #[test]
    fn custom_break_lengths_survive_switching_without_replacing_long_breaks() {
        let mut timer = Timer::default();
        let now = Instant::now();
        timer.update(Msg::Preset(45), now);
        timer.update(Msg::Subject("写周报".into()), now);
        timer.update(Msg::Switch, now);
        timer.update(Msg::Minutes("8".into()), now);
        timer.update(Msg::Switch, now);
        assert_eq!(timer.value(), Some(45));
        assert_eq!(timer.subject, "写周报");
        timer.rounds = 4;
        timer.update(Msg::Switch, now);
        assert_eq!(timer.value(), Some(15));
        timer.update(Msg::Preset(20), now);
        timer.update(Msg::Switch, now);
        timer.rounds = 5;
        timer.update(Msg::Switch, now);
        assert_eq!(timer.value(), Some(8));
        timer.update(Msg::Switch, now);
        timer.rounds = 8;
        timer.update(Msg::Switch, now);
        assert_eq!(timer.value(), Some(20));
    }

    #[test]
    fn restoring_a_reset_does_not_count_time_away_or_overwrite_new_settings() {
        let mut timer = Timer::default();
        let start = Instant::now();
        timer.update(Msg::Preset(1), start);
        timer.update(Msg::Toggle, start);
        timer.update(Msg::Reset, start + Duration::from_secs(23));
        let later = start + Duration::from_secs(300);
        timer.update(Msg::RestoreProgress, later);
        assert_eq!(timer.phase, Phase::Paused(Duration::from_secs(37)));
        assert_eq!((timer.rounds, timer.total), (0, 0));
        timer.update(Msg::Reset, later);
        timer.update(Msg::Preset(25), later);
        timer.update(Msg::RestoreProgress, later);
        assert_eq!(timer.phase, Phase::Ready);
        assert_eq!(timer.value(), Some(25));
    }
}
