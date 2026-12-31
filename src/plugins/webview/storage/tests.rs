use super::*;
use serde_json::json;

fn installed() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join(format!("utools-{}", "a".repeat(32)));
    fs::create_dir(&root).unwrap();
    initialize(&root).unwrap();
    (temp, root)
}

fn session(dir: &Path) -> Storage {
    Storage::open(dir, &[], &mut json!({})).unwrap().unwrap()
}

#[test]
fn storage_is_private_to_the_installed_offline_webpage() {
    let (_temp, dir) = installed();
    let (_other, other) = installed();
    let initial = json!({"query":"ok","files":[],"screenshot":null});
    let mut input = initial.clone();
    let store = Storage::open(&dir, &[], &mut input).unwrap().unwrap();
    assert_eq!(input["utoolsStorage"], "[]");
    store.receive(r#"[["s:page",1]]"#);
    store.receive(r#"[["s:page",2]]"#);
    assert_eq!(session(&dir).0.original, "[]");
    store.commit().unwrap();
    assert_eq!(session(&dir).0.original, r#"[["s:page",2]]"#);
    assert_eq!(session(&other).0.original, "[]");
    let mut input = initial.clone();
    assert!(
        Storage::open(&dir, &["https://example.org".into()], &mut input)
            .unwrap()
            .is_none()
    );
    assert_eq!(input, initial);
    assert!(
        Storage::open(&dir, &[], &mut json!({"files":[{}]}))
            .unwrap()
            .is_none()
    );
    fs::remove_file(dir.join(FILE)).unwrap();
    assert!(Storage::open(&dir, &[], &mut input).unwrap().is_none());
}

#[test]
fn stale_or_invalid_data_cannot_replace_a_good_snapshot() {
    let (_temp, dir) = installed();
    let old = session(&dir);
    let new = session(&dir);
    let good = r#"[["s:test","ok"]]"#;
    new.receive(good);
    new.commit().unwrap();
    old.receive(r#"[["s:test","outdated"]]"#);
    assert!(old.commit().is_err());
    for bad in [
        "not-json",
        r#"[["key-without-value"]]"#,
        &"x".repeat(LIMIT + 1),
    ] {
        let s = session(&dir);
        s.receive(bad);
        assert!(s.commit().is_err());
        assert_eq!(session(&dir).0.original, good);
    }
    let s = session(&dir);
    s.0.inbox.borrow_mut().budget = 0;
    s.receive("[]");
    assert!(s.commit().is_err());
    assert_eq!(session(&dir).0.original, good);
    fs::write(dir.join(FILE), "invalid").unwrap();
    assert!(Storage::open(&dir, &[], &mut json!({})).is_err());
    assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "invalid");
}

#[test]
fn replacing_the_private_file_with_a_link_cannot_redirect_a_commit() {
    let (_temp, dir) = installed();
    let store = session(&dir);
    store.receive(r#"[["s:test","new"]]"#);
    let path = dir.join(FILE);
    let other = dir.join("other.json");
    fs::rename(&path, &other).unwrap();
    fs::hard_link(&other, &path).unwrap();
    assert!(store.commit().is_err());
    assert!(Storage::open(&dir, &[], &mut json!({})).is_err());
    assert_eq!(fs::read_to_string(other).unwrap(), "[]");
}
