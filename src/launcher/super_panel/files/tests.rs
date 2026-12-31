use super::*;
use crate::launcher::super_panel::{Language, Selection};

#[test]
fn local_launch_keeps_existing_pins_and_respects_limit() {
    let base = std::env::temp_dir();
    let selected = [base.join("one.mp4"), base.join("二.png")];
    let mut state = State::default();
    assert_eq!(add_files(&mut state, &selected).unwrap(), 2);
    assert_eq!(add_files(&mut state, &selected).unwrap(), 0);
    assert_eq!(names(&selected), "one.mp4\n二.png");
    assert!(state.is_pinned(selected[1].to_str().unwrap()));
    let excess = (0..MAX_PINS)
        .map(|i| base.join(i.to_string()))
        .collect::<Vec<_>>();
    assert!(add_files(&mut state, &excess).is_err());
    assert_eq!(state.pins.len(), 2);
}

#[test]
fn old_hash_cannot_replace_the_latest_selection() {
    let mut panel = Panel::new(&Default::default());
    panel.replace(Ok(Selection::Files(vec!["a".into()])), Language::Smart);
    panel.file_page(Page::Hashing);
    let ticket = panel.revision;
    let cancel = panel.session.cancelled.clone();
    panel.clear();
    panel.finish_hash(ticket, Err("late".into()));
    assert!(panel.session.notice.is_none());
    assert!(cancel.load(Ordering::Acquire));
}

#[test]
fn media_job_survives_hide_and_ignores_outdated_completions() {
    let mut panel = Panel::new(&Default::default());
    let cancel = Arc::<AtomicBool>::default();
    panel.transfer = Some(Transfer {
        ticket: 7,
        cancel: cancel.clone(),
        result: None,
        progress: "test",
    });
    panel.clear();
    assert!(!cancel.load(Ordering::Acquire));
    panel.finish_conversion(6, Ok("late".into()));
    assert!(panel.transfer.as_ref().unwrap().result.is_none());
    panel.dismiss_transfer(7);
    assert!(cancel.load(Ordering::Acquire));
    panel.finish_conversion(7, Err("cancel".into()));
    panel.dismiss_transfer(7);
    assert!(panel.transfer.is_none());
}
