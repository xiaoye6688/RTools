use super::*;

#[test]
fn explicit_clear_stays_empty_until_a_new_input_or_command() {
    for (id, mode) in [
        ("timestamp", 0),
        ("timestamp", 5),
        ("crypto-tool", 14),
        ("crypto-tool", 15),
    ] {
        let mut panel = Panel::default();
        let _ = panel.open(id, "");
        let _ = panel.update(Msg::Mode(mode));
        let old = panel.revision;
        let _ = panel.update(Msg::Clear);
        let _ = panel.update(Msg::Ready(
            old,
            Ok(Output {
                text: "old".into(),
                ..Default::default()
            }),
        ));
        assert!(!panel.busy && !panel.copy_ready() && panel.preview.is_empty());
        assert!(panel.inputs[0].vacant());
        let _ = panel.update(Msg::Run);
        assert!(panel.busy);
    }
}

#[test]
fn uuid_quantity_has_its_own_draft_and_rejects_old_imports() {
    let mut panel = Panel::default();
    let _ = panel.open("crypto-tool", "编码的原文");
    let pending = panel.reserve(0);
    let _ = panel.update(Msg::Mode(14));
    let _ = panel.update(Msg::Loaded(
        0,
        pending,
        Some("old.txt".into()),
        Ok("800".into()),
    ));
    assert!(panel.inputs[0].vacant());
    let _ = panel.update(Msg::Example("3"));
    let _ = panel.update(Msg::Mode(15));
    assert_eq!(panel.inputs[0].content.text(), "3");
    let _ = panel.update(Msg::Mode(4));
    assert_eq!(panel.inputs[0].content.text(), "编码的原文");
    let _ = panel.update(Msg::Mode(14));
    assert_eq!(panel.inputs[0].content.text(), "3");
    let _ = panel.update(Msg::Clear);
    let _ = panel.update(Msg::Mode(5));
    assert_eq!(panel.inputs[0].content.text(), "编码的原文");
}

#[test]
fn delayed_comparison_cannot_hide_an_import_error_or_reuse_stale_text() {
    let mut panel = Panel::default();
    let _ = panel.open("file-compare", "旧文件内容");
    let file = panel.reserve(0);
    let _ = panel.update(Msg::Edit(1, Action::Edit(Edit::Insert('右'))));
    let timer = panel.revision;
    let _ = panel.update(Msg::Loaded(
        0,
        file,
        Some("bad".into()),
        Err("无法读取".into()),
    ));
    let _ = panel.update(Msg::Timer(timer));
    assert!(matches!(panel.feedback, Some(Err(_))));
    assert!(!panel.busy && !panel.copy_ready());
    let retry = panel.reserve(0);
    let _ = panel.update(Msg::Loaded(
        0,
        retry,
        Some("good".into()),
        Ok("新内容".into()),
    ));
    assert!(panel.feedback.is_none() && panel.busy);
    assert_eq!(panel.inputs[0].content.text(), "新内容");
}

#[test]
fn swapping_a_large_completed_diff_runs_again_without_a_second_click() {
    let mut panel = Panel::default();
    let _ = panel.open("file-compare", &"a".repeat(LIVE_LIMIT + 1));
    let _ = panel.update(Msg::Run);
    let _ = panel.update(Msg::Ready(
        panel.revision,
        Ok(Output {
            text: "old".into(),
            ..Default::default()
        }),
    ));
    let _ = panel.update(Msg::Swap);
    assert!(panel.inputs[0].vacant() && !panel.inputs[1].vacant());
    assert!(!panel.copy_ready() && panel.busy && panel.feedback.is_none());
}

#[test]
fn copy_commands_wait_for_the_previous_write_and_unlock_after_failure() {
    let mut panel = Panel::default();
    let _ = panel.open("color-picker", "#000");
    let _ = panel.update(Msg::Ready(
        panel.revision,
        Output::generate("color-picker", "#000", "", 0),
    ));
    assert!(matches!(panel.copy_action(), Some(Msg::Copy)));
    // 只构造任务，绝不轮询或执行真实的剪贴板操作。
    assert_ne!(panel.update(Msg::CopyPart(0)).units(), 0);
    assert!(panel.copy_action().is_none());
    assert_eq!(panel.update(Msg::CopyPart(1)).units(), 0);
    assert_eq!(panel.update(Msg::Copy).units(), 0);
    let _ = panel.update(Msg::Copied(panel.revision, Err("模拟失败".into())));
    let copy = panel.revision;
    assert_ne!(panel.update(Msg::Copy).units(), 0);
    let _ = panel.update(Msg::Clear);
    let _ = panel.update(Msg::Copied(copy, Ok(())));
    assert!(panel.feedback.is_none() && !panel.copy_ready());
}

#[test]
fn editing_a_failed_save_path_keeps_the_image_and_discards_the_old_error() {
    let mut panel = Panel::default();
    let _ = panel.open("qr-code", "sample");
    let _ = panel.update(Msg::Ready(
        panel.revision,
        Output::generate("qr-code", "sample", "", 0),
    ));
    let _ = panel.update(Msg::SaveAs);
    assert!(matches!(panel.cancel_save_action(), Some(Msg::CancelSave)));
    assert!(panel.copy_action().is_none());
    let _ = panel.update(Msg::Path("old.png".into()));
    let _ = panel.update(Msg::Save);
    assert!(panel.cancel_save_action().is_none() && panel.copy_action().is_none());
    let _ = panel.update(Msg::CancelSave);
    assert!(panel.saving && panel.save_path.is_some());
    let _ = panel.update(Msg::Saved(panel.revision, Err("已经存在".into())));
    let _ = panel.update(Msg::Path("next.png".into()));
    assert!(panel.feedback.is_none() && !panel.saving);
    assert_eq!(panel.save_path.as_deref(), Some("next.png"));
    let _ = panel.update(Msg::CancelSave);
    assert!(panel.copy_action().is_some() && panel.output.image.is_some());
    assert!(panel.cancel_save_action().is_none());
}

#[test]
fn a_pending_copy_cannot_race_a_second_copy_after_recalculation() {
    let mut panel = Panel::default();
    let _ = panel.open("calculator", "20+1");
    let first = panel.revision;
    let _ = panel.update(Msg::Ready(
        first,
        Output::generate("calculator", "20+1", "", 0),
    ));
    let _ = panel.update(Msg::Copy);
    let _ = panel.update(Msg::Example("6*7"));
    let _ = panel.update(Msg::Ready(
        panel.revision,
        Output::generate("calculator", "6*7", "", 0),
    ));
    assert!(panel.copy_action().is_none());
    let _ = panel.update(Msg::Copied(first, Ok(())));
    assert!(panel.feedback.is_none() && panel.copy_action().is_some());
    assert_eq!(panel.output.text, "42");
}
