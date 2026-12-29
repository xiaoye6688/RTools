use super::*;
use std::fs;

fn sandbox() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    (dir, root)
}

#[test]
fn tabs_keep_independent_lists_pending_text_custom_paths_and_errors() {
    let (_tmp, root) = sandbox();
    let mut panel = Panel::default();
    let source = root.join("笔记.txt");
    let _ = panel.dropped(source.clone());
    let custom = root.join("自定义.zip").to_string_lossy().into_owned();
    let _ = panel.update(Msg::Output(custom.clone()));
    let _ = panel.update(Msg::Source("未输入完".into()));
    let _ = panel.update(Msg::Mode(true));
    assert!(panel.form.empty());
    let _ = panel.dropped(source.clone());
    assert!(matches!(panel.form.result, Some(Err(_))));
    let _ = panel.update(Msg::Mode(false));
    assert_eq!(panel.form.sources, [source]);
    assert_eq!(panel.form.source, "未输入完");
    assert_eq!(panel.form.output, custom);
    assert!(panel.form.manual_output && panel.form.result.is_none());
    let _ = panel.update(Msg::ResetOutput);
    assert_eq!(Path::new(&panel.form.output), root.join("笔记.zip"));
    let _ = panel.update(Msg::Mode(true));
    assert!(matches!(panel.form.result, Some(Err(_))));
    let _ = panel.update(Msg::Clear);
    let _ = panel.update(Msg::Mode(false));
    assert_eq!(panel.form.source, "未输入完");
}

#[test]
fn switching_to_unpack_carries_a_single_zip_without_writing_files() {
    let (_tmp, root) = sandbox();
    let zip = root.join("资料.ZIP");
    let mut panel = Panel::default();
    let _ = panel.update(Msg::Source(format!("\"{}\"", zip.display())));
    let _ = panel.update(Msg::Mode(true));
    assert!(!panel.other.source.is_empty());
    assert!(panel.unpack);
    assert_eq!(panel.form.sources, [zip]);
    assert_eq!(Path::new(&panel.form.output), root.join("资料_解压"));
    let _ = panel.update(Msg::Confirm);
    assert!(!panel.confirming && panel.running.is_none());
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn transferring_the_same_zip_keeps_the_custom_extraction_target() {
    let (_tmp, root) = sandbox();
    let mut panel = Panel::default();
    let zip = root.join("素材.ZIP");
    let target = root.join("我的目录");
    let _ = panel.dropped(zip.clone());
    let _ = panel.update(Msg::Transfer);
    let _ = panel.update(Msg::Output(target.to_string_lossy().into_owned()));
    let _ = panel.update(Msg::Mode(false));
    let _ = panel.update(Msg::Transfer);
    assert!(panel.unpack && !panel.replacing && !panel.confirming);
    assert_eq!(panel.form.sources, [zip]);
    assert_eq!(Path::new(&panel.form.output), target);
    assert!(panel.form.manual_output && panel.running.is_none());
}

#[test]
fn transferring_a_result_requires_confirmation_before_replacing_an_unrelated_draft() {
    let (_tmp, root) = sandbox();
    let mut panel = Panel::default();
    let _ = panel.update(Msg::Mode(true));
    let old = root.join("旧资料.zip");
    let _ = panel.dropped(old.clone());
    let _ = panel.update(Msg::Mode(false));
    let _ = panel.dropped(root.join("新资料.txt"));
    panel.running = Some(Job::default());
    let _ = panel.update(Msg::Finished(Ok("已压缩 1 项".to_owned())));
    let _ = panel.update(Msg::Mode(false));
    assert!(matches!(panel.form.result, Some(Ok(_))));
    let _ = panel.update(Msg::Transfer);
    assert!(panel.replacing && !panel.unpack);
    let _ = panel.update(Msg::Cancel);
    let _ = panel.update(Msg::ReplaceDraft);
    assert!(!panel.replacing && !panel.unpack);
    assert_eq!(panel.other.sources, [old]);
    let _ = panel.update(Msg::Transfer);
    let _ = panel.update(Msg::ReplaceDraft);
    assert!(panel.unpack && !panel.confirming && panel.running.is_none());
    assert_eq!(panel.form.sources, [root.join("新资料.zip")]);
    assert_eq!(Path::new(&panel.form.output), root.join("新资料_解压"));
    let _ = panel.update(Msg::Confirm);
    assert!(panel.running.is_none());
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn extracted_directory_can_be_repacked_only_after_review() {
    let (_tmp, root) = sandbox();
    let mut panel = Panel::default();
    let _ = panel.update(Msg::Mode(true));
    let _ = panel.dropped(root.join("资料.2.zip"));
    panel.running = Some(Job::default());
    let _ = panel.update(Msg::Transfer);
    assert!(panel.unpack && !panel.replacing);
    let _ = panel.update(Msg::Finished(Ok("已解压 3 项".into())));
    let _ = panel.update(Msg::Transfer);
    assert!(!panel.unpack && !panel.confirming);
    assert_eq!(panel.form.sources, [root.join("资料.2_解压")]);
    assert_eq!(Path::new(&panel.form.output), root.join("资料.2_解压.zip"));
    let _ = panel.update(Msg::Review);
    assert!(panel.confirming && panel.running.is_none());
    let _ = panel.update(Msg::Cancel);
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn input_path_cannot_be_the_output_and_rejected_selections_are_atomic() {
    let (_tmp, root) = sandbox();
    let zip = root.join("资料.zip");
    let mut panel = Panel::default();
    let _ = panel.dropped(zip.clone());
    let _ = panel.update(Msg::Output(zip.to_string_lossy().into_owned()));
    let _ = panel.update(Msg::Review);
    assert!(!panel.confirming && matches!(panel.form.result, Some(Err(_))));
    assert!(
        panel
            .use_selection(&[root.join("新文件"), "相对路径".into()])
            .is_err()
    );
    assert_eq!(panel.form.sources, [zip]);
}
