use super::emoji::find_symbols;
use super::*;
use tempfile::tempdir;

fn change(panel: &mut Panel, msg: Msg) {
    let _ = panel.update(msg);
}

fn type_body(panel: &mut Panel, value: &str) {
    change(
        panel,
        Msg::Body(text_editor::Action::Edit(text_editor::Edit::Paste(
            std::sync::Arc::new(value.to_owned()),
        ))),
    );
}

#[test]
fn snippets_survive_edit_search_and_delete_only_on_confirmation() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    panel.reload(tmp.path());
    assert!(!tmp.path().join("snippets.json").exists());
    change(&mut panel, Msg::Title("给客户".into()));
    type_body(&mut panel, "第一行\n第二行 Rust");
    change(&mut panel, Msg::Save);
    let persisted = Library::load(tmp.path()).unwrap();
    assert_eq!(persisted.rows[0].body, "第一行\n第二行 Rust");
    assert!(persisted.rows[0].matches("rust"));
    assert!(persisted.rows[0].matches("客户"));
    assert!(!persisted.rows[0].matches("java"));
    change(&mut panel, Msg::Title("新标题".into()));
    change(&mut panel, Msg::Save);
    assert_eq!(Library::load(tmp.path()).unwrap().rows[0].title, "新标题");
    change(&mut panel, Msg::ConfirmDelete);
    change(&mut panel, Msg::AskDelete);
    change(&mut panel, Msg::CancelDelete);
    assert_eq!(Library::load(tmp.path()).unwrap().rows.len(), 1);
    change(&mut panel, Msg::AskDelete);
    change(&mut panel, Msg::ConfirmDelete);
    assert!(Library::load(tmp.path()).unwrap().rows.is_empty());
}

#[test]
fn external_changes_and_broken_json_never_destroy_drafts_or_files() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    panel.reload(tmp.path());
    type_body(&mut panel, "未保存");
    change(&mut panel, Msg::Select(None));
    assert_eq!(panel.body.text(), "未保存");
    let file = tmp.path().join("snippets.json");
    fs::write(&file, b"{invalid").unwrap();
    change(&mut panel, Msg::Save);
    assert!(panel.feedback.as_ref().unwrap().is_err());
    assert!(panel.dirty);
    assert_eq!(panel.body.text(), "未保存");
    assert_eq!(fs::read(&file).unwrap(), b"{invalid");
    let mut second = Panel::default();
    second.reload(tmp.path());
    assert!(second.load_error.is_some());
    change(&mut second, Msg::Save);
    assert_eq!(fs::read(&file).unwrap(), b"{invalid");
}

#[test]
fn switching_tools_keeps_the_draft_and_a_failed_delete_keeps_the_row() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    panel.reload(tmp.path());
    type_body(&mut panel, "正文草稿");
    let _ = panel.open_in("emoji", tmp.path());
    assert!(panel.dirty);
    assert_eq!(panel.body.text(), "正文草稿");
    let _ = panel.open_in("snippets", tmp.path());
    assert_eq!(panel.library.path, tmp.path().join("snippets.json"));
    change(&mut panel, Msg::Save);
    let file = tmp.path().join("snippets.json");
    fs::write(&file, b"[]").unwrap();
    change(&mut panel, Msg::AskDelete);
    change(&mut panel, Msg::ConfirmDelete);
    assert!(panel.feedback.as_ref().unwrap().is_err());
    assert_eq!(panel.library.rows[0].body, "正文草稿");
    assert_eq!(fs::read(file).unwrap(), b"[]");
}

#[test]
fn clearing_search_or_leaving_emoji_keeps_the_current_draft() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    let _ = panel.open_in("snippets", tmp.path());
    type_body(&mut panel, "未保存正文");
    change(&mut panel, Msg::Search("筛选".into()));
    let _ = panel.update(panel.back_action().unwrap());
    assert!(panel.dirty && panel.query.is_empty() && panel.copy_action().is_some());
    let _ = panel.open_in("emoji", tmp.path());
    change(&mut panel, Msg::Group(1));
    assert!(panel.copy_action().is_none());
    let _ = panel.update(panel.back_action().unwrap());
    assert!(panel.back_action().is_none());
    let _ = panel.open_in("snippets", tmp.path());
    assert_eq!(panel.body.text(), "未保存正文");
}

#[test]
fn filter_tracks_the_displayed_row_but_never_discards_a_draft() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    panel.reload(tmp.path());
    for label in ["first", "second"] {
        change(&mut panel, Msg::Select(None));
        type_body(&mut panel, label);
        change(&mut panel, Msg::Save);
    }
    change(&mut panel, Msg::Search("FIRST".into()));
    assert_eq!(panel.body.text(), "first");
    change(&mut panel, Msg::Title("未保存".into()));
    change(&mut panel, Msg::Search("second".into()));
    assert_eq!(panel.title, "未保存");
    assert!(panel.dirty);
    change(&mut panel, Msg::Revert);
    assert_eq!(panel.body.text(), "second");
    change(&mut panel, Msg::AskDelete);
    change(&mut panel, Msg::ConfirmDelete);
    assert_eq!(panel.query, "second");
    assert!(panel.index.is_none() && panel.body.is_empty());
    change(&mut panel, Msg::ClearSearch);
    assert_eq!(panel.body.text(), "first");
}

#[test]
fn save_copy_keeps_original_and_preserves_a_matching_filter() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    panel.reload(tmp.path());
    change(&mut panel, Msg::Title("回复".into()));
    type_body(&mut panel, "收到");
    change(&mut panel, Msg::Save);
    change(&mut panel, Msg::Search("回复".into()));
    type_body(&mut panel, "修改");
    let edited = panel.body.text();
    change(&mut panel, Msg::SaveCopy);
    let rows = Library::load(tmp.path()).unwrap().rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "回复（副本）");
    assert_eq!(rows[0].body, edited);
    assert_eq!(rows[1].title, "回复");
    assert_eq!(rows[1].body, "收到");
    assert_eq!(panel.index, Some(0));
    assert_eq!(panel.query, "回复");
    assert!(!panel.dirty);
}

#[test]
fn emoji_search_and_group_can_be_changed_independently() {
    let tmp = tempdir().unwrap();
    let mut panel = Panel::default();
    let _ = panel.open_in("emoji", tmp.path());
    change(&mut panel, Msg::Group(2));
    change(&mut panel, Msg::Search("咖啡".into()));
    assert_eq!(panel.group, 2);
    assert!(find_symbols(panel.group, &panel.query).is_empty());
    change(&mut panel, Msg::Group(0));
    assert_eq!(
        find_symbols(panel.group, &panel.query),
        vec![("☕", "咖啡")]
    );
    change(&mut panel, Msg::Group(1));
    change(&mut panel, Msg::ClearSearch);
    assert_eq!(panel.group, 1);
    assert!(panel.query.is_empty());
}

#[test]
fn oversized_data_leaves_previous_version_intact() {
    let tmp = tempdir().unwrap();
    let mut db = Library::load(tmp.path()).unwrap();
    db.replace(vec![Snippet {
        title: "".into(),
        body: "ok".into(),
    }])
    .unwrap();
    let prior = db.snapshot.clone();
    assert!(
        db.replace(vec![Snippet {
            title: "".into(),
            body: "a".repeat(MAX_SIZE)
        }])
        .is_err()
    );
    assert_eq!(read_file(&db.path).unwrap(), prior);
    assert_eq!(db.rows[0].body, "ok");
}

#[test]
fn search_by_alias_category_and_whole_unicode_sequence() {
    let all = find_symbols(0, "");
    assert!(all.len() >= 200);
    assert_eq!(
        all.iter()
            .map(|p| p.0)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        all.len()
    );
    assert_eq!(find_symbols(0, "点赞"), vec![("👍", "点赞")]);
    assert_eq!(find_symbols(0, "❤️"), vec![("❤️", "红心")]);
    assert!(find_symbols(0, "手势").contains(&("✌️", "胜利")));
    assert!(find_symbols(2, "咖啡").is_empty());
    assert_eq!(find_symbols(0, "COFFEE"), vec![("☕", "咖啡")]);
}
