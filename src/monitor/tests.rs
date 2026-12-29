use super::*;

fn simulated() -> Panel {
    let mut panel = Panel::default();
    let data = Sample {
        processes: vec![
            Entry::new("浏览器".into(), 23, 30., 200),
            Entry::new("Code.EXE".into(), 123, 50., 80),
            Entry::new("Code Helper".into(), 12, 50., 100),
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
fn values_and_scroll_range_are_bounded() {
    assert_eq!(percent(f32::NAN), 0.);
    assert_eq!(percent(200.), 100.);
    assert_eq!(memory_label(1024 * 1024 * 1024), "1.00 GiB");
    assert_eq!(row_range(0, 0), (0, 0));
    assert_eq!(row_range(500, 1000), (491, 520));
    assert_eq!(row_range(800, 4), (0, 4));
}
