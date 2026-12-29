//! 在内存中构造 RTools 插件包，以真实的目录、清单和解包器校验边界。
use super::*;
use serde_json::{Value, json};
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

fn manifest() -> Value {
    json!({
        "id":"test-app", "name":"中文测试样例", "version":"1.2.0",
        "entry":"dist/index.js", "description":"测试", "permissions":["clipboard"]
    })
}

fn module() -> Value {
    json!({"id":"test-app", "name":"中文测试样例", "description":"测试", "abi":1})
}

fn listing(runtime: Runtime) -> Listing {
    let mut row = manifest();
    if runtime == Runtime::Wasm {
        row["entry"] = json!("plugin.wasm");
        row["permissions"] = json!([]);
    }
    row["runtime"] = json!(runtime.label().to_lowercase());
    row["author"] = json!("示例作者");
    row["category"] = json!("文本");
    row["featured"] = json!(false);
    row["changelog"] = json!("首次发布");
    row["size"] = json!(123);
    row["sha256"] = json!("0".repeat(64));
    let index = json!({"schema":1, "plugins":[row]});
    crate::parse_catalog(index.to_string().as_bytes())
        .unwrap()
        .remove(0)
}

type Writer = ZipWriter<Cursor<Vec<u8>>>;

fn archive(data: Value, add: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    zip.start_file("plugin.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(data.to_string().as_bytes()).unwrap();
    add(&mut zip);
    zip.finish().unwrap().into_inner()
}

fn fixture(data: Value, extra: impl FnOnce(&mut Writer)) -> Vec<u8> {
    archive(data, |zip| {
        let options = SimpleFileOptions::default();
        zip.add_directory("dist/", options).unwrap();
        zip.start_file("dist/index.js", options).unwrap();
        zip.write_all(b"// No executable fixture.").unwrap();
        extra(zip);
    })
}

fn inspect_archive(runtime: Runtime, bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let listing = listing(runtime);
    unpack(bytes, &listing, listing.package.as_ref().unwrap())
}

#[test]
fn accepts_manifest_entry_and_nested_scripts() {
    let bytes = fixture(manifest(), |zip| {
        zip.start_file("dist/sub/helper.js", SimpleFileOptions::default())
            .unwrap();
        zip.write_all("// 辅助模块".as_bytes()).unwrap();
    });
    let files = inspect_archive(Runtime::Js, &bytes).unwrap();
    assert_eq!(files.len(), 3);
    assert_eq!(files["dist/sub/helper.js"], "// 辅助模块".as_bytes());
    assert!(files.contains_key("dist/index.js") && files.contains_key("plugin.json"));
}

#[test]
fn checks_identity_permissions_and_entry_again_inside_manifest() {
    for (key, value) in [
        ("id", json!("other-app")),
        ("version", json!("0.0.0")),
        ("name", json!("其他插件")),
        ("description", json!("其他说明")),
        ("entry", json!("dist/other.js")),
        ("entry", json!("C:/dist/index.js")),
        ("permissions", json!([])),
        ("permissions", json!(["clipboard", "network"])),
        ("requireAdmin", json!(true)),
        ("nativeComponents", json!([{"name":"abc"}])),
        ("revoked", json!(true)),
    ] {
        let mut altered = manifest();
        altered[key] = value;
        let bytes = fixture(altered, |_| {});
        assert!(inspect_archive(Runtime::Js, &bytes).is_err(), "{key}");
    }
}

#[test]
fn requires_nonempty_entry_and_valid_zip() {
    assert!(inspect_archive(Runtime::Js, b"not a zip").is_err());
    let missing = archive(manifest(), |_| {});
    let empty = archive(manifest(), |zip| {
        zip.start_file("dist/index.js", SimpleFileOptions::default())
            .unwrap();
    });
    for bytes in [missing, empty] {
        assert!(inspect_archive(Runtime::Js, &bytes).is_err());
    }
}

#[test]
fn wasm_only_accepts_a_single_binary_with_v1_header_and_abi() {
    let header = b"\0asm\x01\0\0\0";
    let binary = |data: Value, bytes: &[u8], extra| {
        let zip = archive(data, |zip| {
            zip.start_file("plugin.wasm", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
            if extra {
                zip.start_file("index.js", SimpleFileOptions::default())
                    .unwrap();
            }
        });
        inspect_archive(Runtime::Wasm, &zip)
    };
    assert_eq!(
        binary(module(), header, false).unwrap()["plugin.wasm"],
        header
    );
    for invalid in [b"invalid".as_slice(), b"\0asm\x02\0\0\0", b""] {
        assert!(binary(module(), invalid, false).is_err());
    }
    assert!(binary(module(), header, true).is_err());
    for (key, value) in [
        ("abi", json!(2)),
        ("id", json!("wrong-id")),
        ("permissions", json!(["clipboard"])),
        ("description", json!("x".repeat(8192))),
    ] {
        let mut doc = module();
        doc[key] = value;
        assert!(binary(doc, header, false).is_err());
    }
    let mut big = header.to_vec();
    big.resize(2 * 1024 * 1024 + 1, 0);
    assert!(binary(module(), &big, false).is_err());
}

#[test]
fn rejects_archive_traversal_native_files_case_collisions_and_symlinks() {
    for path in [
        "../outside.js",
        "dist/../outside.js",
        "dist/./index.js",
        "/dist/other.js",
        "dist//bad.js",
        "dist/CON.js",
        "dist/Lpt1.js",
        "dist/NUL.js",
        "dist/hidden:stream.js",
        "dist/bad./foo.js",
        "dist/a /x.js",
        "C:/temp/file.txt",
        r"dist\..\bad.js",
        "dist/INDEX.js",
        "native.node",
        "src/addon.node",
        "src/helper.ts",
        "icon.svg",
        "package.json",
        "README.md",
        ".rtools-market-v1/receipt.json",
        "dist/worker.mjs",
        "tests/worker.swift",
        "tests/fixtures/helper.dylib",
        "dist/index.tsx",
        "dist/addon.dll",
        "addon.dylib",
        "dist/native.wasm",
        "outside.js",
        "dist/1/2/3/4/5/6/too-deep.js",
    ] {
        let bytes = fixture(manifest(), |zip| {
            zip.start_file(path, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"// fixture").unwrap();
        });
        assert!(inspect_archive(Runtime::Js, &bytes).is_err(), "{path}");
    }
    let bytes = fixture(manifest(), |zip| {
        zip.add_symlink("dist/link.js", "index.js", SimpleFileOptions::default())
            .unwrap();
    });
    assert!(inspect_archive(Runtime::Js, &bytes).is_err());
}

#[test]
fn limits_script_size_count_and_encoding() {
    for content in [vec![b'x'; 2 * 1024 * 1024], vec![0xff], vec![0_u8]] {
        let bytes = fixture(manifest(), |zip| {
            zip.start_file("dist/helper.js", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&content).unwrap();
        });
        assert!(inspect_archive(Runtime::Js, &bytes).is_err());
    }
    let bytes = fixture(manifest(), |zip| {
        for i in 0..64 {
            zip.start_file(format!("dist/script{i}.js"), SimpleFileOptions::default())
                .unwrap();
        }
    });
    assert!(inspect_archive(Runtime::Js, &bytes).is_err());
}
