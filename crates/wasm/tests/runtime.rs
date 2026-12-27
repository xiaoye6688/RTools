//! Fixtures are compiled from local WAT. No test opens the user's plugin directory.
use std::{fs, path::Path};
use tempfile::TempDir;
use ztools_wasm::{discover, run};

fn write_plugin(root: &Path, id: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = root.join(id);
    fs::create_dir(&dir).unwrap();
    let manifest = format!(r#"{{"abi":1,"id":"{id}","name":"测试"}}"#);
    fs::write(dir.join("plugin.json"), manifest).unwrap();
    fs::write(dir.join("plugin.wasm"), bytes).unwrap();
    dir
}

fn fixture(wat: &str, input: &str) -> Result<String, String> {
    let root = TempDir::new().unwrap();
    let dir = write_plugin(root.path(), "local", &wat::parse_str(wat).unwrap());
    run(&dir, input)
}

fn minimal(body: &str) -> String {
    format!(
        r#"(module
        (memory (export "memory") 1)
        (func (export "alloc") (param i32) (result i32) i32.const 0)
        (func (export "run") (param i32 i32) (result i64) {body}))"#
    )
}

#[test]
fn example_build_is_reproducible_and_unicode_safe() {
    let src = include_str!("../examples/ascii-uppercase/plugin.wat");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ascii-uppercase");
    assert_eq!(
        wat::parse_str(src).unwrap(),
        fs::read(dir.join("plugin.wasm")).unwrap()
    );
    let plugins = discover(dir.parent().unwrap());
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].name, "英文转大写");
    assert_eq!(
        run(&dir, "ZTools 42，你好 👩‍💻\nßéx").unwrap(),
        "ZTOOLS 42，你好 👩‍💻\nßéX"
    );
    assert_eq!(run(&dir, "").unwrap(), "");
    let full = "a".repeat(64 * 1024);
    assert_eq!(run(&dir, &full).unwrap(), full.to_ascii_uppercase());
    assert!(run(&dir, &(full + "1")).unwrap_err().contains("64 KiB"));
}

#[test]
fn discovery_is_metadata_only_and_ordered_and_rechecks_on_execution() {
    let root = TempDir::new().unwrap();
    let bytes = wat::parse_str(minimal("i64.const 0")).unwrap();
    let z = write_plugin(root.path(), "z", &bytes);
    let broken = write_plugin(root.path(), "broken", b"not wasm");
    write_plugin(root.path(), "not valid!", &bytes);
    write_plugin(root.path(), "empty", &[]);
    let alias = write_plugin(root.path(), "alias", &bytes);
    fs::write(
        alias.join("plugin.json"),
        br#"{"abi":1,"id":"z","name":"alias"}"#,
    )
    .unwrap();
    let missing = write_plugin(root.path(), "missing", &bytes);
    fs::remove_file(missing.join("plugin.wasm")).unwrap();
    let plugins = discover(root.path());
    assert_eq!(
        plugins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["broken", "z"]
    );
    assert!(run(&broken, "").is_err());
    fs::write(z.join("plugin.json"), br#"{"abi":2,"id":"z","name":"z"}"#).unwrap();
    assert!(run(&z, "").is_err());
    fs::write(
        z.join("plugin.json"),
        br#"{"abi":1,"id":"z","name":"z","entry":"../external.wasm"}"#,
    )
    .unwrap();
    assert!(run(&z, "").is_err());
}

#[test]
fn manifest_and_code_size_are_bounded() {
    let root = TempDir::new().unwrap();
    let dir = write_plugin(root.path(), "large", b"x");
    let manifest = dir.join("plugin.json");
    let code = dir.join("plugin.wasm");
    fs::File::options()
        .write(true)
        .open(code)
        .unwrap()
        .set_len(2 * 1024 * 1024 + 1)
        .unwrap();
    assert!(discover(root.path()).is_empty());
    assert!(run(&dir, "").unwrap_err().contains("2097152"));
    fs::write(manifest, vec![b' '; 8193]).unwrap();
    assert!(run(&dir, "").unwrap_err().contains("8192"));
}

#[test]
fn nonzero_offsets_and_no_retained_instance_state() {
    let wat = r#"(module
        (memory (export "memory") 1)
        (global $calls (mut i32) (i32.const 0))
        (func (export "alloc") (param i32) (result i32) i32.const 24)
        (func (export "run") (param i32 i32) (result i64)
            (if (global.get $calls) (then unreachable))
            (global.set $calls (i32.const 1))
            (i64.or (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32))
                (i64.extend_i32_u (local.get 1)))))"#;
    let root = TempDir::new().unwrap();
    let dir = write_plugin(root.path(), "echo", &wat::parse_str(wat).unwrap());
    for input in ["测试", "\0a", ""] {
        assert_eq!(run(&dir, input).unwrap(), input);
    }
}

#[test]
fn no_imports_even_when_not_used() {
    for import in [
        r#"(import "wasi_snapshot_preview1" "fd_read" (func))"#,
        r#"(import "env" "clipboard" (func))"#,
        r#"(import "host" "memory" (memory 1))"#,
    ] {
        assert!(
            fixture(&format!("(module {import})"), "")
                .unwrap_err()
                .contains("不允许导入")
        );
    }
}

#[test]
fn start_and_run_are_both_metered() {
    let looping = "(loop (br 0))";
    let startup = format!("(module (func $init {looping}) (start $init))");
    let running = minimal(&format!("{looping} i64.const 0"));
    for module in [startup, running] {
        assert!(fixture(&module, "").unwrap_err().contains("执行预算"));
    }
}

#[test]
fn memory_and_table_limits_apply_at_instantiation_and_during_execution() {
    let base = minimal("i64.const 0");
    let initial = base.replace(r#"(export "memory") 1"#, r#"(export "memory") 129"#);
    let table = base.replacen("(module", "(module (table 4097 funcref)", 1);
    let growth = minimal("(drop (memory.grow (i32.const 128))) i64.const 0");
    for module in [initial, table, growth] {
        assert!(fixture(&module, "").is_err());
    }
}

#[test]
fn validates_exports_and_input_pointer() {
    let base = minimal("i64.const 0");
    assert!(
        fixture(&base.replace("\"memory\"", "\"missing\""), "")
            .unwrap_err()
            .contains("memory")
    );
    assert!(
        fixture(&base.replace("\"run\"", "\"wrong\""), "")
            .unwrap_err()
            .contains("run")
    );
    assert!(
        fixture(&base.replacen("i32.const 0", "i32.const -1", 1), "abc")
            .unwrap_err()
            .contains("输入地址")
    );
}

#[test]
fn validates_output_length_pointer_and_encoding() {
    let long = minimal("i64.const 262145");
    let bad_address = minimal("i64.const 0xffffffff00000001");
    let bad_utf8 = minimal("(i32.store8 (i32.const 0) (i32.const 255)) i64.const 1");
    assert!(fixture(&long, "").unwrap_err().contains("输出超过"));
    assert!(fixture(&bad_address, "").unwrap_err().contains("输出地址"));
    assert!(fixture(&bad_utf8, "").unwrap_err().contains("UTF-8"));
}

#[test]
fn symlinked_plugin_file_is_excluded() {
    let root = TempDir::new().unwrap();
    let dir = write_plugin(root.path(), "linked", b"test");
    let external = root.path().join("external");
    let code = dir.join("plugin.wasm");
    fs::rename(&code, &external).unwrap();
    #[cfg(windows)]
    if let Err(error) = std::os::windows::fs::symlink_file(&external, &code) {
        if error.raw_os_error() == Some(1314) {
            // Windows may not grant SeCreateSymbolicLinkPrivilege to this user.
            return;
        }
        panic!("{error}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&external, &code).unwrap();
    assert!(discover(root.path()).is_empty());
    assert!(run(&dir, "").is_err());
}
