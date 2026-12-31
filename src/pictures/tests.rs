use super::{files::*, *};
use std::io::Cursor;

mod formats;

#[test]
fn old_ocr_result_cannot_replace_a_new_capture() {
    let mut panel = Panel::default();
    panel.reset(true);
    let old = panel.token;
    panel.reset(true);
    panel.recognizing = true;
    let _ = panel.update(Msg::Done(old, Ok("旧图".into())));
    assert_eq!(panel.recognition_result(), None);
    let _ = panel.update(Msg::Done(panel.token, Ok("专注计时".into())));
    assert_eq!(panel.recognition_result(), Some("专注计时"));
}
#[test]
fn only_the_current_capture_can_be_restored_or_copied() {
    let mut panel = Panel::default();
    panel.reset(true);
    let preview = sample();
    let bytes = preview.source.clone();
    let _ = panel.open_screenshot((*bytes).clone());
    assert!(panel.previous_screenshot().is_none());
    let _ = panel.update(Msg::Loaded(panel.token, None, Ok(preview)));
    assert!(Arc::ptr_eq(&panel.previous_screenshot().unwrap(), &bytes));
    assert!(panel.copy_action().is_none());
    let _ = panel.update(Msg::Done(panel.token, Ok("文字".into())));
    assert!(panel.copy_action().is_some());
    let _ = panel.update(Msg::Recognize);
    assert!(panel.copy_action().is_none());
    let _ = panel.update(Msg::Switch);
    assert!(panel.previous_screenshot().is_some());
    let _ = panel.loaded(Some("替换文件.png".into()), ImageFormat::Png, Ok(sample()));
    assert!(panel.previous_screenshot().is_none());
    assert!(panel.copy_action().is_none());
}

#[test]
fn image_roundtrip_without_overwriting() {
    let p = sample();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("图像.jpg");
    export(&p, &path, 30).unwrap();
    assert_eq!(image::image_dimensions(&path).unwrap(), (30, 20));
    assert!(export(&p, &path, 30).is_err());
    assert!(load(vec![0, 1]).is_err());
}

#[test]
fn image_reader_limits_shared_input_and_accepts_small_files() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_file(dir.path()).is_err());
    let path = dir.path().join("sample.png");
    let image = sample();
    std::fs::write(&path, image.source.as_ref()).unwrap();
    assert_eq!(&read_file(&path).unwrap(), image.source.as_ref());
    std::fs::File::create(&path)
        .unwrap()
        .set_len(32 * 1024 * 1024 + 1)
        .unwrap();
    assert!(read_file(&path).unwrap_err().contains("32 MiB"));
}

fn sample() -> Preview {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(60, 40)
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    load(bytes.into_inner()).unwrap()
}

fn panel_with_image() -> Panel {
    let mut panel = Panel::default();
    let _ = panel.loaded(Some("sample.png".into()), ImageFormat::Png, Ok(sample()));
    panel
}

#[test]
fn selected_image_suggests_the_other_format_without_writing_files() {
    let directory = tempfile::tempdir().unwrap();
    for (name, output) in [
        ("图片.PnG", "图片-export.jpg"),
        ("图片.JPG", "图片-export.png"),
        ("图片.JpEg", "图片-export.png"),
        ("图片.WebP", "图片-export.png"),
        ("图片.BMP", "图片-export.png"),
    ] {
        let path = directory.path().join(name);
        let mut panel = Panel::default();
        let _ = panel.convert_selected(path.clone());
        let _ = panel.update(Msg::Loaded(panel.token, Some(path.clone()), Ok(sample())));
        assert_eq!(PathBuf::from(&panel.path), path);
        assert_eq!(PathBuf::from(&panel.out), directory.path().join(output));
        assert!(panel.job.is_none() && panel.preview.is_some());
        assert!(!directory.path().join(output).exists());
        let _ = panel.update(Msg::Clear);
        assert!(panel.out.is_empty() && panel.preview.is_none());
    }
}

#[test]
fn conversion_choice_applies_only_to_its_successful_load() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("新图.png");
    let mut panel = panel_with_image();
    let _ = panel.convert_selected(path.clone());
    let _ = panel.update(Msg::Loaded(
        panel.token,
        Some(path.clone()),
        Err("损坏".into()),
    ));
    assert_eq!(panel.out, "sample-export.png");
    let _ = panel.convert_selected(path.clone());
    let stale = panel.token;
    let _ = panel.dropped(path.clone());
    let _ = panel.update(Msg::Loaded(stale, Some(path.clone()), Ok(sample())));
    assert_eq!(panel.out, "sample-export.png");
    let _ = panel.update(Msg::Loaded(panel.token, Some(path.clone()), Ok(sample())));
    assert_eq!(
        PathBuf::from(&panel.out),
        directory.path().join("新图-export.png")
    );
    let _ = panel.convert_selected(path.clone());
    let stale = panel.token;
    panel.reset(false);
    let _ = panel.update(Msg::Loaded(stale, Some(path), Ok(sample())));
    assert!(panel.out.is_empty() && panel.preview.is_none());
}

#[test]
fn both_operations_share_one_source_without_repeating_recognition() {
    let mut panel = panel_with_image();
    let _ = panel.update(Msg::Size("30".into()));
    let _ = panel.update(Msg::Format(ImageFormat::Jpeg));
    let _ = panel.update(Msg::Switch);
    assert_eq!(panel.tool_id(), "ocr");
    assert!(panel.recognizing);
    let _ = panel.update(Msg::Switch);
    assert_eq!(panel.tool_id(), "image");
    let _ = panel.update(Msg::Done(panel.token, Ok("测试文字".into())));
    assert!(panel.notice.is_empty());
    assert_eq!(panel.out, "sample-export.jpg");
    assert_eq!(panel.max, "30");
    let _ = panel.update(Msg::Switch);
    assert_eq!(panel.recognition_result(), Some("测试文字"));
    let _ = panel.update(Msg::Clear);
    assert!(panel.preview.is_none() && panel.result.is_empty() && panel.out.is_empty());
    assert_eq!(panel.tool_id(), "ocr");
}

#[test]
fn failed_import_cancelled_capture_and_retry_all_retain_source_and_result() {
    let mut panel = panel_with_image();
    let _ = panel.update(Msg::Switch);
    let _ = panel.update(Msg::Done(panel.token, Ok("原图文字".into())));
    let _ = panel.captured(Err("已取消".into()));
    assert_eq!(panel.notice, "已取消");
    let _ = panel.update(Msg::Path("示例路径".into()));
    let _ = panel.captured(Ok(vec![]));
    let _ = panel.update(Msg::Loaded(panel.token, None, Err("格式不支持".into())));
    assert_eq!(panel.recognition_result(), Some("原图文字"));
    assert!(panel.preview.is_some() && panel.notice.contains("保留"));
    let _ = panel.update(Msg::Recognize);
    let _ = panel.update(Msg::Done(panel.token, Err("识别超时".into())));
    assert_eq!(panel.recognition_result(), Some("原图文字"));
    assert_eq!(panel.ocr_error, "识别超时");
    let _ = panel.update(Msg::Recognize);
    let _ = panel.update(Msg::Done(panel.token, Ok("更新文字".into())));
    assert_eq!(panel.recognition_result(), Some("更新文字"));
    assert!(panel.ocr_error.is_empty());
}

#[test]
fn latest_image_replaces_both_operations_and_discards_stale_results() {
    let mut panel = panel_with_image();
    let _ = panel.update(Msg::Switch);
    let old = panel.token;
    let _ = panel.captured(Ok(vec![]));
    let stale = panel.token;
    let _ = panel.captured(Ok(vec![]));
    let _ = panel.update(Msg::Loaded(stale, Some("old.jpg".into()), Ok(sample())));
    assert!(panel.job == Some(Job::Loading(ImageFormat::Png)));
    let _ = panel.update(Msg::Loaded(
        panel.token,
        Some("new.jpg".into()),
        Ok(sample()),
    ));
    assert!(panel.recognizing);
    let _ = panel.update(Msg::Done(old, Ok("旧图".into())));
    assert_eq!(panel.recognition_result(), None);
    assert_eq!(panel.out, "new-export.png");
    assert_eq!(panel.path, "new.jpg");
}

#[test]
fn format_and_size_leave_the_source_untouched() {
    let mut panel = panel_with_image();
    let _ = panel.update(Msg::Output("示例.版本.jpeg".into()));
    let _ = panel.update(Msg::Format(ImageFormat::Png));
    assert_eq!(panel.out, "示例.版本.png");
    let _ = panel.update(Msg::Size("0".into()));
    let _ = panel.update(Msg::Export);
    assert!(panel.job.is_none() && panel.notice.contains("32768"));
    let _ = panel.update(Msg::OriginalSize);
    assert_eq!(panel.max, "60");
    assert_eq!(target_size((60, 40), 80), (60, 40));
    assert_eq!(target_size((60, 40), 31), (31, 21));
    assert_eq!(target_size((1, 32768), 1), (1, 1));
    assert_eq!(panel.path, "sample.png");
}

#[test]
fn camera_orientation_applies_to_preview_and_export() {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(60, 40)
        .write_to(&mut bytes, ImageFormat::Jpeg)
        .unwrap();
    let mut jpeg = bytes.into_inner();
    // 测试 JPEG 携带 EXIF Orientation 6，按顺时针 90 度展示。
    let orientation = b"\xff\xe1\x00\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    jpeg.splice(2..2, orientation.iter().copied());
    let preview = load(jpeg).unwrap();
    assert_eq!(preview.size, (40, 60));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("旋转.png");
    export(&preview, &path, 30).unwrap();
    assert_eq!(image::image_dimensions(&path).unwrap(), (20, 30));
}
