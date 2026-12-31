use super::*;
use std::fs;

fn picture(directory: &Path, name: &str) -> PathBuf {
    let path = directory.join(name);
    image::DynamicImage::new_rgb8(60, 40).save(&path).unwrap();
    path
}

#[test]
fn plan_avoids_selected_filenames_and_numbers_identical_stems() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let first = picture(dir, "图片.png");
    let second = picture(dir, "图片.JPEG");
    let reserved = picture(dir, "图片-export.png");
    let previous = fs::read(&reserved).unwrap();
    let mut panel = Panel::default();
    let _ = panel.convert_batch(vec![first, second, reserved.clone()]);
    let batch = panel.batch.as_ref().unwrap();
    assert_eq!(batch.target, ImageFormat::Png);
    assert_eq!(batch.entries[0].output, dir.join("图片-export-2.png"));
    assert_eq!(batch.entries[1].output, dir.join("图片-export-3.png"));
    assert!(batch.entries.iter().all(|e| !e.output.exists()));
    let _ = panel.update(Msg::Export);
    for index in 0..3 {
        let entry = &panel.batch.as_ref().unwrap().entries[index];
        let result = entry.convert();
        assert_eq!(result, Ok(()));
        assert_eq!(image::image_dimensions(&entry.output).unwrap(), (60, 40));
        let _ = panel.update(Msg::BatchExported(panel.token, result));
    }
    assert!(panel.job.is_none());
    assert_eq!(fs::read(reserved).unwrap(), previous);
    assert_eq!(panel.batch.as_ref().unwrap().results.len(), 3);
}

#[test]
fn failed_files_do_not_block_the_rest_or_overwrite_existing_outputs() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let first = picture(dir, "A.png");
    let broken = dir.join("B.png");
    let last = picture(dir, "C.PNG");
    fs::write(&broken, "bad image").unwrap();
    let mut panel = Panel::default();
    let _ = panel.convert_batch(vec![first, broken, last]);
    assert_eq!(panel.batch.as_ref().unwrap().target, ImageFormat::Jpeg);
    let _ = panel.update(Msg::Format(ImageFormat::Png));
    assert_eq!(
        panel.batch.as_ref().unwrap().entries[0].output,
        dir.join("A-export.png")
    );
    let _ = panel.update(Msg::Format(ImageFormat::Jpeg));
    let existing = dir.join("A-export.jpg");
    fs::write(&existing, "保留").unwrap();
    let _ = panel.update(Msg::Export);
    let _ = panel.update(Msg::Format(ImageFormat::Png));
    for index in 0..3 {
        let result = panel.batch.as_ref().unwrap().entries[index].convert();
        assert_eq!(result.is_ok(), index == 2);
        let _ = panel.update(Msg::BatchExported(panel.token, result));
    }
    assert_eq!(fs::read_to_string(existing).unwrap(), "保留");
    assert!(!dir.join("B-export.jpg").exists());
    assert_eq!(
        image::image_dimensions(dir.join("C-export.jpg")).unwrap(),
        (60, 40)
    );
    assert_eq!(
        panel.batch.as_ref().unwrap().summary(true),
        "已导出 1 张，未导出 2 张"
    );
    let _ = panel.update(Msg::Export);
    assert!(panel.job.is_none());
}

#[test]
fn stale_results_never_advance_a_replaced_or_closed_batch() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let paths = vec![picture(dir, "A.png"), picture(dir, "B.png")];
    let mut panel = Panel::default();
    let _ = panel.convert_batch(paths.clone());
    let _ = panel.update(Msg::Export);
    let stale = panel.token;
    panel.reset(false);
    let _ = panel.convert_batch(paths);
    let _ = panel.update(Msg::Export);
    let current = panel.token;
    let _ = panel.update(Msg::BatchExported(stale, Ok(())));
    assert_eq!(panel.token, current);
    assert!(panel.batch.as_ref().unwrap().results.is_empty());
    panel.reset(false);
    let _ = panel.update(Msg::BatchExported(current, Ok(())));
    assert!(panel.batch.is_none() && panel.job.is_none());
    assert!(!dir.join("B-export.jpg").exists());
}

#[test]
fn mixed_images_can_change_to_either_new_format_before_export() {
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let mut panel = Panel::default();
    let _ = panel.convert_batch(vec![picture(dir, "a.webp"), picture(dir, "a.bmp")]);
    assert_eq!(panel.batch.as_ref().unwrap().target, ImageFormat::Png);
    for format in [ImageFormat::WebP, ImageFormat::Bmp] {
        let _ = panel.update(Msg::Format(format));
        let batch = panel.batch.as_ref().unwrap();
        assert_eq!(batch.target, format);
        assert_ne!(batch.entries[0].output, batch.entries[1].output);
        for entry in &batch.entries {
            assert!(!entry.output.exists());
            entry.convert().unwrap();
            assert_eq!(
                image::guess_format(&fs::read(&entry.output).unwrap()).unwrap(),
                format
            );
        }
    }
}
