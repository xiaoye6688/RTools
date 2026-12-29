use super::*;

fn plugin() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("index.html"), "首页").unwrap();
    dir
}

#[test]
fn snapshot_keeps_relative_assets_and_ignores_later_edits() {
    let dir = plugin();
    let web = dir.path().join("web");
    fs::create_dir(&web).unwrap();
    fs::write(web.join("主页 #.html"), "内容").unwrap();
    fs::write(web.join("图 片.JPG"), [1, 2]).unwrap();
    fs::write(web.join("script.mjs"), "export {}").unwrap();
    fs::write(web.join("style.css"), "*{}").unwrap();
    fs::write(web.join("binary.exe"), [3, 4]).unwrap();
    fs::write(web.join(".private.json"), "{}").unwrap();
    let assets = Assets::load(dir.path(), "./web/主页 #.html").unwrap();
    fs::write(web.join("图 片.JPG"), [5, 6]).unwrap();
    fs::write(web.join("new.js"), "// changed").unwrap();
    assert_eq!(assets.entry(), "/web/%E4%B8%BB%E9%A1%B5%20%23.html");
    assert_eq!(assets.get(assets.entry()), Some((HTML, "内容".as_bytes())));
    assert_eq!(
        assets.get("/web/%e5%9b%be%20%e7%89%87.JPG"),
        Some(("image/jpeg", [1, 2].as_slice()))
    );
    assert!(
        assets
            .get("/web/style.css")
            .unwrap()
            .0
            .starts_with("text/css")
    );
    assert!(
        assets
            .get("/web/script.mjs")
            .unwrap()
            .0
            .starts_with("text/javascript")
    );
    for url in ["/web/new.js", "/web/.private.json", "/web/binary.exe"] {
        assert!(assets.get(url).is_none());
    }
}

#[test]
fn paths_cannot_select_parent_devices_streams_or_non_html_entry() {
    let dir = plugin();
    fs::write(dir.path().join("empty.html"), []).unwrap();
    fs::write(dir.path().join("script.js"), "// test").unwrap();
    for entry in [
        "",
        "/index.html",
        "../index.html",
        "a/../index.html",
        r"..\index.html",
        "C:/index.html",
        "missing.html",
        "empty.html",
        "script.js",
    ] {
        assert!(Assets::load(dir.path(), entry).is_err());
    }
    let assets = Assets::load(dir.path(), "index.html").unwrap();
    for path in [
        "/%2e%2e/index.html",
        "//index.html",
        "/a/../index.html",
        "/%ZZ",
        "/%",
        "/%FF",
        "/..%5Cindex.html",
        "/a%2fb.js",
        "/index.html%3Astream",
        "/%00index.html",
        "/C:/index.html",
        "/LPT1.html",
        "/con.html",
        "/com%C2%B3.txt",
        "/AUX%20.css",
        "/.hidden/index.html",
    ] {
        assert!(decode(&path[1..]).is_none());
        assert!(assets.get(path).is_none());
    }
}

#[test]
fn resource_limits_reject_oversized_files_and_excessive_depth() {
    let dir = plugin();
    let path = dir.path().join("large.js");
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_FILE as u64 + 1)
        .unwrap();
    assert_eq!(
        Assets::load(dir.path(), "index.html").err().as_deref(),
        Some(OVERSIZED)
    );
    fs::write(&path, [0, 0, 0, 0]).unwrap();
    let root = dir.path().canonicalize().unwrap();
    assert_eq!(
        read_bounded(&root, &path, 3).err().as_deref(),
        Some(OVERSIZED)
    );
    let mut nested = dir.path().to_owned();
    for _ in 0..=MAX_DEPTH {
        nested.push("sub");
    }
    fs::create_dir_all(&nested).unwrap();
    assert!(Assets::load(dir.path(), "index.html").is_err());
}

#[cfg(any(windows, unix))]
#[test]
fn linked_assets_are_never_loaded() {
    let dir = plugin();
    let other = plugin();
    let src = other.path().join("index.html");
    let dst = dir.path().join("linked.html");
    #[cfg(windows)]
    if let Err(error) = std::os::windows::fs::symlink_file(src, dst) {
        // Windows 在未开启开发者模式时可能禁止普通账户创建符号链接。
        if error.raw_os_error() == Some(1314) {
            return;
        }
        panic!("创建测试链接失败，{error}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(src, dst).unwrap();
    assert!(Assets::load(dir.path(), "index.html").is_err());
}

#[test]
fn hard_links_do_not_expose_other_files() {
    let dir = plugin();
    let other = plugin();
    fs::hard_link(
        other.path().join("index.html"),
        dir.path().join("copy.html"),
    )
    .unwrap();
    assert!(Assets::load(dir.path(), "index.html").is_err());
}

#[test]
fn private_directories_are_excluded_regardless_of_case() {
    let dir = plugin();
    let private = dir.path().join(".RTOOLS");
    fs::create_dir(&private).unwrap();
    fs::write(private.join("settings.json"), "{}").unwrap();
    let snapshot = Assets::load(dir.path(), "index.html").unwrap();
    for path in ["/.RTOOLS/settings.json", "/%2eRTOOLS/settings.json"] {
        assert!(snapshot.get(path).is_none());
    }
}
