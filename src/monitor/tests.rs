use super::*;

fn simulated() -> Panel {
    let mut panel = Panel::default();
    let data = Sample {
        processes: vec![
            Entry::new("浏览器".into(), 23, 100, 30., 200),
            Entry::new("Code.EXE".into(), 123, 100, 50., 80),
            Entry::new("Code Helper".into(), 12, 100, 50., 100),
        ],
        ..Default::default()
    };
    let _ = panel.update(Msg::Sampled(0, Ok(Arc::new(data))));
    panel
}

fn order(panel: &Panel) -> Vec<u32> {
    panel
        .filtered
        .iter()
        .map(|&i| panel.data.processes[i].pid)
        .collect()
}

#[test]
fn back_dismisses_menu_then_restores_filtered_rows() {
    let mut panel = simulated();
    let _ = panel.update(Msg::Search("#23".into()));
    let _ = panel.update(Msg::MenuAt(23, 100, iced::Point::ORIGIN));
    let _ = panel.update(panel.back_action().unwrap());
    assert!(!panel.popup_open() && panel.ending.is_none());
    assert_eq!(order(&panel), [23]);
    let _ = panel.update(panel.back_action().unwrap());
    assert_eq!(order(&panel), [12, 123, 23]);
    assert!(panel.back_action().is_none());
}

#[test]
fn filter_by_unicode_name_or_pid() {
    let mut panel = simulated();
    for (query, expected) in [
        (" code ", vec![12, 123]),
        ("浏览", vec![23]),
        ("23", vec![123, 23]),
        ("#23", vec![23]),
        ("#4", vec![]),
    ] {
        let _ = panel.update(Msg::Search(query.into()));
        assert_eq!(order(&panel), expected);
    }
}

#[test]
fn descending_cpu_and_memory_use_pid_to_break_ties() {
    let mut panel = simulated();
    assert_eq!(order(&panel), [12, 123, 23]);
    let _ = panel.update(Msg::Sort(Sort::Memory));
    assert_eq!(order(&panel), [23, 12, 123]);
    let _ = panel.update(Msg::Sort(Sort::Memory));
    assert_eq!(order(&panel), [123, 12, 23]);
    let _ = panel.update(Msg::Sort(Sort::Pid));
    assert_eq!(order(&panel), [12, 23, 123]);
}

#[test]
fn discarded_response_and_failed_refresh_keep_previous_values() {
    let mut panel = simulated();
    panel.ticket = 2;
    panel.busy = true;
    let _ = panel.update(Msg::Sampled(1, Ok(Arc::default())));
    assert!(panel.busy);
    assert_eq!(order(&panel), [12, 123, 23]);
    let _ = panel.update(Msg::Sampled(2, Err("模拟错误".into())));
    assert!(!panel.busy);
    assert!(panel.error.is_some());
    assert_eq!(order(&panel), [12, 123, 23]);
}

#[test]
fn closing_releases_the_snapshot_and_preserves_monitor_preferences() {
    let mut panel = Panel::smoke_sample();
    let _ = panel.update(Msg::Sort(Sort::Name));
    let snapshot = Arc::downgrade(&panel.data);
    let _ = panel.update(Msg::Refresh);
    let ticket = panel.ticket;
    panel.close();
    assert!(snapshot.upgrade().is_none());
    assert_eq!(panel.filtered.capacity(), 0);
    assert_eq!(panel.sort, Sort::Name);
    assert!(!panel.descending && !panel.automatic);
    let _ = panel.update(Msg::Sampled(ticket, Ok(simulated().data)));
    assert!(panel.data.processes.is_empty() && !panel.busy);
}

#[test]
fn values_and_scroll_range_are_bounded() {
    assert_eq!(percent(f32::NAN), 0.);
    assert_eq!(percent(200.), 100.);
    assert_eq!(memory_label(1024 * 1024 * 1024), "1.00 GiB");
    assert_eq!(row_range(0, 0), (0, 0));
    assert_eq!(row_range(500, 1000), (491, 520));
    assert_eq!(row_range(800, 4), (0, 4));
}

#[test]
fn context_menu_freezes_the_snapshot_and_cancel_never_submits() {
    let mut panel = simulated();
    panel.busy = true;
    let previous = panel.ticket;
    let _ = panel.update(Msg::MenuAt(123, 100, iced::Point::ORIGIN));
    let ticket = panel.ticket;
    assert!(panel.popup_open() && !panel.busy);
    let _ = panel.update(Msg::Tick);
    let _ = panel.update(Msg::Sampled(previous, Ok(Arc::default())));
    let _ = panel.update(Msg::Sort(Sort::Name));
    assert_eq!(order(&panel), [12, 123, 23]);
    // A menu click alone must never submit, even if an old confirmation is queued.
    let _ = panel.update(Msg::ConfirmEnd(ticket));
    assert!(panel.ending.is_none());
    let _ = panel.update(Msg::AskEnd);
    assert_eq!(panel.prompt.as_ref().unwrap().target.name, "Code.EXE");
    let _ = panel.update(Msg::Dismiss);
    let _ = panel.update(Msg::ConfirmEnd(ticket));
    assert!(panel.ending.is_none() && !panel.popup_open());
    let _ = panel.update(Msg::Tick);
    assert!(panel.busy);
}

#[test]
fn stale_targets_and_repeated_confirmations_cannot_submit_twice() {
    let mut panel = simulated();
    let _ = panel.update(Msg::MenuAt(123, 101, iced::Point::ORIGIN));
    assert!(!panel.popup_open());
    let _ = panel.update(Msg::MenuAt(123, 100, iced::Point::ORIGIN));
    let stale = panel.ticket;
    let _ = panel.update(Msg::Dismiss);
    let _ = panel.update(Msg::MenuAt(23, 100, iced::Point::ORIGIN));
    let _ = panel.update(Msg::AskEnd);
    let _ = panel.update(Msg::ConfirmEnd(stale));
    assert!(panel.ending.is_none());
    let ticket = panel.ticket;
    // Drop the task without polling it. No OS request is made for a simulated PID.
    let _ = panel.update(Msg::ConfirmEnd(ticket));
    assert_eq!(panel.ending, Some(23));
    assert!(!panel.popup_open());
    let duplicate = panel.update(Msg::ConfirmEnd(ticket));
    assert_eq!(duplicate.units(), 0);
    let _ = panel.update(Msg::Ended(stale, Ok(())));
    assert_eq!(panel.ending, Some(23));
    let _ = panel.update(Msg::Ended(ticket, Err("没有权限".into())));
    assert!(panel.busy && panel.ending.is_none());
    assert_eq!(panel.outcome, Some(Err("没有权限".into())));
}

#[test]
fn end_notice_keeps_the_confirmed_pid_for_localized_display() {
    let mut panel = simulated();
    let _ = panel.update(Msg::MenuAt(123, 100, iced::Point::ORIGIN));
    let _ = panel.update(Msg::AskEnd);
    let ticket = panel.ticket;
    // 仅验证界面状态，不轮询任务或向真实进程发送结束请求。
    let _ = panel.update(Msg::ConfirmEnd(ticket));
    let _ = panel.update(Msg::Ended(ticket, Ok(())));
    assert_eq!(panel.outcome, Some(Ok(123)));
    let _ = panel.view();
}

#[test]
fn right_click_hits_only_a_visible_row_and_opens_confirmation() {
    use iced::{
        Event, Point, Rectangle, Renderer, Size,
        advanced::{Layout, Shell, clipboard, layout, widget::Tree},
        mouse::{Button, Cursor, Event as Mouse},
    };
    let mut panel = Panel::smoke_sample();
    let click = |panel: &Panel, point: Point, which: Button| {
        let renderer = Renderer::new(crate::style::FONT, 14.into());
        let size = Size::new(720., 440.);
        let mut view = panel.layer(panel.view(), |msg| msg);
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        let mut messages = Vec::new();
        for event in [
            Mouse::CursorMoved { position: point },
            Mouse::ButtonPressed(which),
            Mouse::ButtonReleased(which),
        ] {
            view.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&node),
                Cursor::Available(point),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
        }
        messages
    };
    let point = Point::new(122., 168.);
    let menu = click(&panel, point, Button::Right);
    assert!(
        matches!(menu.as_slice(), [Msg::MenuAt(10_000, 1, at)] if *at == point),
        "{menu:?}"
    );
    assert!(click(&panel, Point::new(713., point.y), Button::Right).is_empty());
    let _ = panel.update(menu[0].clone());
    assert!(matches!(
        click(&panel, Point::new(40., 128.), Button::Left).as_slice(),
        [Msg::Dismiss]
    ));
    let choose = click(
        &panel,
        Point::new(point.x + 42., point.y + 55.),
        Button::Left,
    );
    assert!(matches!(choose.as_slice(), [Msg::AskEnd]), "{choose:?}");
    let _ = panel.update(Msg::AskEnd);
    assert!(matches!(
        click(&panel, Point::new(20., 10.), Button::Left).as_slice(),
        [Msg::Dismiss]
    ));
}
