//! Native local calendar and focus timer. No calendar accounts or network access.

mod calendar;
mod timer;

use calendar::Calendar;
use chrono::{Local, NaiveDate};
use iced::{Element, Subscription, Task};
use std::time::{Duration, Instant};
use timer::Timer;

#[derive(Debug, Clone)]
pub enum Msg {
    Select(NaiveDate),
    Month(i32),
    Today,
    DateInput(String),
    Jump,
    Title(String),
    Time(String),
    Edit(usize),
    Save,
    Cancel,
    Delete,
    Minutes(String),
    Preset(u32),
    Subject(String),
    Toggle,
    Reset,
    RestoreProgress,
    Switch,
    Tick,
}

#[derive(Default)]
pub struct Panel {
    calendar: Option<Calendar>,
    show_calendar: bool,
    timer: Timer,
}

impl Panel {
    pub(crate) fn calendar_back(&self) -> Option<Msg> {
        self.calendar.as_ref()?.back_action()
    }

    pub fn open(&mut self, id: &str) -> Task<Msg> {
        self.show_calendar = id == "calendar";
        if self.show_calendar {
            let today = Local::now().date_naive();
            let calendar = self.calendar.get_or_insert_with(|| Calendar::load(today));
            calendar.reopen(today);
        }
        // Complete through update so the host always consumes the notice, even
        // if the panel is reopened between the deadline and the next tick.
        if self.timer.due(Instant::now()) {
            Task::done(Msg::Tick)
        } else {
            Task::none()
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        if self.show_calendar
            && let Some(calendar) = &self.calendar
        {
            return calendar.view(Local::now().date_naive());
        }
        self.timer.view()
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        // A timer may expire while the calendar or a different tool is visible.
        if !self.show_calendar || matches!(msg, Msg::Tick) {
            self.timer.update(msg, Instant::now());
        } else if let Some(calendar) = &mut self.calendar {
            return calendar.update(msg, &rtools_store::data_dir().join("calendar.json"));
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        if self.timer.running() {
            iced::time::every(Duration::from_secs(1)).map(|_| Msg::Tick)
        } else {
            Subscription::none()
        }
    }

    /// Consume exactly one completion notification without stealing keyboard focus.
    pub fn take_notice(&mut self) -> Option<String> {
        self.timer.take_notice()
    }
}
