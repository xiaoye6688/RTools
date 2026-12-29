use super::*;
use serde_json::json;

#[test]
fn typescript_is_an_opt_in_runtime_with_erasable_types_only() {
    for version in ["v22.18.0\n", "v23.6.0\r\n", "v24.12.0", "v25.0.0"] {
        assert!(supports_typescript(version));
    }
    for version in ["v22.17.0", "v23.5.0", "v18.20.0", "", "latest"] {
        assert!(!supports_typescript(version));
    }
}

#[test]
fn invalid_scripts_fail_before_tool_lookup() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("plugin");
    fs::create_dir(&dir).unwrap();
    fs::write(root.path().join("outside.js"), "").unwrap();
    fs::write(dir.join("wrong.ts"), "").unwrap();
    for (entry, kind) in [
        ("../outside.js", Kind::Node),
        ("wrong.ts", Kind::Node),
        ("wrong.ts", Kind::Rust),
        ("wrong.ts", Kind::Js),
        ("missing.rs", Kind::Rust),
    ] {
        let err = run(&dir, entry, kind, &json!({})).unwrap_err();
        assert!(!err.contains("Node.js"));
        assert!(!err.contains("rustc"));
    }
}

#[test]
fn path_ignores_plugin_local_tools_and_relative_paths() {
    let root = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(root.path()).unwrap();
    let bin = dir.join("bin");
    fs::create_dir(&bin).unwrap();
    for path in [&dir, &bin] {
        fs::write(path.join(format!("node{}", env::consts::EXE_SUFFIX)), "").unwrap();
    }
    let tools = Tools::from_paths(vec![PathBuf::from("."), dir.clone(), bin], &dir);
    assert!(tools.0.is_empty());
    assert!(tools.resolve("node", &dir).is_none());
}

#[test]
#[ignore = "仅由以下进程回收测试作为子进程调用"]
fn child_fixture() {
    match env::var("RTOOLS_TEST_PROGRAM").as_deref() {
        Ok("hang") => thread_wait(),
        Ok("large") => {
            print!("{}", "x".repeat(1024 * 1024 + 1));
            thread_wait();
        }
        Ok("descendant") => {
            // 故意令后代持有输出管道，检查主程序退出时能否及时关闭。
            let child = fixture("hang").spawn().unwrap();
            drop(child);
        }
        _ => {}
    }
}

fn thread_wait() {
    std::thread::sleep(Duration::from_secs(30));
}

fn fixture(mode: &str) -> Command {
    let mut child = Command::new(env::current_exe().unwrap());
    child.env("RTOOLS_TEST_PROGRAM", mode).args([
        "--ignored",
        "--exact",
        "program::tests::child_fixture",
        "--nocapture",
    ]);
    child
}

#[test]
fn timeout_still_works_with_unread_input() {
    let result = process::capture(
        fixture("hang"),
        vec![0; 512 * 1024],
        Duration::from_millis(350),
        "执行失败",
    );
    assert!(result.unwrap_err().contains("超时"));
}

#[test]
fn kills_overflow_and_descendants_holding_the_output_pipe() {
    let capture =
        |mode| process::capture(fixture(mode), vec![], Duration::from_secs(5), "执行失败");
    assert!(capture("large").unwrap_err().contains("1 MiB"));
    assert!(capture("descendant").is_ok());
}

#[test]
#[ignore = "需要本机已安装支持原生类型擦除的 Node.js"]
fn installed_node_and_typescript_process_json() {
    let root = tempfile::tempdir().unwrap();
    let input = json!({"query": "中文\n😸", "files": [], "language": "ko-KR"});
    for (entry, kind, declaration) in [
        ("main.mjs", Kind::Node, "const value"),
        (
            "main.mts",
            Kind::Typescript,
            "const value: { query: string, language: string }",
        ),
    ] {
        let source = format!(
            r#"import {{ readFileSync }} from 'node:fs';
            {declaration} = JSON.parse(readFileSync(0, 'utf8'));
            if (value.language !== process.env.RTOOLS_LANGUAGE) throw Error("language");
            process.stdout.write(value.query);"#
        );
        fs::write(root.path().join(entry), source).unwrap();
        assert_eq!(run(root.path(), entry, kind, &input).unwrap(), "中文\n😸");
    }
}

#[test]
#[ignore = "需要本机已安装 Rust 1.85+ 和可用链接器"]
fn installed_rust_compiles_without_writing_to_the_plugin() {
    let root = tempfile::tempdir().unwrap();
    let input = json!({"query": "中文\n😸", "language": "de-DE"});
    fs::write(
        root.path().join("main.rs"),
        r#"fn main() {
            assert_eq!(std::env::var("RTOOLS_LANGUAGE").unwrap(), "de-DE");
            let mut data = String::new();
            std::io::stdin().read_line(&mut data).unwrap();
            print!("{}", data);
        }"#,
    )
    .unwrap();
    let output = run(root.path(), "main.rs", Kind::Rust, &input).unwrap();
    assert_eq!(output, format!("{input}\n"));
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
#[ignore = "需要本机已安装 Node.js"]
fn installed_node_uses_private_paths_and_a_child_process() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    #[cfg(unix)]
    let dir = &fs::canonicalize(dir).unwrap();
    let paths = crate::tools::prepare(dir).unwrap();
    let source = r#"import { readFileSync, writeFileSync } from 'node:fs';
        import { execFileSync } from 'node:child_process';
        import { join } from 'node:path';
        const { paths, files } = JSON.parse(readFileSync(0, "utf8"));
        const converted = execFileSync(process.execPath, ["-e",
            "process.stdout.write(require('node:fs').readFileSync(0))"],
            {input: Buffer.from(files[0].base64, "base64")});
        writeFileSync(join(paths.data, "result.bin"), converted, {flag:"wx"});
        process.stdout.write("ok");"#;
    fs::write(dir.join("convert.mjs"), source).unwrap();
    let input = json!({"files": [{"base64": "AQID"}], "paths": paths});
    let output = run(dir, "convert.mjs", Kind::Node, &input).unwrap();
    assert_eq!(output, "ok");
    assert_eq!(fs::read(paths.data.join("result.bin")).unwrap(), [1, 2, 3]);
}

/// 只复制明确列出的仓库样例和入口，在临时目录重走发现、确认、运行流程。
fn bundled_example(id: &str, entry: &str, kind: Kind, input: &Value) -> String {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(id);
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/local-tools")
        .join(id);
    fs::create_dir(&dir).unwrap();
    for file in ["plugin.json", entry] {
        fs::copy(source.join(file), dir.join(file)).unwrap();
    }
    let plugin = crate::discover(root.path()).pop().unwrap();
    assert_eq!(plugin.id, id);
    let ext = plugin.extension;
    assert_eq!(ext.kind, kind);
    assert_eq!(ext.entry, entry);
    ext.verify(&dir, id).unwrap();
    run(&dir, &ext.entry, ext.kind, input).unwrap()
}

#[test]
#[ignore = "需要本机已安装支持原生类型擦除的 Node.js"]
fn bundled_node_and_typescript_receive_the_host_query() {
    let input = json!({"query": "蓝莓，苹果\n蓝莓"});
    assert_eq!(
        bundled_example("node-lines", "index.mjs", Kind::Node, &input),
        "蓝莓\n苹果"
    );
    let input = json!({"query": "Moon river MOON"});
    assert_eq!(
        bundled_example("ts-words", "index.mts", Kind::Typescript, &input),
        "moon × 2\nriver × 1"
    );
}

#[test]
#[ignore = "需要本机已安装 Rust 1.85+ 和可用链接器"]
fn bundled_rust_receives_one_json_line() {
    let input = json!({"query": "蓝莓\n😸"});
    let text = bundled_example("rust-bytes", "main.rs", Kind::Rust, &input);
    let len = serde_json::to_vec(&input).unwrap().len();
    assert!(text.starts_with(&format!("输入 JSON 共 {len} 字节")));
}
