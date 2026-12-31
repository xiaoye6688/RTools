use super::super::Panel;
use super::*;
fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

#[test]
fn accepts_compact_and_localized_time_but_rejects_invalid_clock_values() {
    for time in ["930", "0930", " 9：30 ", "09:30"] {
        assert_eq!(event_time(time).unwrap(), "09:30");
    }
    assert_eq!(event_time("").unwrap(), "");
    assert_eq!(event_time("2359").unwrap(), "23:59");
    for time in ["24:00", "2460", "960", "9", "9点半"] {
        assert!(event_time(time).is_err(), "{time}");
    }
}

#[test]
fn cancelling_delete_keeps_the_edit_and_reopening_requires_fresh_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("agenda.json");
    let today = day("2024-02-29");
    let mut app = Calendar::from_path(today, &path);
    let _ = app.update(Msg::Title("晨会".into()), &path);
    let _ = app.update(Msg::Save, &path);
    assert_eq!(app.feedback, Some(Ok("已添加日程")));
    let original = load_agenda(&path).unwrap();
    let _ = app.update(Msg::Edit(0), &path);
    let _ = app.update(Msg::Title("项目晨会".into()), &path);
    let _ = app.update(Msg::Time("930".into()), &path);
    for cancel in [Msg::Cancel, Msg::Save] {
        let _ = app.update(Msg::Delete, &path);
        assert!(app.confirm_delete);
        let _ = app.view(today);
        let _ = app.update(cancel, &path);
        assert!(!app.confirm_delete);
        assert_eq!(app.editing, Some(0));
        assert_eq!(app.draft.title, "项目晨会");
        assert_eq!(app.draft.time, "930");
        assert_eq!(load_agenda(&path).unwrap(), original);
    }
    let _ = app.update(Msg::Delete, &path);
    app.reopen(today);
    let _ = app.update(Msg::Delete, &path);
    assert!(app.confirm_delete);
    assert_eq!(load_agenda(&path).unwrap(), original);
    let _ = app.update(app.back_action().unwrap(), &path);
    assert!(app.back_action().is_none());
    let _ = app.update(Msg::Save, &path);
    assert_eq!(app.feedback, Some(Ok("已保存修改")));
    let saved = load_agenda(&path).unwrap();
    assert_eq!(saved[&today.to_string()][0].title, "项目晨会");
    assert_eq!(saved[&today.to_string()][0].time, "09:30");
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
    assert_eq!(app.feedback, Some(Ok("已删除日程")));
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
