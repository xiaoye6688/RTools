use super::*;

#[test]
fn clearing_or_disabling_revokes_delayed_reads() {
    let dir = Sandbox::new();
    let mut history = dir.history();
    let first = Arc::downgrade(&history.capture_scope);
    assert_eq!(first.strong_count(), 1);
    history.clear_unpinned();
    assert_eq!(first.strong_count(), 0);
    let second = Arc::downgrade(&history.capture_scope);
    history.clear();
    assert_eq!(second.strong_count(), 0);
    let third = Arc::downgrade(&history.capture_scope);
    drop(history);
    assert_eq!(third.strong_count(), 0);
}

#[test]
fn rendered_version_is_consumed_once_even_when_content_is_excluded() {
    let dir = Sandbox::new();
    let mut history = dir.history();
    history.observe(Some(1), |_, _| panic!("baseline"));
    history.observe(Some(2), |_, _| {
        platform::Read::Rendered(3, Some(text("延迟生成")))
    });
    assert!(history.finish_capture());
    history.observe(Some(3), |_, _| panic!("rendered version already observed"));
    assert!(history.capture.is_none());
    history.observe(Some(4), |_, _| platform::Read::Rendered(5, None));
    assert!(!history.finish_capture());
    history.observe(Some(5), |_, _| panic!("excluded version already observed"));
    assert!(history.capture.is_none());
    history.observe(Some(6), |_, _| platform::Read::Value(text("下一项")));
    assert!(history.finish_capture());
    assert_eq!(history.entries().len(), 2);
    assert_eq!(history.entries()[0].text, "下一项");
}
