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
fn hashes_wrap_evenly_without_modifying_copied_text() {
    let mut panel = Panel::new(&Default::default());
    let original = FileHashes {
        bytes: 3,
        sha256: "0123456789abcdef".repeat(4),
        sha1: "0123456789".repeat(4),
        md5: "0123456789abcdef".repeat(2),
    };
    panel.session.files = vec!["first.pdf".into(), "two words.txt".into()];
    panel.file_page(Page::Hashes(vec![original.clone(), original.clone()]));
    let expected: [&[usize]; 3] = [&[32, 32], &[20, 20], &[32]];
    for (index, choice) in panel.detail_choices().iter().enumerate() {
        let hex = digest(&original, index);
        let widths = choice.hint.lines().map(str::len).collect::<Vec<_>>();
        assert_eq!(widths, expected[index]);
        assert_eq!(choice.hint.replace('\n', ""), hex);
        assert_eq!(
            panel.digest_text(index).unwrap(),
            format!("{hex}  first.pdf\n{hex}  two words.txt")
        );
    }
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
