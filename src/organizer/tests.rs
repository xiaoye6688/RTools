use super::*;
use text_editor::{Action, Edit};

#[test]
fn back_keeps_todo_draft_and_disarms_pending_delete_first() {
    let mut panel = Panel::default();
    let mut state = State::default();
    for message in [
        Msg::Input("准备发票".into()),
        Msg::Submit,
        Msg::Input("草稿".into()),
        Msg::Filter(Filter::Pending),
        Msg::Search("发票".into()),
        Msg::AskDelete(0),
    ] {
        let _ = panel.update(message, &mut state);
    }
    let _ = panel.update(panel.back_action().unwrap(), &mut state);
    assert_eq!(panel.search, "发票");
    let _ = panel.update(Msg::ConfirmDelete(0), &mut state);
    assert_eq!(state.todos.len(), 1);
    let _ = panel.update(panel.back_action().unwrap(), &mut state);
    let _ = panel.update(panel.back_action().unwrap(), &mut state);
    assert!(panel.back_action().is_none());
    assert_eq!(panel.input(), "草稿");
}

#[test]
fn undo_redo_restore_multiline_content_and_are_scoped_to_one_note() {
    let mut panel = Panel::default();
    let mut state = State::default();
    let _ = panel.open("memo", &state);
    let paste = |value: &str| Msg::Body(Action::Edit(Edit::Paste(value.to_owned().into())));
    assert!(panel.update(paste("旧内容\n项目"), &mut state).0);
    let original = state.notes[0].body.clone();
    assert!(!panel.update(Msg::Body(Action::SelectAll), &mut state).0);
    assert!(panel.update(paste("新内容"), &mut state).0);
    assert!(panel.update(Msg::Undo, &mut state).0);
    assert_eq!(state.notes[0].body, original);
    assert_eq!(panel.body.text(), original);
    assert!(panel.update(Msg::Redo, &mut state).0);
    assert_eq!(state.notes[0].body, "新内容");
    assert!(panel.update(Msg::Undo, &mut state).0);
    assert!(panel.update(paste("修改"), &mut state).0);
    assert!(!panel.update(Msg::Redo, &mut state).0);
    assert!(!panel.update(Msg::NewNote, &mut state).0);
    assert!(!panel.update(Msg::Undo, &mut state).0);
    assert!(panel.body.text().is_empty());
}

#[test]
fn notes_are_created_on_first_edit_and_reopened_without_losing_markdown() {
    let mut panel = Panel::default();
    let mut state = State::default();
    let _ = panel.open("memo", &state);
    assert!(!panel.update(Msg::NewNote, &mut state).0);
    assert!(state.notes.is_empty());
    assert!(panel.update(Msg::Title("周报".into()), &mut state).0);
    let body = "# 本周\n- [x] Rust UI\n- [ ] 发布包";
    let paste = Msg::Body(Action::Edit(Edit::Paste(body.to_owned().into())));
    assert!(panel.update(paste, &mut state).0);
    assert!(!panel.update(Msg::Body(Action::SelectAll), &mut state).0);
    assert!(!panel.update(Msg::NewNote, &mut state).0);
    assert!(panel.update(Msg::Title("另一条".into()), &mut state).0);
    assert!(matches_note(&state.notes[1], "rust ui"));
    assert!(matches_note(&state.notes[1], "周报"));
    assert!(!matches_note(&state.notes[0], "周报"));
    assert!(!panel.update(Msg::Select(1), &mut state).0);
    assert_eq!(panel.body.text().replace("\r\n", "\n"), body);
    assert_eq!(view::preview("整理内容\n下一行", 3), "整理内…");
    let _ = panel.view(&state);
}

#[test]
fn delete_confirmation_is_bound_to_current_note() {
    let mut state = State {
        notes: vec![Note::default(), Note::default()],
        ..Default::default()
    };
    let mut panel = Panel::default();
    let _ = panel.open("memo", &state);
    assert!(!panel.update(Msg::AskDelete(0), &mut state).0);
    assert!(!panel.update(Msg::Select(1), &mut state).0);
    assert!(!panel.update(Msg::ConfirmDelete(0), &mut state).0);
    assert_eq!(state.notes.len(), 2);
    assert!(!panel.update(Msg::AskDelete(1), &mut state).0);
    assert!(panel.update(Msg::ConfirmDelete(1), &mut state).0);
    assert_eq!(panel.selected, Some(0));
    assert!(!panel.update(Msg::AskDelete(0), &mut state).0);
    assert!(panel.update(Msg::ConfirmDelete(0), &mut state).0);
    assert!(panel.selected.is_none() && state.notes.is_empty());
    let _ = panel.view(&state);
}

#[test]
fn task_draft_and_original_indices_survive_filters_and_deletions() {
    let mut panel = Panel::default();
    let mut state = State::default();
    let _ = panel.open("todo", &state);
    for value in ["第二件", "第一件"] {
        assert!(!panel.update(Msg::Input(value.into()), &mut state).0);
        assert!(panel.update(Msg::Submit, &mut state).0);
    }
    assert!(panel.update(Msg::Toggle(0, true), &mut state).0);
    assert!(!panel.update(Msg::Filter(Filter::Pending), &mut state).0);
    assert!(!panel.filter.includes(&state.todos[0]));
    assert!(panel.filter.includes(&state.todos[1]));
    assert!(!panel.update(Msg::Input("新事项".into()), &mut state).0);
    assert!(!panel.update(Msg::Edit(1), &mut state).0);
    assert!(!panel.update(Msg::Input("修改第二件".into()), &mut state).0);
    assert!(!panel.update(Msg::Filter(Filter::Done), &mut state).0);
    assert!(!panel.update(Msg::AskDelete(0), &mut state).0);
    let _ = panel.view(&state);
    assert!(panel.update(Msg::ConfirmDelete(0), &mut state).0);
    assert!(panel.update(Msg::Submit, &mut state).0);
    assert_eq!(state.todos[0].title, "修改第二件");
    assert_eq!(panel.input(), "新事项");
    assert!(panel.update(Msg::Submit, &mut state).0);
    assert_eq!(panel.filter, Filter::All);
    assert_eq!(state.todos[0].title, "新事项");
    assert!(!panel.update(Msg::Input("   ".into()), &mut state).0);
    assert!(!panel.update(Msg::Submit, &mut state).0);
    let _ = panel.view(&state);
}

#[test]
fn deleting_a_filtered_note_never_selects_a_hidden_neighbor_and_can_be_undone() {
    let mut state = State::default();
    let mut panel = Panel::default();
    let _ = panel.open("memo", &state);
    for name in ["其他", "Rust 中文", "草稿"] {
        let _ = panel.update(Msg::NewNote, &mut state);
        let _ = panel.update(Msg::Title(name.into()), &mut state);
    }
    let _ = panel.update(Msg::Search("中文".into()), &mut state);
    let _ = panel.update(Msg::Select(1), &mut state);
    let _ = panel.update(Msg::AskDelete(1), &mut state);
    assert!(panel.update(Msg::ConfirmDelete(1), &mut state).0);
    assert!(panel.selected.is_none());
    let _ = panel.view(&state);
    assert!(panel.update(Msg::UndoDelete, &mut state).0);
    assert_eq!(panel.selected, Some(1));
    assert_eq!(panel.search, "中文");
    assert_eq!(state.notes[1].title, "Rust 中文");
    assert!(!panel.update(Msg::UndoDelete, &mut state).0);
}

#[test]
fn filtered_todo_restore_keeps_the_edit_target_and_new_draft() {
    let mut state = State::default();
    let mut panel = Panel::default();
    let _ = panel.open("todo", &state);
    for name in ["测试", "Rust 开发"] {
        let _ = panel.update(Msg::Input(name.into()), &mut state);
        let _ = panel.update(Msg::Submit, &mut state);
    }
    let _ = panel.update(Msg::Input("明日计划".into()), &mut state);
    let _ = panel.update(Msg::Edit(1), &mut state);
    let _ = panel.update(Msg::Input("新标题".into()), &mut state);
    let _ = panel.update(Msg::AskDelete(1), &mut state);
    assert!(!panel.update(Msg::ConfirmDelete(1), &mut state).0);
    let _ = panel.update(Msg::Search("rust".into()), &mut state);
    let _ = panel.update(Msg::AskDelete(0), &mut state);
    assert!(panel.update(Msg::ConfirmDelete(0), &mut state).0);
    let _ = panel.update(Msg::Filter(Filter::Done), &mut state);
    let _ = panel.view(&state);
    assert!(panel.update(Msg::UndoDelete, &mut state).0);
    assert_eq!(panel.filter, Filter::All);
    assert_eq!(panel.search, "rust");
    assert!(panel.update(Msg::Submit, &mut state).0);
    assert_eq!(state.todos[1].title, "新标题");
    assert_eq!(state.todos[0].title, "Rust 开发");
    assert_eq!(panel.input(), "明日计划");
    assert!(panel.search.is_empty());
}
