//! End-to-end worker tests use a custom harness, since the test executable is
//! itself the worker. Only these local fixtures are executed by cargo test.
#[path = "worker/authorized.rs"]
mod authorized;
#[path = "worker/modules.rs"]
mod modules;
#[path = "worker/utools.rs"]
mod utools;
use rtools_plugins::{discover, render_in, run_worker_if_requested, with_input};
use std::{
    fs,
    path::{Path, PathBuf},
};

const FORM: &str = r#"
import { Form, ActionPanel, Action, LocalStorage, useState } from "@rtools/declarative-ui";
import { label } from "./label.js";
export default async function Main() {
    const [value, setValue] = useState(await LocalStorage.getItem("../key") ?? "");
    const actions = ActionPanel({}, [
        Action({ title: "保存", onAction: () => LocalStorage.setItem("../key", value) }),
        Action.CopyToClipboard({ title: "复制", content: value }),
    ]);
    return Form({ actions, navigationTitle: label }, [
        Form.TextArea({ title: "文本", id: "field", onChange: setValue, value }),
    ]);
}
"#;

fn plugin(root: &Path, name: &str, script: &str, permissions: &[&str]) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(dir.join("dist")).unwrap();
    let manifest = serde_json::json!({
        "id": "same-id", "name": "Test", "entry": "dist/index.js", "permissions": permissions
    });
    fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    fs::write(dir.join("dist/index.js"), script).unwrap();
    fs::write(dir.join("dist/label.js"), "export const label = '测试';").unwrap();
    dir
}

fn main() {
    if run_worker_if_requested() {
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--verify-authorized") {
        return authorized::verify();
    }
    let temp = tempfile::tempdir().unwrap();
    let plugins = temp.path().join("plugins");
    let storage = temp.path().join("storage");
    let first = plugin(&plugins, "first", FORM, &["clipboard", "fs", "network"]);
    let second = plugin(&plugins, "second", FORM, &[]);
    let broken = plugin(&plugins, "broken", "throw new Error('only on launch')", &[]);
    assert_eq!(discover(&plugins).len(), 3);
    assert!(!storage.exists());
    assert!(
        render_in(&storage, &broken, "", None)
            .unwrap_err()
            .contains("only on launch")
    );

    // Queries and edits are data, not module source. A field may be multiline.
    let input = "中文 🐱\n\"; throw Error('bad'); //";
    let view = render_in(&storage, &first, input, None).unwrap();
    assert_eq!(view.title, "测试");
    assert_eq!(view.rows[0].value, input);
    assert!(view.rows[0].editable && view.copy.is_none());
    let original_copy = view.rows[2].action.as_deref();
    let copied = render_in(&storage, &first, input, original_copy).unwrap();
    assert_eq!(copied.copy.as_deref(), Some(input));
    assert!(render_in(&storage, &second, input, original_copy).is_err());
    assert!(render_in(&storage, &first, "changed", original_copy).is_err());
    let other = render_in(&storage, &second, "private", None).unwrap();
    let blocked = render_in(
        &storage,
        &second,
        "private",
        other.rows[2].action.as_deref(),
    )
    .unwrap();
    assert!(blocked.copy.is_none() && !blocked.image_copy_allowed);
    assert_eq!(fs::read_dir(&storage).unwrap().count(), 0);

    let token = view.rows[0].action.as_deref().unwrap();
    assert!(with_input(token, &"x".repeat(32 * 1024 + 1)).is_err());
    let updated = with_input(token, "第一行\n第二行").unwrap();
    let edited = render_in(&storage, &first, input, Some(&updated)).unwrap();
    assert_eq!(edited.rows[0].value, "第一行\n第二行");
    render_in(&storage, &first, input, edited.rows[1].action.as_deref()).unwrap();
    assert!(!temp.path().join("key").exists());
    let fresh = render_in(&storage, &first, "", None).unwrap();
    assert_eq!(fresh.rows[0].value, "第一行\n第二行");
    assert_eq!(
        render_in(&storage, &second, "", None).unwrap().rows[0].value,
        ""
    );
    let conflict = render_in(&storage, &first, input, view.rows[1].action.as_deref()).unwrap_err();
    assert!(conflict.contains("已被更新"));
    // Code cannot change between the user's selection and replay.
    fs::write(first.join("dist/index.js"), "throw new Error('changed')").unwrap();
    assert!(
        render_in(&storage, &first, "", fresh.rows[2].action.as_deref())
            .unwrap_err()
            .contains("插件文件已变化")
    );
    check_runtime_boundaries(&plugins, &storage);
    utools::verify();
    modules::verify();
    authorized::isolated(&storage);
    println!("ok isolated worker, storage, permissions, form edits, imports, confirmation, limits");
}

// No Node, browser, native module or filesystem fallback.
fn check_runtime_boundaries(plugins: &Path, storage: &Path) {
    let denied = plugin(
        plugins,
        "denied",
        "import 'node:fs'; export default function Main() {}",
        &["fs"],
    );
    assert!(render_in(storage, &denied, "", None).is_err());
    let restricted = plugin(
        plugins,
        "restricted",
        r#"
        import { Detail } from "@rtools/declarative-ui";
        export default async function Main() {
            let denied = false;
            try { await import("node:child_process"); } catch { denied = true; }
            return Detail({ markdown: [typeof process, typeof require, typeof fetch,
                typeof XMLHttpRequest, typeof WebSocket, denied].join(",") });
        }
    "#,
        &["network", "fs"],
    );
    assert_eq!(
        render_in(storage, &restricted, "", None).unwrap().text,
        "undefined,undefined,undefined,undefined,undefined,true"
    );
    let menu = plugin(
        plugins,
        "menu",
        r#"
        import { Action, ActionPanel, List, Clipboard, confirmAlert } from "@rtools/declarative-ui";
        export default function Main() {
            return List({}, [List.Item({ title: "记录", actions: ActionPanel({}, [
                Action({ title: "默认", onAction: () => {} }),
                Action({ title: "继续", onAction: async () => {
                    if (await confirmAlert({ title: "确认继续？" })) await Clipboard.copy("ok");
                } })
            ]) })]);
        }
    "#,
        &["clipboard"],
    );
    let run_menu = |token| render_in(storage, &menu, "", token).unwrap();
    let home = run_menu(None);
    let menu_view = run_menu(home.rows[1].action.as_deref());
    let confirmation = run_menu(menu_view.rows[0].action.as_deref());
    assert_eq!(confirmation.text, "确认继续？");
    assert!(confirmation.copy.is_none());
    assert!(
        run_menu(confirmation.rows[0].action.as_deref())
            .copy
            .is_none()
    );
    assert_eq!(
        run_menu(confirmation.rows[1].action.as_deref())
            .copy
            .as_deref(),
        Some("ok")
    );
    let recursion = plugin(
        plugins,
        "recursion",
        "export default function f() { return 1 + f(); }",
        &[],
    );
    assert!(render_in(storage, &recursion, "", None).is_err());
}
