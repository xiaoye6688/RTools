use super::catalog::{DISABLED, MANAGED, discover_in, register};
use std::fs;

use super::*;
use rtools_plugins::Row;

#[test]
fn managed_plugin_disable_survives_refresh_and_preserves_files() {
    use std::time::{SystemTime, UNIX_EPOCH};

    // 使用独立的临时安装目录，绝不读取或修改真实用户配置。
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("rtools-plugins-{}-{nonce}", std::process::id()));
    let dir = root.join("demo");
    let manifest = dir.join("plugin.json");
    let entry = dir.join("main.js");
    let data = root.join("plugin-data");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(
        &manifest,
        r#"{"id":"demo","name":"Demo","entry":"main.js"}"#,
    )
    .unwrap();
    fs::write(&entry, "// demo").unwrap();
    fs::write(&data, "user data").unwrap();
    let scan = || Panel::with_plugins(discover_in(&root, &root.join("unused")));

    let manual = scan();
    assert_eq!(manual.local[0].state, State::Manual);
    assert!(manual.local[0].toggle().is_err());
    assert!(!dir.join(MANAGED).exists());

    register(&dir).unwrap();
    let enabled = scan();
    assert_eq!(enabled.entries()[0].target, "plugin:demo");
    enabled.local[0].toggle().unwrap();
    assert!(enabled.local[0].toggle().is_err());
    let mut disabled = scan();
    assert!(disabled.entries().is_empty());
    let _ = disabled.open(Some("plugin:demo"));
    assert!(disabled.active_item().is_none());
    assert!(disabled.message.as_deref().unwrap().contains("停用"));
    assert!(disabled.local[0].execute("", None).is_err());

    let extra = dir.join(MANAGED).join(DISABLED).join("unexpected");
    fs::create_dir(&extra).unwrap();
    assert!(disabled.local[0].toggle().is_err());
    assert!(extra.is_dir());
    fs::remove_dir(&extra).unwrap();
    disabled.local[0].toggle().unwrap();
    assert_eq!(scan().entries(), enabled.entries());
    assert_eq!(fs::read_to_string(&data).unwrap(), "user data");
    assert_eq!(fs::read_to_string(&entry).unwrap(), "// demo");

    fs::remove_file(&data).unwrap();
    fs::remove_file(&entry).unwrap();
    fs::remove_file(&manifest).unwrap();
    fs::remove_dir(dir.join(MANAGED)).unwrap();
    fs::remove_dir(&dir).unwrap();
    fs::remove_dir(&root).unwrap();
}

fn panel() -> Panel {
    let plugin = |runtime, target: &str| Plugin {
        item: Item {
            name: "测试插件".into(),
            target: target.into(),
        },
        dir: PathBuf::new(),
        runtime,
        description: String::new(),
        state: State::Manual,
    };
    Panel::with_plugins(vec![
        plugin(Runtime::Js, "plugin:demo"),
        plugin(Runtime::Wasm, "wasm:demo"),
    ])
}

#[test]
fn launcher_targets_are_distinct_and_opening_never_executes() {
    let mut panel = panel();
    assert_eq!(panel.entries()[0].target, "plugin:demo");
    assert_eq!(panel.entries()[1].target, "wasm:demo");
    let _ = panel.open(Some("wasm:demo"));
    assert!(matches!(&panel.page, Page::Runner(p) if p.runtime == Runtime::Wasm));
    assert_eq!(panel.active_item(), Some(&panel.entries()[1]));
    let _ = panel.update(Msg::Input("hello".into()));
    assert!(!panel.runner.busy);
    assert!(!panel.listing);
    assert!(panel.runner.result.is_none());
    let _ = panel.open(Some("plugin:missing"));
    assert!(matches!(panel.page, Page::Local));
    assert!(panel.active_item().is_none());
    assert!(panel.message.is_some());
    assert!(panel.runner.input.is_empty());
}

#[test]
fn bundled_wasm_produces_a_preview_without_touching_the_clipboard() {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("crates/wasm/examples/ascii-uppercase");
    let plugin = Plugin {
        item: Item {
            name: "大写".into(),
            target: "wasm:ascii-uppercase".into(),
        },
        runtime: Runtime::Wasm,
        dir,
        description: String::new(),
        state: State::Manual,
    };
    let output = plugin.execute("你好，RTools!", None).unwrap();
    let mut panel = Panel::with_plugins(vec![plugin]);
    let _ = panel.open(Some("wasm:ascii-uppercase"));
    let _ = panel.update(Msg::Rendered(panel.runner.revision, Ok(output)));
    assert_eq!(
        panel.runner.result.as_ref().unwrap().view.copy.as_deref(),
        Some("你好，RTOOLS!")
    );
    assert!(!panel.runner.copying);
    let _ = panel.view();
}

#[test]
fn changed_input_discards_late_results_and_action_tokens() {
    let mut panel = panel();
    let _ = panel.open(Some("plugin:demo"));
    let previous = panel.runner.revision;
    let result = Output::new(View {
        rows: vec![Row {
            action: Some("opaque".into()),
            ..Row::default()
        }],
        copy: Some("old data".into()),
        ..View::default()
    })
    .unwrap();
    let _ = panel.update(Msg::Rendered(previous, Ok(result.clone())));
    assert_eq!(panel.runner.token(0).unwrap(), "opaque");
    let _ = panel.update(Msg::Input("new query".into()));
    let _ = panel.update(Msg::Rendered(previous, Ok(result)));
    let _ = panel.update(Msg::Copy);
    assert!(!panel.runner.copying);
    assert!(panel.runner.result.is_none());
    assert!(panel.runner.token(0).is_err());
}

#[test]
fn form_edits_keep_original_query_and_can_be_cancelled() {
    let mut panel = panel();
    let _ = panel.open(Some("plugin:demo"));
    let _ = panel.update(Msg::Input("original".into()));
    panel.runner.result = Some(
        Output::new(View {
            rows: vec![Row {
                action: Some("expired-session".into()),
                editable: true,
                value: "第一行\n第二行".into(),
                subtitle: "第一行…".into(),
                ..Row::default()
            }],
            ..View::default()
        })
        .unwrap(),
    );
    assert!(panel.runner.token(0).is_err());
    let _ = panel.update(Msg::EditField(0));
    let (_, field) = panel.runner.editing.as_ref().unwrap();
    assert_eq!(field.text().replace("\r\n", "\n"), "第一行\n第二行");
    // 会话过期时保留编辑内容，让用户选择继续编辑或取消。
    let _ = panel.update(Msg::Run(Some(0)));
    assert!(panel.message.is_some());
    assert!(panel.runner.editing.is_some());
    assert_eq!(panel.runner.input, "original");
    assert!(!panel.runner.busy);
    let _ = panel.update(Msg::CancelEdit);
    assert!(panel.runner.editing.is_none());
    assert!(panel.runner.result.is_some());
}

#[test]
fn invalid_images_and_unapproved_copies_are_rejected() {
    for image in [vec![0; 12], vec![0; 128 * 1024 + 1]] {
        assert!(
            Output::new(View {
                image: Some(image),
                ..View::default()
            })
            .is_err()
        );
    }
    let mut panel = panel();
    let _ = panel.open(Some("plugin:demo"));
    panel.runner.result = Some(Arc::new(Output {
        view: View {
            image: Some(vec![]),
            image_copy_allowed: false,
            ..View::default()
        },
        picture: Some(image::Handle::from_rgba(1, 1, vec![0; 4])),
    }));
    let _ = panel.update(Msg::CopyImage);
    assert!(!panel.runner.copying);
}

#[test]
fn browsing_offline_cannot_install_or_request_market() {
    let mut panel = panel();
    let _ = panel.open(None);
    let _ = panel.update(Msg::More);
    let _ = panel.update(Msg::Filter("demo".into()));
    let _ = panel.update(Msg::Details(0));
    let _ = panel.update(Msg::Install);
    assert!(matches!(panel.page, Page::Local));
    assert_eq!(panel.shown, BATCH_SIZE);
    assert!(panel.installing.is_none());
    assert!(!panel.listing);
}
