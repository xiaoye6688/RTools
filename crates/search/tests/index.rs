use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ztools_search::{FileIndex, SearchKey, SearchQuery};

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
        let root = parent.join(format!("ztools-search-{}-{nonce}-{id}", std::process::id()));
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
