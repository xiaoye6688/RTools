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
    pub(super) fn reopen(&mut self, today: NaiveDate) {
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

    pub(super) fn update(&mut self, msg: Msg, path: &Path) -> Task<Msg> {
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
}

#[cfg(test)]
mod tests {
    use super::super::Panel;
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
