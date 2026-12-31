use super::*;

#[test]
fn file_paths_as_text_keep_spaces_and_order_without_a_trailing_newline() {
    let paths = [
        PathBuf::from("中文 文件.txt"),
        PathBuf::from("b.txt"),
        PathBuf::from("已固定"),
    ];
    assert_eq!(path_lines(&paths).unwrap(), "中文 文件.txt\nb.txt\n已固定");
}

// History::new 只打开临时数据目录。这里不调用 poll 或复制接口。
#[test]
fn clearing_search_keeps_filter_and_disarms_stale_actions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut history = History::new(tmp.path().to_owned());
    let mut panel = Panel::default();
    let _ = panel.update(Msg::Filter(Filter::Pinned), Some(&mut history));
    let _ = panel.update(Msg::Search("示例".into()), Some(&mut history));
    let _ = panel.update(Msg::AskRemove(31), Some(&mut history));
    assert!(panel.selection == Selection::Remove(31));
    let _ = panel.update(Msg::ClearSearch, Some(&mut history));
    assert!(panel.query.is_empty());
    assert_eq!(panel.filter, Filter::Pinned);
    let _ = panel.update(Msg::ConfirmRemove(31), Some(&mut history));
    assert!(panel.feedback.is_none());
    let preview = panel.update(Msg::Preview(22), Some(&mut history));
    assert_eq!(preview.units(), 2, "需要同时恢复回车焦点和滚动位置");
    let _ = panel.update(Msg::Filter(Filter::All), Some(&mut history));
    assert!(panel.selection == Selection::None);
}

#[test]
fn back_closes_preview_before_clearing_search_and_filter() {
    let tmp = tempfile::tempdir().unwrap();
    let mut history = History::new(tmp.path().to_owned());
    let mut panel = Panel::default();
    for message in [
        Msg::Filter(Filter::Pinned),
        Msg::Search("关键词".into()),
        Msg::Preview(87),
    ] {
        let _ = panel.update(message, Some(&mut history));
    }
    assert!(panel.preview_copy(&history).is_none());
    let _ = panel.update(panel.back_action().unwrap(), Some(&mut history));
    assert_eq!(panel.query, "关键词");
    let _ = panel.update(panel.back_action().unwrap(), Some(&mut history));
    assert!(panel.query.is_empty() && panel.filter == Filter::Pinned);
    let _ = panel.update(panel.back_action().unwrap(), Some(&mut history));
    assert!(panel.filter == Filter::All && panel.back_action().is_none());
}

#[test]
fn removal_requires_the_same_id_and_a_missing_entry_reports_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let mut history = History::new(tmp.path().to_owned());
    let mut panel = Panel::default();
    let _ = panel.update(Msg::AskRemove(31), Some(&mut history));
    let _ = panel.update(Msg::ConfirmRemove(32), Some(&mut history));
    assert!(panel.feedback.is_none());
    let _ = panel.update(Msg::AskClear, Some(&mut history));
    let _ = panel.update(Msg::Cancel, Some(&mut history));
    let _ = panel.update(Msg::ConfirmClear, Some(&mut history));
    assert!(panel.feedback.is_none());
    let _ = panel.update(Msg::AskRemove(31), Some(&mut history));
    let _ = panel.update(Msg::ConfirmRemove(31), Some(&mut history));
    assert_eq!(panel.feedback.as_deref(), Some("这条记录已失效"));
}

#[test]
fn clear_requires_confirmation_and_can_preserve_favorites() {
    let mut history = History::sample();
    let mut panel = Panel::default();
    let _ = panel.update(Msg::ClearUnpinned, Some(&mut history));
    assert_eq!(history.entries().len(), 6);
    let _ = panel.update(Msg::AskClear, Some(&mut history));
    let _ = panel.update(Msg::Cancel, Some(&mut history));
    let _ = panel.update(Msg::ClearUnpinned, Some(&mut history));
    assert_eq!(history.entries().len(), 6);
    let _ = panel.update(Msg::AskClear, Some(&mut history));
    let _ = panel.update(Msg::ClearUnpinned, Some(&mut history));
    assert_eq!(history.entries().len(), 2);
    assert!(history.entries().iter().all(|entry| entry.pinned));
    let _ = panel.update(Msg::ConfirmClear, Some(&mut history));
    assert_eq!(history.entries().len(), 2);
}

#[test]
fn delayed_preview_cannot_revive_an_old_session_or_disarm_a_removal() {
    let mut history = History::sample();
    let mut panel = Panel::default();
    let _ = panel.open(Some(&history));
    let _ = panel.update(Msg::Preview(2), Some(&mut history));
    let generation = panel.generation;
    let image = preview::Content::Image(iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]));
    let _ = panel.update(
        Msg::Loaded(2, generation, Ok(image.clone())),
        Some(&mut history),
    );
    assert!(panel.image_preview_ready());
    panel.reset();
    assert!(!panel.image_preview_ready());
    let _ = panel.open(Some(&history));
    let _ = panel.update(Msg::Preview(2), Some(&mut history));
    let _ = panel.update(
        Msg::Loaded(2, generation, Ok(image.clone())),
        Some(&mut history),
    );
    assert!(!panel.image_preview_ready());
    let _ = panel.update(Msg::AskRemove(1), Some(&mut history));
    let _ = panel.update(Msg::Loaded(2, generation, Ok(image)), Some(&mut history));
    assert!(!panel.image_preview_ready());
    assert!(panel.selection == Selection::Remove(1));
}

#[test]
fn closing_drops_the_decoded_preview_and_rejects_a_late_load_without_clearing_history() {
    let mut history = History::sample();
    let mut panel = Panel::default();
    let _ = panel.open(Some(&history));
    let _ = panel.update(Msg::Preview(2), Some(&mut history));
    let generation = panel.generation;
    let image = preview::Content::Image(iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]));
    let _ = panel.update(
        Msg::Loaded(2, generation, Ok(image.clone())),
        Some(&mut history),
    );
    assert!(panel.image_preview_ready());
    panel.close();
    assert!(panel.preview.is_none() && panel.thumbnails.is_none());
    panel.sync_thumbnails(&history);
    assert!(panel.thumbnails.is_none());
    let _ = panel.update(Msg::Loaded(2, generation, Ok(image)), Some(&mut history));
    assert!(panel.preview.is_none());
    assert_eq!(history.entries().len(), 6);
}

#[test]
fn thumbnails_follow_entry_ids_and_evict_removed_content() {
    let mut history = History::sample();
    let mut panel = Panel::default();
    let _ = panel.open(Some(&history));
    let thumbnails = panel.thumbnails.as_ref().unwrap();
    assert_eq!(thumbnails.len(), 1);
    let original = thumbnails[&2].id();
    assert!(history.toggle_pin(2));
    panel.sync_thumbnails(&history);
    assert_eq!(panel.thumbnails.as_ref().unwrap()[&2].id(), original);
    let _ = panel.update(Msg::Preview(2), Some(&mut history));
    panel.preview = Some(Ok(preview::Content::Image(
        panel.thumbnails.as_ref().unwrap()[&2].clone(),
    )));
    assert!(history.remove(2));
    panel.sync_thumbnails(&history);
    assert!(panel.thumbnails.as_ref().unwrap().is_empty());
    assert!(panel.preview.is_none());
}

#[test]
fn closing_does_not_discard_an_already_requested_image_copy() {
    let mut history = History::sample();
    let mut panel = Panel::default();
    let _ = panel.open(Some(&history));
    let _ = panel.update(Msg::Preview(3), Some(&mut history));
    let generation = panel.generation;
    panel.preview = Some(Ok(preview::Content::Files(vec![true])));
    panel.saving = true;
    panel.close();
    assert!(panel.preview.is_none() && panel.saving);
    assert!(panel.thumbnails.is_none());
    let late = preview::Content::Files(vec![true]);
    let _ = panel.update(Msg::Loaded(3, generation, Ok(late)), Some(&mut history));
    assert!(panel.preview.is_none());
    let _ = panel.update(
        Msg::ImageSaved(3, generation, Err("模拟保存失败".into())),
        Some(&mut history),
    );
    assert!(!panel.saving);
    assert_eq!(panel.feedback.as_deref(), Some("模拟保存失败"));
}

#[test]
fn delayed_image_file_task_does_not_override_a_new_search() {
    let mut history = History::sample();
    let mut panel = Panel::default();
    let _ = panel.update(Msg::Preview(3), Some(&mut history));
    let generation = panel.generation;
    panel.saving = true;
    let _ = panel.update(Msg::Search("abc".to_owned()), Some(&mut history));
    let _ = panel.update(
        Msg::ImageSaved(3, generation, Err("stale".to_owned())),
        Some(&mut history),
    );
    assert!(panel.feedback.is_none());
    assert!(!panel.saving);
    assert_eq!(panel.query, "abc");
}
