use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
    path::PathBuf,
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn plugin(root: &Path, name: &str) -> PathBuf {
    // macOS 的系统临时目录可能以 /var 开头，测试使用其实际本机目录。
    #[cfg(target_os = "macos")]
    let root = root.canonicalize().unwrap();
    let dir = root.join(name);
    fs::create_dir(&dir).unwrap();
    dir
}

fn tool(bytes: &[u8]) -> Dependency {
    Dependency {
        name: "ffmpeg.exe".into(),
        sha256: format!("{:x}", Sha256::digest(bytes)),
        url: "https://example.org/download?token=secret".into(),
        member: None,
        platform: None,
    }
}

#[test]
fn dedicated_paths_are_private_to_each_directory_and_persist() {
    let root = tempfile::tempdir().unwrap();
    let first = plugin(root.path(), "one");
    let other = plugin(root.path(), "two");
    let a = prepare(&first).unwrap();
    let b = prepare(&other).unwrap();
    assert_ne!(a.tools, b.tools);
    assert!(a.tools.ends_with(".rtools/tools"));
    assert!(a.data.is_dir() && a.cache.is_dir());
    fs::write(a.cache.join("thumb"), b"cache").unwrap();
    fs::write(a.data.join("saved"), b"first").unwrap();
    let again = prepare(&first).unwrap();
    assert_eq!(fs::read(again.data.join("saved")).unwrap(), b"first");
    assert_eq!(fs::read(again.cache.join("thumb")).unwrap(), b"cache");
    assert!(!b.data.join("saved").exists());
    assert!(!format!("{again:?}").contains(".rtools"));
    let json = serde_json::to_value(a).unwrap();
    assert!(json["tools"].as_str().is_some_and(|s| s.ends_with("tools")));
}

#[test]
fn preflight_never_needs_network_or_modifies_conflicts() {
    let root = tempfile::tempdir().unwrap();
    let dir = plugin(root.path(), "test");
    let dep = tool(b"sample");
    assert!(dep.validate().is_ok() && dep.applicable());
    assert!(!format!("{dep:?}").contains("secret"));
    for url in [
        "http://example.org/a",
        "https://user@example.org/a",
        "https://example.org/../a",
        "https://example.org/a#frag",
        "https://example.org:443/a",
        "file:///example",
    ] {
        assert!(
            Dependency {
                url: url.into(),
                ..dep.clone()
            }
            .validate()
            .is_err()
        );
    }
    for name in [
        "../../abc",
        "a\\b",
        "",
        "C:tool",
        "LPT1.exe",
        "Nul",
        "ffmpeg.",
    ] {
        assert!(
            Dependency {
                name: name.into(),
                ..dep.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            Dependency {
                member: Some(name.into()),
                ..dep.clone()
            }
            .validate()
            .is_err()
        );
    }
    let bad = Dependency {
        sha256: "123".into(),
        ..dep
    };
    assert!(bad.install(&dir).is_err());
    assert!(!dir.join(".rtools").exists());
    fs::write(dir.join(".rtools"), b"user").unwrap();
    assert!(prepare(&dir).is_err());
    assert_eq!(fs::read(dir.join(".rtools")).unwrap(), b"user");
    assert!(prepare(&dir.join("..").join("test")).is_err());
    assert!(prepare(Path::new("relative")).is_err());
}

#[test]
fn raw_bytes_are_checked_before_publication_and_never_replace() {
    let root = tempfile::tempdir().unwrap();
    let paths = prepare(&plugin(root.path(), "test")).unwrap();
    let bytes = b"binary example".as_slice();
    let dep = tool(bytes);
    assert!(download::save(&dep, &paths, b"bad".as_slice()).is_err());
    assert!(download::save(&tool(&[]), &paths, std::io::empty()).is_err());
    assert_eq!(fs::read_dir(&paths.tools).unwrap().count(), 0);
    download::save(&dep, &paths, bytes).unwrap();
    let output = paths.tools.join(&dep.name);
    assert_eq!(fs::read(&output).unwrap(), bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    let newer = tool(b"new");
    assert!(download::save(&newer, &paths, b"new".as_slice()).is_err());
    assert_eq!(fs::read(output).unwrap(), bytes);
    assert_eq!(fs::read_dir(&paths.tools).unwrap().count(), 1);
}

fn archive(link: bool) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    zip.start_file("readme.txt", options).unwrap();
    zip.write_all(b"not a tool").unwrap();
    if link {
        zip.add_symlink("bin/tool", "../readme.txt", options)
            .unwrap();
    } else {
        zip.start_file("bin/tool", options).unwrap();
        zip.write_all(b"real binary").unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn zip_extracts_only_named_regular_member_against_whole_zip_hash() {
    let root = tempfile::tempdir().unwrap();
    let paths = prepare(&plugin(root.path(), "sample")).unwrap();
    let bytes = archive(false);
    let dep = Dependency {
        member: Some("bin/tool".into()),
        ..tool(&bytes)
    };
    let bad = Dependency {
        member: Some("bin/missing".into()),
        ..dep.clone()
    };
    let link = archive(true);
    let symlink = Dependency {
        member: dep.member.clone(),
        ..tool(&link)
    };
    assert!(download::save(&symlink, &paths, link.as_slice()).is_err());
    assert!(download::save(&bad, &paths, bytes.as_slice()).is_err());
    assert_eq!(fs::read_dir(&paths.tools).unwrap().count(), 0);
    download::save(&dep, &paths, bytes.as_slice()).unwrap();
    assert_eq!(
        fs::read(paths.tools.join(&dep.name)).unwrap(),
        b"real binary"
    );
    assert_eq!(fs::read_dir(&paths.tools).unwrap().count(), 1);
}

#[cfg(any(windows, unix))]
#[test]
fn linked_ancestor_and_replaced_tools_directory_are_rejected() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir as link;
    let root = tempfile::tempdir().unwrap();
    let target = plugin(root.path(), "external");
    let dir = plugin(root.path(), "plugin");
    let alias = dir.join("alias");
    if let Err(err) = link(&target, &alias) {
        #[cfg(windows)]
        if err.raw_os_error() == Some(1314) {
            return;
        }
        panic!("cannot prepare test link: {err}");
    }
    fs::create_dir(target.join("sub")).unwrap();
    assert!(prepare(&alias.join("sub")).is_err());
    assert!(!target.join("sub/.rtools").exists());
    let paths = prepare(&dir).unwrap();
    fs::remove_dir(&paths.tools).unwrap();
    link(&target, &paths.tools).unwrap();
    assert!(prepare(&dir).is_err());
    assert!(download::save(&tool(b"test"), &paths, b"test".as_slice()).is_err());
    assert!(!target.join("ffmpeg.exe").exists());
}
