//! 在隔离的数据目录验证运行器的宿主授权。所有网址都应在连接前被拒绝。
use rtools_plugins::{render, render_authorized, render_authorized_localized, render_localized};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const SCRIPT: &str = r#"
import { List, getLanguage, http, requestPin } from "@rtools/declarative-ui";
export default async function Main({ files, screenshot, language }) {
    let messages = [];
    try { await http.get("http://example.invalid"); }
    catch (e) { messages.push(e.message); }
    try { await http.post("https://other.invalid", { data: 42 }); }
    catch (e) { messages.push(e.message); }
    return List({ navigationTitle: language + "/" + getLanguage() }, [
        List.Item({ title: files[0]?.name ?? "empty",
            subtitle: String(files[0]?.base64.length ?? 0), onAction: requestPin }),
        List.Item({ title: screenshot?.base64 ?? "none", subtitle: messages.join(" / ") })
    ]);
}
"#;

pub(super) fn isolated(storage: &Path) {
    let status = Command::new(std::env::current_exe().unwrap())
        .arg("--verify-authorized")
        .env("RTOOLS_DATA_DIR", storage)
        .status()
        .unwrap();
    assert!(status.success());
}

pub(super) fn verify() {
    let temp = tempfile::tempdir().unwrap();
    verify_language(temp.path());
    let dir = super::plugin(temp.path(), "authorization", SCRIPT, &[]);
    let name = "示例图片.png";
    let file = json!({
        "name": name, "extension": "png", "size": 786432, "base64": "AAAA".repeat(262144)
    });
    let input = json!({
        "files": [file], "screenshot": {"name":"capture.png","base64":"YWJj"}
    });
    let origins = ["https://example.invalid".to_owned()];
    assert!(render_authorized(&dir, "", None, &input, &[]).is_err());
    assert!(render_authorized(&dir, "", None, &Value::Null, &origins).is_err());

    let manifest = json!({
        "id":"same-id", "name":"Test", "entry":"dist/index.js",
        "permissions": ["files.read", "screenshot", "network"], "origins": origins
    });
    fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    // 声明权限不会使旧入口自动获得网络、选区或截图。
    let off = render(&dir, "", None).unwrap();
    assert_eq!(off.title, "zh-CN/zh-CN");
    assert_eq!(off.rows[0].title, "empty");
    assert_eq!(off.rows[1].title, "none");
    assert!(off.rows[1].subtitle.contains("未授权"));

    let view = render_authorized_localized(&dir, "", None, &input, &origins, "en-US").unwrap();
    assert_eq!(view.title, "en-US/en-US");
    assert_eq!(view.rows[0].title, name);
    assert_eq!(view.rows[0].subtitle, "1048576");
    assert_eq!(view.rows[1].title, "YWJj");
    assert_eq!(view.rows[1].subtitle.matches("HTTPS").count(), 2);
    assert!(!view.pin_requested);
    let action = view.rows[0].action.as_deref();
    assert!(action.is_some());
    assert!(render(&dir, "", action).is_err());
    assert!(render_authorized(&dir, "", action, &input, &origins).is_err());
    assert!(render_authorized(&dir, "", action, &Value::Null, &[]).is_err());
    let next = render_authorized(&dir, "", action, &Value::Null, &origins).unwrap();
    assert_eq!(next.title, view.title);
    assert_eq!(next.rows[0].title, name);
    assert!(next.pin_requested);
    // 网络操作令牌只能成功提交一次。
    assert!(render_authorized(&dir, "", action, &Value::Null, &origins).is_err());
}

fn verify_language(root: &Path) {
    let script = r#"
        import { List, Form, getLanguage, useLocale, createTranslator } from "@rtools/declarative-ui";
        const initial = getLanguage();
        const tr = createTranslator({ "zh-Hant-TW": { pin: "固定" } });
        export default function Main({ language }) {
            return List({ navigationTitle: [initial, language, useLocale()].join("/") }, [
                List.Item({title: tr("pin"), onAction: () => {}}),
                Form.Checkbox({id: "toggle", title: "已选", value: true})
            ]);
        }
    "#;
    let dir = super::plugin(root, "language", script, &[]);
    let preload = language_preload(root);
    // 每个内置语言都要在模块初始化、入口参数和后续调用中保持一致。
    for (tag, _) in rtools_i18n::languages() {
        let localized = render_localized(&dir, "", None, tag).unwrap();
        assert_eq!(localized.title, format!("{tag}/{tag}/{tag}"));
        assert_eq!(localized.rows[1].title, "已选");
        let imported = render_localized(&preload, "demo", None, tag).unwrap();
        assert_eq!(imported.text, tag);
    }
    let view = render_localized(&dir, "", None, "zh-Hant-TW").unwrap();
    assert_eq!(view.title, "zh-Hant-TW/zh-Hant-TW/zh-Hant-TW");
    assert_eq!(view.rows[0].title, "固定");
    assert_eq!(view.rows[1].subtitle, "已選");
    let token = view.rows[0].action.as_deref().unwrap();
    let replay = render_localized(&dir, "", Some(token), "en").unwrap();
    assert_eq!(replay.title, view.title);
    assert_eq!(replay.rows[1].subtitle, view.rows[1].subtitle);
    let fresh = render_localized(&dir, "", None, "en").unwrap();
    assert_eq!(fresh.title, "en/en/en");
    // 相同文本来自插件时按原样显示，只有宿主生成的复选框状态需要翻译。
    assert_eq!(fresh.rows[1].title, "已选");
    assert_eq!(fresh.rows[1].subtitle, "Selected");
}

fn language_preload(root: &Path) -> std::path::PathBuf {
    let dir = root.join("preload");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("plugin.json"),
        r#"{"preload":"main.js","features":[{"code":"test","cmds":["demo"]}]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("main.js"),
        "const tag = utools.getLanguage(); utools.onPluginEnter(() => tag);",
    )
    .unwrap();
    rtools_plugins::utools::preview(&dir)
        .unwrap()
        .install(&root.join("imported"))
        .unwrap()
}
