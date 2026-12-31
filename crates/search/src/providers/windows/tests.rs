use super::*;

#[test]
fn path_filter_rejects_remote_device_stream_and_relative_results() {
    for path in [
        r"\\share\Remote\doc.txt",
        r"\\?\C:\Doc\file",
        r"\\.\C:\Doc\file",
        r"C:",
        r"C:\",
        r"folder\doc.txt",
        r"C:\docs\..\file.txt",
        r"C:\docs\file.txt:stream",
    ] {
        assert!(!local(Path::new(path)));
    }
    assert!(local(Path::new(r"D:\新建文件夹\测试.txt")));
}

#[test]
fn invalid_inputs_do_not_query_either_provider() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    for term in [
        "",
        " ",
        "foo\0bar",
        "http://abc",
        "file:txt",
        "t\" *",
        "?",
        "<x>",
        "foo|bar",
    ] {
        let result = query(term, 16, &BUSY, 500, |_, _| Some(vec![]));
        assert!(result.is_none());
    }
    assert!(query("ok", 0, &BUSY, 500, |_, _| Some(vec![])).is_none());
    assert!(!BUSY.load(Ordering::Acquire));
}

#[test]
fn slow_native_queries_are_bounded_and_cannot_pile_up() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    static RELEASE: AtomicBool = AtomicBool::new(false);
    let result = query("abc", usize::MAX, &BUSY, 10, |_, limit| {
        assert_eq!(limit, MAX_RESULTS);
        while !RELEASE.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Some(vec![])
    });
    assert!(result.is_none());
    assert!(BUSY.load(Ordering::Acquire));
    assert!(query("other", 5, &BUSY, 1000, |_, _| Some(vec![])).is_none());
    RELEASE.store(true, Ordering::Release);
    for _ in 0..200 {
        if !BUSY.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        query("okay", 1, &BUSY, 500, |_, _| Some(vec![])),
        Some(vec![])
    );
}
