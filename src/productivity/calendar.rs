mod view;

use super::Msg;
use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveTime};
use iced::{Task, widget::operation};

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
};

const TITLE_INPUT: &str = "calendar-event-title";
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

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

pub(super) struct Calendar {
    date: NaiveDate,
    last_today: NaiveDate,
    preferred_day: u32,
    jump: String,
    agenda: Agenda,
    read_only: bool,
    draft: Appointment,
    editing: Option<usize>,
    confirm_delete: bool,
    feedback: Option<Result<&'static str, &'static str>>,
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

fn event_time(input: &str) -> Result<String, &'static str> {
    let mut time = input.trim().replace('：', ":");
    if time.is_empty() {
        return Ok(time);
    }
    // 允许直接键入 930 或 1430，存储仍统一使用 HH:MM。
    if matches!(time.len(), 3 | 4) && time.bytes().all(|b| b.is_ascii_digit()) {
        time.insert(time.len() - 2, ':');
    }
    NaiveTime::parse_from_str(&time, "%H:%M")
        .map(|value| value.format("%H:%M").to_string())
        .map_err(|_| "请填写有效时间，如 09:30 或 0930")
}

impl Calendar {
    pub(super) fn back_action(&self) -> Option<Msg> {
        self.confirm_delete.then_some(Msg::Cancel)
    }

    pub(super) fn reopen(&mut self, today: NaiveDate) {
        self.confirm_delete = false;
        self.feedback = None;
        if self.date == self.last_today && today != self.last_today && !self.has_draft() {
            self.select(today);
        }
        self.last_today = today;
    }
    pub(super) fn load(today: NaiveDate) -> Self {
        Self::from_path(today, &rtools_store::data_dir().join("calendar.json"))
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
            feedback: None,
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
        self.feedback = None;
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
            day.push(Appointment {
                time: event_time(&self.draft.time)?,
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

    pub(super) fn update(&mut self, msg: Msg, path: &Path) -> Task<Msg> {
        self.feedback = None;
        let confirming = std::mem::take(&mut self.confirm_delete);
        // Changing the selected date or opening another event must not silently
        // discard the draft, including an unsaved change to an existing event.
        if matches!(
            msg,
            Msg::Select(_) | Msg::Month(_) | Msg::Today | Msg::Jump | Msg::Edit(_)
        ) && self.dirty()
        {
            self.feedback = Some(Err("请先保存或取消当前日程"));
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
                    self.feedback = Some(Err("日期无效，请使用 YYYY-MM-DD"))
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
            Msg::Delete if !confirming => self.confirm_delete = self.editing.is_some(),
            // 确认中按回车或取消只关闭确认，不写入或清空正在修改的日程。
            Msg::Save | Msg::Cancel if confirming => {}
            Msg::Save | Msg::Delete => {
                let label = if confirming {
                    "已删除日程"
                } else if self.editing.is_some() {
                    "已保存修改"
                } else {
                    "已添加日程"
                };
                self.feedback = Some(self.commit(path, confirming).map(|_| label));
                if self.feedback.as_ref().is_some_and(Result::is_ok) {
                    return operation::focus(TITLE_INPUT);
                }
            }
            Msg::Cancel => self.clear(),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;
