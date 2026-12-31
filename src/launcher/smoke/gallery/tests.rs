use super::*;

#[test]
fn each_frame_only_lists_completed_pages_and_preserves_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let index = path.join("index.html");
    fs::write(path.join("unrelated.png"), []).unwrap();
    let pages = ["capture-toolbar", "zh-CN", "startup-off"];
    write_index(path, &pages, 1).unwrap();
    let first = fs::read_to_string(&index).unwrap();
    assert!(first.contains("已生成 1 / 3 张"));
    assert!(first.contains("选区工具栏"));
    assert!(!first.contains("zh-CN.png"));
    write_index(path, &pages, 2).unwrap();
    let second = fs::read_to_string(&index).unwrap();
    let urls: Vec<_> = second
        .split("href=\"./")
        .skip(1)
        .map(|s| s.split_once('"').unwrap().0)
        .collect();
    assert_eq!(urls, ["capture-toolbar.png", "zh-CN.png"]);
    assert!(!second.contains("unrelated.png") && !second.contains("startup-off.png"));
    assert!(!second.contains("https://") && !second.contains("http://"));
    assert_eq!(fs::read_dir(path).unwrap().count(), 2);
}

#[test]
fn invalid_paths_and_markup_cannot_replace_an_existing_gallery() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index.html");
    write_index(dir.path(), &["home"], 1).unwrap();
    let first = fs::read(&index).unwrap();
    for value in [
        "",
        "../private",
        r"..\private",
        "<script>",
        "a\" onclick=\"x",
        "a?b",
        "a#b",
    ] {
        let error = write_index(dir.path(), &["home", value], 2).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
    assert_eq!(fs::read(index).unwrap(), first);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn refuses_to_overwrite_unrelated_html_on_any_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.html");
    fs::write(&path, "original").unwrap();
    for frame in [1, 2] {
        assert!(write_index(dir.path(), &["home", "settings"], frame).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    }
}

#[test]
fn png_keeps_pixel_values_and_never_overwrites_an_existing_frame() {
    let dir = tempfile::tempdir().unwrap();
    let run = super::super::Run {
        dir: dir.path().to_owned(),
        pages: vec!["preview"],
        frame: 0,
        focus: Vec::new(),
    };
    let pixels = vec![245, 3, 19, 255, 8, 4, 165, 126];
    let frame = iced::window::Screenshot::new(pixels.clone(), iced::Size::new(2, 1), 1.25);
    run.save_frame(&frame).unwrap();
    let path = dir.path().join("preview.png");
    let saved = image::open(&path).unwrap().into_rgba8();
    assert_eq!(saved.dimensions(), (2, 1));
    assert_eq!(saved.as_raw(), &pixels);

    fs::write(&path, "original").unwrap();
    assert!(run.save_frame(&frame).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
