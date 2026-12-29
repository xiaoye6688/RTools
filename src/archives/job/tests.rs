use zip::ZipArchive;

use super::super::{Msg, Panel};
use super::*;
use std::io::Cursor;

fn run(unpack: bool, inputs: &[PathBuf], target: &Path) -> io::Result<String> {
    run_job(unpack, inputs, target, &Job::default())
}

fn sandbox() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    (temp, root)
}

fn fixture(names: &[&str], link: bool) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for name in names {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(b"sample-data").unwrap();
    }
    if link {
        zip.add_symlink("alias", "../other", opts).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn nested_mixed_selection_roundtrips_including_empty_directories() {
    let (_tmp, root) = sandbox();
    let folder = root.join("文件 夹");
    fs::create_dir_all(folder.join("空目录")).unwrap();
    fs::write(folder.join("笔记.txt"), "单元测试").unwrap();
    let top = root.join("top.bin");
    fs::write(&top, [0, 1, 255]).unwrap();
    let zip = root.join("归档.zip");
    let output = root.join("展开");
    run(false, &[folder, top], &zip).unwrap();
    run(true, std::slice::from_ref(&zip), &output).unwrap();
    assert_eq!(
        fs::read_to_string(output.join("文件 夹/笔记.txt")).unwrap(),
        "单元测试"
    );
    assert!(output.join("文件 夹/空目录").is_dir());
    assert_eq!(fs::read(output.join("top.bin")).unwrap(), [0, 1, 255]);
}

#[test]
fn output_inside_selected_folder_never_includes_itself() {
    let (_tmp, root) = sandbox();
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("one.txt"), "one").unwrap();
    let target = source.join("archive.zip");
    run(false, &[source], &target).unwrap();
    let input = ZipArchive::new(File::open(target).unwrap()).unwrap();
    assert_eq!(input.len(), 2);
}

#[test]
fn never_overwrites_files_or_existing_directories() {
    let (_tmp, root) = sandbox();
    let source = root.join("source.txt");
    fs::write(&source, "sample").unwrap();
    let zip = root.join("file.zip");
    let original = fixture(&["existing.txt"], false);
    fs::write(&zip, &original).unwrap();
    assert!(run(false, &[source], &zip).is_err());
    assert_eq!(fs::read(&zip).unwrap(), original);
    let output = root.join("exists");
    fs::create_dir(&output).unwrap();
    fs::write(output.join("existing.txt"), "original").unwrap();
    assert!(run(true, &[zip], &output).is_err());
    assert_eq!(
        fs::read_to_string(output.join("existing.txt")).unwrap(),
        "original"
    );
}

#[test]
fn malformed_member_names_rejected_across_platforms() {
    for path in [
        "../a",
        "/abs",
        "C:/data",
        "a/../x",
        "a/./file",
        "../",
        "a//other",
        r"a\..\x",
        r"\\network\share",
        "a/nul.txt",
        "x/AUX.exe",
        "COM¹.txt",
        "LPT2",
        "a/hello:stream",
        "space ",
        "trail.",
        "evil\0file",
        "a/CON .html",
    ] {
        assert!(validate_entry(path).is_err(), "{path:?}");
    }
    assert!(validate_entry(&"ab/".repeat(MAX_DEPTH)).is_err());
    assert!(validate_entry("普通目录/.gitignore").is_ok());
    assert!(validate_entry("项目 文档/123.456").is_ok());
}

#[test]
fn links_traversal_and_overlapping_names_are_not_extracted() {
    let (_tmp, root) = sandbox();
    let zip = root.join("sample.zip");
    let output = root.join("out");
    for bytes in [
        fixture(&["safe", "../escape"], false),
        fixture(&["a.txt"], true),
        fixture(&["x.txt", "X.txt"], false),
        fixture(&["data", "data/child"], false),
        fixture(&["con.txt"], false),
    ] {
        fs::write(&zip, bytes).unwrap();
        assert!(run(true, std::slice::from_ref(&zip), &output).is_err());
        assert!(!output.exists());
        assert!(!root.join("escape").exists());
    }
}

#[test]
fn crc_error_rolls_back_files_already_written() {
    let (_tmp, root) = sandbox();
    let zip = root.join("bad.zip");
    let output = root.join("new");
    let mut bytes = fixture(&["first.txt", "folder/second.txt"], false);
    let i = bytes
        .windows(11)
        .rposition(|p| p == b"sample-data")
        .unwrap();
    bytes[i] ^= 1;
    fs::write(&zip, bytes).unwrap();
    assert!(run(true, &[zip], &output).is_err());
    assert!(!output.exists());
}

#[test]
fn metadata_and_streaming_limits_fail_closed() {
    let mut budget = Budget::default();
    budget.reserve("a", MAX_BYTES).unwrap();
    assert!(budget.reserve("b", 1).is_err());
    assert!(budget.reserve("b", u64::MAX).is_err());
    let mut count = Budget::default();
    for i in 0..MAX_COUNT {
        count.reserve(&format!("entry-{i}"), 0).unwrap();
    }
    assert!(count.reserve("extra", 0).is_err());
    let job = Job::default();
    assert!(copy_exact(&b"large"[..], &mut io::sink(), 3, &job).is_err());
    assert!(copy_exact(&b"small"[..], &mut io::sink(), 8, &job).is_err());
}

#[test]
fn missing_confirmation_and_late_drop_cannot_start_jobs() {
    let (_tmp, root) = sandbox();
    let input = root.join("sample.txt");
    fs::write(&input, "hello").unwrap();
    let mut panel = Panel::default();
    let _ = panel.dropped(input);
    assert!(panel.running.is_none() && !panel.confirming);
    let _ = panel.update(Msg::Confirm);
    assert!(panel.running.is_none());
    let _ = panel.update(Msg::Review);
    assert!(panel.confirming);
    let _ = panel.dropped(root.join("late.txt"));
    assert!(!panel.confirming);
    let _ = panel.update(Msg::Confirm);
    assert!(panel.running.is_none());
    assert!(!root.join("sample.zip").exists());
}
