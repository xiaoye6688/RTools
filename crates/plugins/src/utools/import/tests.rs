//! 本地合成的 ZIP 与 ASAR，不执行脚本。
use super::*;
use flate2::{Compression, write::GzEncoder};
use serde_json::json;
use std::io::Cursor;
use zip::{ZipWriter, write::SimpleFileOptions};

const SCRIPT: &str = "throw Error('must not execute')";
const MANIFEST: &str = r#"{"name":"示例","preload":"dist/test.js","main":"index.html","features":[{"code":"one","cmds":["转换"]}]}"#;

type Writer = ZipWriter<Cursor<Vec<u8>>>;

fn add(zip: &mut Writer, path: &str, bytes: &[u8]) {
    zip.start_file(path, SimpleFileOptions::default()).unwrap();
    zip.write_all(bytes).unwrap();
}

fn zip(prefix: &str, more: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut zip = Writer::new(Cursor::new(vec![]));
    if !prefix.is_empty() {
        zip.add_directory(prefix, SimpleFileOptions::default())
            .unwrap();
    }
    add(
        &mut zip,
        &format!("{prefix}plugin.json"),
        MANIFEST.as_bytes(),
    );
    add(
        &mut zip,
        &format!("{prefix}dist/test.js"),
        SCRIPT.as_bytes(),
    );
    more(&mut zip);
    zip.finish().unwrap().into_inner()
}

fn asar(header: &str, contents: &str) -> Vec<u8> {
    let size = header.len().next_multiple_of(4) + 8;
    let mut data = Vec::new();
    for word in [4, size, size - 4, header.len()] {
        data.extend((word as u32).to_le_bytes());
    }
    data.extend(header.as_bytes());
    data.resize(size + 8, 0);
    data.extend(contents.as_bytes());
    data
}

fn sample() -> Vec<u8> {
    let header = json!({
        "files": {
            "plugin.json": {"offset":"0", "size":MANIFEST.len()},
            "dist": {"files":{"test.js":{"offset":MANIFEST.len().to_string(), "size":SCRIPT.len()}}},
            "index.html":{"offset":(MANIFEST.len()+SCRIPT.len()).to_string(),"size":4}
        }
    });
    asar(&header.to_string(), &format!("{MANIFEST}{SCRIPT}demo"))
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn asar_gzip_and_wrapped_zip_install_the_reviewed_script_only() {
    for (path, bytes) in [
        ("sample.upx", gzip(&sample())),
        ("raw.UPX", sample()),
        ("sample.zip", zip("", |_| {})),
        ("project.ZIP", zip("demo/", |_| {})),
        ("zipped.upx", zip("", |_| {})),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join(path);
        fs::write(&source, bytes).unwrap();
        let snapshot = preview(&source).unwrap();
        assert_eq!(snapshot.features[0].cmds, ["转换"]);
        fs::write(&source, "changed").unwrap();
        let root = dir.path().join("plugins");
        let saved = snapshot.install(&root).unwrap();
        assert_eq!(
            fs::read_to_string(saved.join("dist/test.js")).unwrap(),
            SCRIPT
        );
        assert!(!saved.join("index.html").exists());
        assert!(snapshot.install(&root).is_err());
        assert_eq!(crate::discover(&root)[0].id, snapshot.id);
    }
}

#[test]
fn web_package_uses_a_temporary_static_allowlist() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("web.zip");
    fs::write(
        &source,
        zip("demo/", |z| {
            add(z, "demo/index.html", b"demo");
            add(z, "demo/dist/img.png", b"png");
            add(z, "demo/tools.exe", b"ignored");
            add(z, "demo/.rtools/review.json", b"ignored");
            add(z, "demo/.git/meta.js", b"ignored");
        }),
    )
    .unwrap();
    let PackagePreview::Web(stage) = preview_package(&source).unwrap() else {
        panic!("expected web")
    };
    let root = stage.path().to_owned();
    assert_eq!(
        fs::read_to_string(root.join("plugin.json")).unwrap(),
        MANIFEST
    );
    assert_eq!(fs::read(root.join("dist/img.png")).unwrap(), b"png");
    assert!(root.join("index.html").exists());
    assert!(!root.join(".rtools").exists());
    assert!(!root.join("tools.exe").exists());
    assert!(!root.join(".git").exists());
    drop(stage);
    assert!(!root.exists());
    let path = dir.path().join("web.upx");
    fs::write(&path, gzip(&sample())).unwrap();
    let PackagePreview::Web(stage) = preview_package(&path).unwrap() else {
        panic!("expected web")
    };
    assert_eq!(fs::read(stage.path().join("index.html")).unwrap(), b"demo");
}

#[test]
fn rejects_links_collisions_special_paths_and_multiple_packages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plugin.zip");
    for extra in [
        "second/plugin.json",
        "../tmp",
        "./a",
        "a//foo",
        "C:/x",
        "metadata:ads",
        "COM1.js",
        "Lpt¹.txt",
        "foo. /x",
        "pLUgin.json",
        "dist",
        "dist/test.js/x",
        "Dist/script.js",
        r"foo\bar",
    ] {
        fs::write(&path, zip("", |z| add(z, extra, b"a"))).unwrap();
        assert!(preview(&path).is_err(), "{extra}");
        assert!(preview_package(&path).is_err(), "{extra}");
    }
    fs::write(&path, zip("demo/", |z| add(z, "outside", b"a"))).unwrap();
    assert!(preview(&path).is_err());
    fs::write(
        &path,
        zip("", |z| {
            z.add_symlink("link", "index.html", SimpleFileOptions::default())
                .unwrap();
        }),
    )
    .unwrap();
    assert!(preview(&path).is_err());
}

#[test]
fn asar_advertised_manifest_digest_must_match_the_bytes() {
    use sha2::{Digest, Sha256};
    let header = json!({"files":{"plugin.json":{
        "size": MANIFEST.len(), "offset":"0",
        "integrity":{"algorithm":"SHA256","hash":format!("{:x}", Sha256::digest(MANIFEST))}
    }}});
    let mut bytes = asar(&header.to_string(), MANIFEST);
    asar::read(bytes.clone(), &mut archive::Index::default()).unwrap();
    *bytes.last_mut().unwrap() = b' ';
    let err = asar::read(bytes, &mut archive::Index::default()).unwrap_err();
    assert!(err.contains("SHA-256"));
}

#[test]
fn asar_rejects_links_outside_reads_bad_offsets_duplicates_and_corruption() {
    for item in [
        json!({"link":"dist"}),
        json!({"size":0,"unpacked":true}),
        json!({"size":1,"offset":usize::MAX.to_string()}),
        json!({"size":3,"offset":"1"}),
        json!({"size":1,"offset":"0","integrity":{"algorithm":"SHA256","hash":"wrong"}}),
    ] {
        let header = json!({"files":{"entry":item}});
        let bytes = asar(&header.to_string(), "a");
        assert!(asar::read(bytes, &mut archive::Index::default()).is_err());
    }
    for header in [
        r#"{"files":{"a":{"size":1,"offset":"0"},"b":{"size":1,"offset":"0"}}}"#,
        r#"{"files":{"a":{"size":1,"offset":"0"},"a":{"size":1,"offset":"1"}}}"#,
    ] {
        assert!(asar::read(asar(header, "ab"), &mut archive::Index::default()).is_err());
    }
    let mut trailing = gzip(&sample());
    trailing.push(0);
    let mut invalid_size = sample();
    invalid_size[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    for bytes in [
        trailing,
        invalid_size,
        gzip(&sample())[..20].to_vec(),
        vec![],
    ] {
        assert!(asar::read(bytes, &mut archive::Index::default()).is_err());
    }
}

#[test]
fn packaged_limits_apply_before_install_and_preload_dependencies_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.zip");
    for script in [
        b"require('node:fs')".to_vec(),
        vec![b'a'; MAX_SCRIPT_BYTES + 1],
    ] {
        let mut z = Writer::new(Cursor::new(vec![]));
        add(&mut z, "plugin.json", MANIFEST.as_bytes());
        add(&mut z, "dist/test.js", &script);
        fs::write(&path, z.finish().unwrap().into_inner()).unwrap();
        assert!(preview(&path).is_err());
    }
    fs::write(
        &path,
        zip("", |z| {
            for i in 0..1024 {
                add(z, &format!("extra/{i}"), b"");
            }
        }),
    )
    .unwrap();
    assert!(preview(&path).is_err());
    let mut index = archive::Index::default();
    assert!(
        index
            .insert("x", Some((1, archive::MAX_TOTAL + 1)))
            .is_err()
    );
    let signed = dir.path().join("signed.upxs");
    fs::write(&signed, gzip(&sample())).unwrap();
    assert!(preview(&signed).is_err());
    assert!(preview_package(&signed).is_err());
    let unknown = dir.path().join("unknown.upx");
    fs::write(&unknown, b"not a supported package").unwrap();
    assert!(preview(&unknown).is_err());
}

#[test]
fn routing_depends_on_main_and_uses_the_original_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plugin.zip");
    let manifest = MANIFEST.replace(r#""main":"index.html","#, "");
    let mut z = Writer::new(Cursor::new(vec![]));
    add(&mut z, "plugin.json", manifest.as_bytes());
    add(&mut z, "dist/test.js", SCRIPT.as_bytes());
    add(&mut z, "index.html", b"unrelated");
    fs::write(&path, z.finish().unwrap().into_inner()).unwrap();
    let PackagePreview::Text(value) = preview_package(&path).unwrap() else {
        panic!("expected text")
    };
    assert_eq!(value.name, "示例");
    let mut z = Writer::new(Cursor::new(vec![]));
    add(
        &mut z,
        "plugin.json",
        br#"{"name":"demo","main":"index.html","features":[{"code":"v","cmds":"view"}]}"#,
    );
    add(&mut z, "index.html", b"the web entry");
    fs::write(&path, z.finish().unwrap().into_inner()).unwrap();
    let PackagePreview::Web(stage) = preview_package(&path).unwrap() else {
        panic!("expected web")
    };
    assert_eq!(
        fs::read(stage.path().join("index.html")).unwrap(),
        b"the web entry"
    );
}
