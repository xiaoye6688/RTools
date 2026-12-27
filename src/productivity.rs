//! Native local calendar and focus timer. No calendar accounts or network access.
use crate::style::{self, ACCENT, BOLD, action, card, line, pill, secondary, selectable, soft};
use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveTime};
use iced::{
    Center, Element, Fill, Subscription, Task,
    widget::{
        Space, button, column, container, operation, progress_bar, row, scrollable, text,
        text_input,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
    time::{Duration, Instant},
};

const DAY_NAMES: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
const TITLE_INPUT: &str = "calendar-event-title";
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_MINUTES: u32 = 240;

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
    pub fn open(&mut self, id: &str) -> Task<Msg> {
        self.show_calendar = id == "calendar";
        if self.show_calendar {
            let today = Local::now().date_naive();
            let calendar = self.calendar.get_or_insert_with(|| Calendar::load(today));
            if calendar.date == calendar.last_today
                && today != calendar.last_today
                && !calendar.has_draft()
            {
                calendar.select(today);
            }
            calendar.last_today = today;
        }
        // Complete through update so the host always consumes the notice, even
        // if the panel is reopened between the deadline and the next tick.
        if matches!(self.timer.phase, Phase::Running(end) if end <= Instant::now()) {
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
            return calendar.update(msg, &ztools_store::data_dir().join("calendar.json"));
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        if matches!(self.timer.phase, Phase::Running(_)) {
            iced::time::every(Duration::from_secs(1)).map(|_| Msg::Tick)
        } else {
            Subscription::none()
        }
    }

    /// Consume exactly one completion notification without stealing keyboard focus.
    pub fn take_notice(&mut self) -> Option<String> {
        self.timer.notice.take()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Appointment {
    time: String,
    title: String,
}

type Agenda = BTreeMap<String, Vec<Appointment>>;

fn load_agenda(path: &Path) -> io::Result<Agenda> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Agenda::new()),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "日程文件过大"));
    }
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

fn write_agenda(path: &Path, entries: &Agenda) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("缺少数据目录"))?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, entries).map_err(io::Error::other)?;
    if temp.as_file().metadata()?.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("日程文件过大"));
    }
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

struct Calendar {
    date: NaiveDate,
    last_today: NaiveDate,
    preferred_day: u32,
    jump: String,
    agenda: Agenda,
    read_only: bool,
    draft: Appointment,
    editing: Option<usize>,
    confirm_delete: bool,
    error: Option<&'static str>,
}

fn valid_date(day: &NaiveDate) -> bool {
    (1..=9999).contains(&day.year())
}

fn month_start(date: NaiveDate) -> NaiveDate {
    date.with_day(1).expect("each month has a first day")
}

fn grid_start(date: NaiveDate) -> NaiveDate {
    let first = month_start(date);
    first - Days::new(first.weekday().num_days_from_monday().into())
}

fn parse_date(raw: &str) -> Option<NaiveDate> {
    let input = raw.trim().replace('/', "-");
    let format = if input.contains('-') {
        "%Y-%m-%d"
    } else {
        "%Y%m%d"
    };
    NaiveDate::parse_from_str(&input, format)
        .ok()
        .filter(valid_date)
}

impl Calendar {
    fn load(today: NaiveDate) -> Self {
        Self::from_path(today, &ztools_store::data_dir().join("calendar.json"))
    }

    fn from_path(today: NaiveDate, path: &Path) -> Self {
        let entries = load_agenda(path);
        Self {
            date: today,
            last_today: today,
            preferred_day: today.day(),
            jump: today.to_string(),
            read_only: entries.is_err(),
            agenda: entries.unwrap_or_default(),
            editing: None,
            draft: Appointment {
                time: String::new(),
                title: String::new(),
            },
            confirm_delete: false,
            error: None,
        }
    }

    fn has_draft(&self) -> bool {
        self.editing.is_some() || !self.draft.time.is_empty() || !self.draft.title.is_empty()
    }

    fn dirty(&self) -> bool {
        if let Some(index) = self.editing {
            self.agenda
                .get(&self.date.to_string())
                .and_then(|day| day.get(index))
                != Some(&self.draft)
        } else {
            self.has_draft()
        }
    }

    fn clear(&mut self) {
        self.draft.time.clear();
        self.draft.title.clear();
        self.editing = None;
        self.error = None;
        self.confirm_delete = false;
    }

    fn select(&mut self, date: NaiveDate) {
        if valid_date(&date) {
            self.date = date;
            self.preferred_day = date.day();
            self.jump = date.to_string();
            self.clear();
        }
    }

    fn change_month(&mut self, delta: i32) {
        let months = Months::new(delta.unsigned_abs());
        let first = month_start(self.date);
        let next = if delta < 0 {
            first.checked_sub_months(months)
        } else {
            first.checked_add_months(months)
        };
        if let Some(next) = next.filter(valid_date) {
            // Jan 31 → Feb 28 → Mar 31. Preserve the user's preferred day when February clamps it.
            let day = self.preferred_day;
            let last = (next + Months::new(1) - Days::new(1)).day();
            if let Some(date) = next.with_day(day.min(last)) {
                self.select(date);
                self.preferred_day = day;
            }
        }
    }

    fn commit(&mut self, path: &Path, deleting: bool) -> Result<(), &'static str> {
        if self.read_only {
            return Err("日程文件无法读取，已停止写入");
        }
        let mut next = self.agenda.clone();
        let key = self.date.to_string();
        let day = next.entry(key.clone()).or_default();
        if let Some(index) = self.editing {
            if index >= day.len() {
                return Err("找不到该日程");
            }
            day.remove(index);
        } else if deleting {
            return Err("请先选择日程");
        }
        if !deleting {
            let title = self.draft.title.trim();
            if title.is_empty() || title.chars().count() > 100 {
                return Err("标题需为 1 到 100 个字符");
            }
            let raw = self.draft.time.trim();
            let time = if raw.is_empty() {
                String::new()
            } else {
                NaiveTime::parse_from_str(raw, "%H:%M")
                    .map_err(|_| "请填写有效时间，如 09:30")?
                    .format("%H:%M")
                    .to_string()
            };
            day.push(Appointment {
                time,
                title: title.into(),
            });
            day.sort_by(|a, b| a.time.cmp(&b.time));
        }
        if day.is_empty() {
            next.remove(&key);
        }
        write_agenda(path, &next).map_err(|_| "保存失败，原日程未改动")?;
        self.agenda = next;
        self.clear();
        Ok(())
    }

    fn update(&mut self, msg: Msg, path: &Path) -> Task<Msg> {
        self.error = None;
        let deleting = self.confirm_delete && matches!(msg, Msg::Delete);
        self.confirm_delete = false;
        // Changing the selected date or opening another event must not silently
        // discard the draft, including an unsaved change to an existing event.
        if matches!(
            msg,
            Msg::Select(_) | Msg::Month(_) | Msg::Today | Msg::Jump | Msg::Edit(_)
        ) && self.dirty()
        {
            self.error = Some("请先保存或取消当前日程");
            return Task::none();
        }
        match msg {
            Msg::Today => self.select(Local::now().date_naive()),
            Msg::Select(date) => self.select(date),
            Msg::Month(delta) => self.change_month(delta),
            Msg::DateInput(value) => self.jump = value.chars().take(16).collect(),
            Msg::Jump => {
                if let Some(date) = parse_date(&self.jump) {
                    self.select(date)
                } else {
                    self.error = Some("日期无效，请使用 YYYY-MM-DD")
                }
            }
            Msg::Title(value) => self.draft.title = value.chars().take(101).collect(),
            Msg::Time(value) => self.draft.time = value.chars().take(8).collect(),
            Msg::Edit(index) => {
                if let Some(item) = self
                    .agenda
                    .get(&self.date.to_string())
                    .and_then(|day| day.get(index))
                {
                    self.editing = Some(index);
                    self.draft = item.clone();
                    return operation::focus(TITLE_INPUT);
                }
            }
            Msg::Delete if !deleting => self.confirm_delete = self.editing.is_some(),
            Msg::Save | Msg::Delete => self.error = self.commit(path, deleting).err(),
            Msg::Cancel => self.clear(),
            _ => {}
        }
        Task::none()
    }

    fn view(&self, today: NaiveDate) -> Element<'_, Msg> {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Running(Instant),
    Paused(Duration),
    Done,
}

struct Timer {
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
        if matches!(self.phase, Phase::Running(end) if end <= now) {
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

    fn update(&mut self, msg: Msg, now: Instant) {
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

    fn view(&self) -> Element<'_, Msg> {
        let remaining = self.remaining(Instant::now());
        let progress = 1.0 - remaining.as_secs_f32() / self.duration().as_secs_f32().max(1.);
        let name = if self.rest { "休息" } else { "专注" };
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
            container(clock).center(Fill),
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
    use super::*;

    fn day(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    #[test]
    fn leap_february_keeps_the_requested_day() {
        let root = tempfile::tempdir().unwrap();
        let mut calendar = Calendar::from_path(day("2024-01-31"), &root.path().join("test.json"));
        calendar.change_month(1);
        assert_eq!(calendar.date, day("20240229"));
        calendar.change_month(1);
        assert_eq!(calendar.date, day("2024/03/31"));
        calendar.change_month(-3);
        assert_eq!(calendar.date, day("2023-12-31"));
        assert!(parse_date("2023-02-29").is_none());
        assert!(parse_date("2023-11-31").is_none());
        assert!(parse_date("0000-01-01").is_none());
    }

    #[test]
    fn six_week_grid_starts_monday() {
        let start = grid_start(day("2026-03-29"));
        assert_eq!(start, day("2026-02-23"));
        assert_eq!(start + Days::new(41), day("2026-04-05"));
    }

    #[test]
    fn daily_entries_roundtrip_sort_edit_and_confirm_delete() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("agenda.json");
        let today = day("2024-02-29");
        let mut app = Calendar::from_path(today, &path);
        for (time, title) in [("12:00", "午餐"), ("", "全天安排"), ("9:30", "开会")] {
            app.draft.title = title.into();
            app.draft.time = time.into();
            app.commit(&path, false).unwrap();
        }
        let entries = load_agenda(&path).unwrap();
        let selected = &entries[&today.to_string()];
        assert_eq!(selected[0].title, "全天安排");
        assert_eq!(selected[1].time, "09:30");
        let _ = app.update(Msg::Edit(1), &path);
        let _ = app.update(Msg::Title("晨会".into()), &path);
        let _ = app.update(Msg::Save, &path);
        let entries = load_agenda(&path).unwrap();
        assert_eq!(entries[&today.to_string()][1].title, "晨会");
        let _ = app.update(Msg::Edit(0), &path);
        let _ = app.update(Msg::Delete, &path);
        assert_eq!(load_agenda(&path).unwrap(), entries);
        let _ = app.update(Msg::Delete, &path);
        assert_eq!(load_agenda(&path).unwrap()[&today.to_string()].len(), 2);
    }

    #[test]
    fn switching_dates_does_not_discard_new_or_edited_entries() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("agenda.json");
        let today = day("2024-05-15");
        let mut app = Calendar::from_path(today, &path);
        let _ = app.update(Msg::Title("新日程".into()), &path);
        let _ = app.update(Msg::Month(1), &path);
        assert_eq!(app.date, today);
        assert_eq!(app.draft.title, "新日程");
        let _ = app.update(Msg::Save, &path);
        let _ = app.update(Msg::Edit(0), &path);
        let _ = app.update(Msg::Time("14:00".into()), &path);
        let _ = app.update(Msg::Select(day("2024-06-15")), &path);
        assert_eq!(app.date, today);
        assert_eq!(app.draft.time, "14:00");
        let _ = app.update(Msg::Cancel, &path);
        let _ = app.update(Msg::Month(1), &path);
        assert_eq!(app.date, day("2024-06-15"));
    }

    #[test]
    fn invalid_times_and_damaged_files_do_not_overwrite_data() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("agenda.json");
        let today = day("2024-02-29");
        let mut app = Calendar::from_path(today, &path);
        app.draft.title = "安排".into();
        app.draft.time = "24:76".into();
        assert!(app.commit(&path, false).is_err());
        assert!(!path.exists());
        fs::write(&path, "broken").unwrap();
        let mut app = Calendar::from_path(today, &path);
        app.draft.title = "安排".into();
        assert!(app.commit(&path, false).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "broken");
    }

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
    fn can_build_both_layouts_without_runtime_state() {
        let root = tempfile::tempdir().unwrap();
        let calendar = Calendar::from_path(day("2024-02-29"), &root.path().join("agenda.json"));
        let mut app = Panel {
            calendar: Some(calendar),
            ..Panel::default()
        };
        let _ = app.view();
        let _ = app.subscription();
        app.show_calendar = true;
        let _ = app.view();
    }
}
