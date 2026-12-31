use rtools_search::{FileIndex, SearchKey, SearchQuery};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        // 并行测试可能在同一时钟刻度取到相同的时间戳。
        static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let parent = std::env::temp_dir().canonicalize().unwrap();
        #[cfg(windows)]
        let parent = PathBuf::from(parent.to_str().unwrap().trim_start_matches(r"\\?\"));
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = parent.join(format!("rtools-search-{}-{nonce}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn write(&self, path: &str, contents: &[u8]) -> PathBuf {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, contents).unwrap();
        file
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn wait_for(index: &FileIndex) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while index.is_scanning() {
        assert!(Instant::now() < deadline, "scan did not finish");
        thread::sleep(Duration::from_millis(5));
    }
}

fn names(index: &FileIndex, q: &str) -> Vec<String> {
    let mut out = index
        .search(q, 30)
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    out.sort();
    out
}

#[test]
fn nested_and_overlapping_roots_do_not_duplicate_or_include_cache_content() {
    let fixture = Fixture::new();
    let pdf = fixture.write("年度报告/年度摘要.pdf", &[0u8; 2048]);
    fixture.write("年度报告/年度摘要 草稿.docx", b"hello");
    fixture.write("账簿/2026 Plans.txt", b"text");
    for dir in [
        ".git",
        "node_modules",
        "AppData",
        ".cache",
        "Library",
        "Code Cache",
    ] {
        fixture.write(&format!("{dir}/private.txt"), b"");
    }
    fixture.write(".local.txt", b"");
    fixture.write("~$temporary.docx", b"");

    let index = FileIndex::start(vec![
        fixture.0.join("年度报告"),
        fixture.0.clone(),
        fixture.0.clone(),
        fixture.0.join("missing"),
        PathBuf::from("relative"),
    ]);
    wait_for(&index);
    assert_eq!(index.count(), 5);
    assert!(!index.truncated());
    assert!(index.search("", 5).is_empty());
    assert!(index.search("年度", 0).is_empty());
    assert_eq!(index.search("ndzy", 1), vec![pdf.clone()]);
    assert_eq!(index.search("nianduzhaiyao", 1), vec![pdf.clone()]);
    assert_eq!(index.search("年度 摘要 -草稿", 10), vec![pdf.clone()]);
    assert_eq!(
        index.search("dir: ndbg", 5),
        vec![fixture.0.join("年度报告")]
    );
    assert_eq!(names(&index, "file: ext:.docx,PDF !草稿"), ["年度摘要.pdf"]);
    assert_eq!(names(&index, "path:账簿 ext:txt"), ["2026 Plans.txt"]);
    assert_eq!(
        names(&index, r#"in:"年度报告" type:file size:>1kb dm:1h"#),
        ["年度摘要.pdf"]
    );
    assert_eq!(
        names(&index, "size:4..5"),
        ["2026 Plans.txt", "年度摘要 草稿.docx"]
    );
    assert_eq!(names(&index, "folder:"), ["年度报告", "账簿"]);
    assert_eq!(
        names(&index, "ext:pdf | ^2026"),
        ["2026 Plans.txt", "年度摘要.pdf"]
    );
    assert_eq!(
        names(&index, "type:file path:年度报告/年度摘要 ext:pdf"),
        ["年度摘要.pdf"]
    );
    assert_eq!(names(&index, "????.pdf"), ["年度摘要.pdf"]);
    assert_eq!(names(&index, r#""2026 Plans" txt$"#), ["2026 Plans.txt"]);
    assert_eq!(names(&index, r#"^年度摘要.pdf$"#), ["年度摘要.pdf"]);
    // 普通关键词也匹配父目录，macOS 的临时目录通常在 /private 下。
    assert!(names(&index, "^private.txt$").is_empty());
}

#[test]
fn initial_scan_publishes_all_pages_and_refresh_updates_shared_snapshot() {
    let fixture = Fixture::new();
    for n in 0..521 {
        fixture.write(&format!("chunk-{n:04}.jpg"), b"");
    }
    let index = FileIndex::start(vec![fixture.0.clone()]);
    let reader = index.clone();
    wait_for(&index);
    assert_eq!(reader.count(), 521);
    assert_eq!(reader.search("ext:jpg", 3).len(), 3);
    assert_eq!(
        reader.search("chunk-0003", 1),
        vec![fixture.0.join("chunk-0003.jpg")]
    );
    fs::remove_file(fixture.0.join("chunk-0003.jpg")).unwrap();
    let new = fixture.write("after.txt", b"new");
    assert!(index.refresh());
    assert_eq!(reader.count(), 521);
    wait_for(&reader);
    assert_eq!(index.search("after", 10), vec![new]);
    assert!(index.search("^chunk-0003.jpg$", 1).is_empty());
    assert_eq!(reader.count(), 521);
}

#[test]
fn links_are_not_indexed_or_followed_as_roots() {
    let fixture = Fixture::new();
    let external = Fixture::new();
    external.write("outside/secret.txt", b"");
    let link = fixture.0.join("shortcut");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&external.0, &link).unwrap();
    #[cfg(windows)]
    junction::create(&external.0, &link).unwrap();
    for root in [fixture.0.clone(), link.clone(), link.join("outside")] {
        let index = FileIndex::start(vec![root]);
        wait_for(&index);
        assert_eq!(index.count(), 0);
        assert!(index.search("secret", 5).is_empty());
    }
    #[cfg(windows)]
    junction::delete(&link).unwrap();
    drop(fixture);
    assert!(external.0.join("outside/secret.txt").exists());
}

#[test]
fn precomputed_keys_allow_cross_field_multiword_matches() {
    let key = SearchKey::new("Visual Studio Code", "代码编辑器 微软");
    assert!(SearchQuery::new("vsc bjiqi").score(&key).is_none());
    assert!(SearchQuery::new("vsc bjq").score(&key).is_some());
    assert!(SearchQuery::new("code 微软").score(&key).is_some());
    assert!(SearchQuery::new("微信 code").score(&key).is_none());
}

#[test]
fn disk_cache_is_opt_in_scoped_and_excludes_deleted_hits() {
    let fixture = Fixture::new();
    let cache_dir = Fixture::new();
    let cache = cache_dir.0.join("files.cache");
    let path = fixture.write("账簿/第一季度报告.pdf", b"never store document contents");
    let other = fixture.write("账簿/第二季度报告.pdf", b"");
    fixture.write("排除项/private.pdf", b"");
    let excluded = vec![fixture.0.join("排除项")];
    let start = || {
        FileIndex::configured(
            vec![fixture.0.clone()],
            excluded.clone(),
            Some(cache.clone()),
        )
    };
    let index = start();
    wait_for(&index);
    assert_eq!(index.count(), 3);
    assert!(!index.from_cache());
    drop(index);

    let text = fs::read_to_string(&cache).unwrap();
    assert!(!text.contains("private.pdf") && !text.contains("never store"));
    fs::remove_file(&path).unwrap();
    let index = start();
    wait_for(&index);
    assert!(index.from_cache());
    assert_eq!(index.search("报告 ext:pdf", 10), [other]);
    wait_for(&index);
    assert!(!index.from_cache());
    assert_eq!(index.count(), 2);
    drop(index);

    let index = FileIndex::configured(vec![fixture.0.clone()], vec![], Some(cache.clone()));
    wait_for(&index);
    assert!(!index.from_cache());
    assert_eq!(names(&index, "ext:pdf").len(), 2);
    index.stop();
    assert!(!index.refresh());
    FileIndex::clear_cache(&cache).unwrap();
    assert!(!cache.exists());
}

#[test]
fn bad_cache_rows_and_escaped_paths_fall_back_to_scan() {
    let fixture = Fixture::new();
    let cache_dir = Fixture::new();
    let cache = cache_dir.0.join("files.cache");
    fixture.write("a.txt", b"");
    let start = || FileIndex::configured(vec![fixture.0.clone()], vec![], Some(cache.clone()));
    let index = start();
    wait_for(&index);
    drop(index);
    let good = fs::read_to_string(&cache).unwrap();
    for invalid in [
        "broken".into(),
        good.replace("a.txt", "../escape.txt"),
        good[..good.len() - 4].into(),
    ] {
        fs::write(&cache, invalid).unwrap();
        let index = start();
        wait_for(&index);
        assert!(!index.from_cache());
        assert_eq!(names(&index, "ext:txt"), ["a.txt"]);
    }
}

#[cfg(windows)]
#[test]
fn active_search_picks_up_changes_without_a_polling_worker() {
    let fixture = Fixture::new();
    fixture.write("folder/old.txt", b"");
    let index = FileIndex::start(vec![fixture.0.clone()]);
    wait_for(&index);
    let new = fixture.write("folder/new.txt", b"new");
    let deadline = Instant::now() + Duration::from_secs(8);
    while !index.refresh_changed() {
        assert!(
            Instant::now() < deadline,
            "directory notification not received"
        );
        thread::sleep(Duration::from_millis(50));
    }
    wait_for(&index);
    assert_eq!(index.search("new", 1), [new]);
}
