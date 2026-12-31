//! 通过合成文件列表和注入的写入回调测试，不接触系统剪贴板。
use super::*;
use crate::content::restore_files;

#[test]
fn recopy_refreshes_even_the_first_item_and_keeps_pin_identity() {
    let dir = Sandbox::new();
    let mut h = dir.history();
    let a = Arc::new(text("本周计划"));
    let b = Arc::new(text("确认交付"));
    assert!(h.record_at(a.clone(), Some(100)));
    assert!(h.toggle_pin(1));
    assert!(h.record_at(b.clone(), Some(110)));
    assert!(h.record_at(a, Some(120)));
    assert!(h.record_at(b, Some(130)));
    let rows = h.entries();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].id, rows[0].copied_at), (1, Some(120)));
    assert!(rows[0].pinned);
    assert_eq!((rows[1].id, rows[1].copied_at), (2, Some(130)));
    assert!(h.clear_unpinned());
    assert!(!h.clear_unpinned());
    assert_eq!(h.entries().len(), 1);
    assert!(h.entries()[0].pinned);
}

#[test]
fn files_skip_missing_in_source_order_and_report_counts() {
    let dir = Sandbox::new();
    let first = dir.0.join("文档.pdf");
    let absent = dir.0.join("no longer here");
    fs::write(&first, b"fixture").unwrap();
    let files = vec![first.clone(), absent.clone(), dir.0.clone()];
    let entry = Entry::new(1, Content::Files(files.clone()));
    assert_eq!(entry.file_availability(), Some(vec![true, false, true]));
    let mut written = vec![];
    let result = restore_files(&files, |paths| {
        written = paths.to_vec();
        Ok(())
    });
    assert_eq!(written, [first.clone(), dir.0.clone()]);
    assert_eq!(result.unwrap(), "已复制 2 项，跳过 1 项失效文件");
    assert_eq!(entry.files(), Some(files.as_slice()));
    assert_eq!(
        restore_files(&files, |_| Err("busy".into())).unwrap_err(),
        "busy"
    );
    fs::remove_file(&first).unwrap();
    let error = restore_files(&[first, absent], |_| panic!("must not write")).unwrap_err();
    assert_eq!(error, "2 项均已失效，剪贴板未更改");
}

#[test]
fn sample_is_isolated_and_keeps_image_bytes_out_of_debug() {
    let mut h = History::sample();
    assert!(h.is_sample());
    assert!(h.entries()[0].full_text().unwrap().contains('\n'));
    assert!(h.entries()[1].pinned);
    assert!(h.entries()[1].thumbnail().is_some());
    assert_eq!(
        h.entries()[4].file_availability(),
        Some(vec![true, false, true])
    );
    let image = SavedImage::from_bytes(h.entries()[1].png().unwrap()).unwrap();
    assert_eq!(format!("{image:?}"), "SavedImage { .. }");
    assert!(h.keep_image(3, image).is_err());
    assert!(h.clear_unpinned());
    assert!(h.clear());
    assert!(h.entries().is_empty());
}

#[test]
fn a_saved_image_survives_source_removal_and_stale_results_are_ignored() {
    let dir = Sandbox::new();
    let mut h = dir.history();
    let first = dir.0.join("shot.png");
    let pixels = Entry::new(99, sample_image());
    fs::write(&first, pixels.png().unwrap()).unwrap();
    let saved = SavedImage::from_bytes(&fs::read(&first).unwrap()).unwrap();
    assert!(h.record(Content::Files(vec![first.clone()])));
    assert!(h.record(Content::Files(vec![dir.0.join("readme.txt")])));
    assert!(h.keep_image(2, saved.clone()).is_err());
    h.keep_image(1, saved.clone()).unwrap();
    h.keep_image(1, saved.clone()).unwrap();
    assert_eq!(h.entries().len(), 3);
    assert_eq!(h.entries()[2].kind(), Kind::Files);
    fs::remove_file(&first).unwrap();
    assert!(h.remove(1));
    assert_eq!(
        h.entries()[0].image_preview().unwrap(),
        pixels.image_preview().unwrap()
    );
    assert!(h.keep_image(1, saved).is_err());
    assert_eq!(h.entries().len(), 2);
}

#[test]
fn keeping_an_image_never_evicts_other_history_or_changes_a_full_list() {
    let dir = Sandbox::new();
    let mut history = dir.history();
    let pixels = Entry::new(99, sample_image());
    let image = SavedImage::from_bytes(pixels.png().unwrap()).unwrap();
    history
        .entries
        .push(Entry::new(1, Content::Files(vec![dir.0.join("shot.png")])));
    for id in 2..=MAX_ENTRIES as u64 {
        history.entries.push(Entry::new(id, text("笔记")));
    }
    assert!(history.keep_image(1, image).is_err());
    assert_eq!(history.entries().len(), MAX_ENTRIES);
    assert_eq!(history.entries()[0].kind(), Kind::Files);
    assert_eq!(history.entries()[MAX_ENTRIES - 1].id, MAX_ENTRIES as u64);
}

#[test]
fn jpeg_is_stored_as_png_with_bounded_preview() {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode(
            &vec![84u8; 1800 * 90 * 3],
            1800,
            90,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    let image = SavedImage::from_bytes(&jpeg).unwrap();
    let dir = Sandbox::new();
    let mut history = dir.history();
    assert!(history.record(Content::Files(vec![dir.0.join("Photo.JpG")])));
    history.keep_image(1, image).unwrap();
    let entry = &history.entries()[0];
    let (w, h, bytes) = entry.image_preview().unwrap();
    assert_eq!((w, h, bytes.len()), (1200, 60, 1200 * 60 * 4));
    assert!(entry.png().unwrap().starts_with(b"\x89PNG"));
    assert!(SavedImage::from_bytes(b"not an image").is_err());
    assert!(SavedImage::from_bytes(&vec![0; MAX_PNG + 1]).is_err());
}
