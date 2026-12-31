//! 通过真实隔离进程运行仓库内的可信示例，不打开用户的插件目录。
use super::*;
use rtools_plugins::utools::preview;

pub(super) fn verify() {
    let tmp = tempfile::tempdir().unwrap();
    let storage = tmp.path().join("profile");
    let root = tmp.path().join("plugins");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/utools-text");
    let import = preview(&source.join("plugin.json")).unwrap();
    let dir = import.install(&root).unwrap();
    assert!(import.install(&root).is_err());
    let local = discover(&root);
    assert_eq!(
        local[0].commands,
        ["文本转换", "convert", "统计长度", "length"]
    );
    assert!(!storage.exists());
    let run = |query: &str, action| render_in(&storage, &dir, query, action).unwrap();
    let menu = run("你好，世界", None);
    assert_eq!(menu.rows.len(), 2);
    let selected = run("你好，世界", menu.rows[1].action.as_deref());
    assert_eq!(selected.text, "字符数 5");
    assert_eq!(run("length 😸ab", None).text, "字符数 3");
    let input = "convert Hello 世界";
    let list = run(input, None);
    assert_eq!(list.rows[0].title, "HELLO 世界");
    assert!(list.copy.is_none());
    let selected = run(input, list.rows[1].action.as_deref());
    assert_eq!(selected.copy.as_deref(), Some("hello 世界"));
    let search = list.rows.iter().find(|r| r.editable).unwrap();
    let token = with_input(search.action.as_ref().unwrap(), "foo BAR").unwrap();
    let edited = run(input, Some(&token));
    assert_eq!(edited.rows[0].title, "FOO BAR");
    let selected = run(input, edited.rows[0].action.as_deref());
    assert_eq!(selected.copy.as_deref(), Some("FOO BAR"));
    // 仅改指令清单也应让之前的操作令牌失效。
    let manifest = dir.join("plugin.json");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace("convert", "change")).unwrap();
    assert!(render_in(&storage, &dir, input, list.rows[1].action.as_deref()).is_err());
    verify_events(&storage, tmp.path());
    verify_rules(&storage, tmp.path());
}

fn verify_rules(storage: &Path, root: &Path) {
    let src = root.join("rules");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("plugin.json"), r#"{
        "preload":"main.js","features":[
          {"code":"cash","cmds":[{"type":"regex","label":"money","match":"/^[0-9]+$/"}]},
          {"code":"spaces","cmds":[{"type":"over","label":"space","minLength":3,"maxLength":9,"exclude":"/^skip/i"}]}
        ]}"#).unwrap();
    // 经典脚本遵循自己的严格模式声明，仍在无 Node.js API 的工作进程中。
    fs::write(
        src.join("main.js"),
        r#"
        utools.onPluginEnter(action => {
            lastValue = action.payload.substr(1, 3);
            utools.copyText([action.type,action.code,lastValue].join("/"));
            utools.showNotification("copied");
        });
    "#,
    )
    .unwrap();
    let dir = preview(&src).unwrap().install(&root.join("local")).unwrap();
    for (query, expected) in [
        ("12", "regex/cash/2"),
        ("money 12", "regex/cash/2"),
        ("space abcd", "over/spaces/bcd"),
        ("abc", "over/spaces/bc"),
    ] {
        let view = render_in(storage, &dir, query, None).unwrap();
        assert!(view.copy.is_none());
        assert_ne!(view.notice, "copied");
        let ready = render_in(storage, &dir, query, view.rows[0].action.as_deref()).unwrap();
        assert_eq!(ready.copy.as_deref(), Some(expected));
    }
    for query in ["a", "SKIP!", "money invalid", "long string"] {
        assert!(render_in(storage, &dir, query, None).is_err());
    }
}

fn verify_events(storage: &Path, root: &Path) {
    let source = root.join("events");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("plugin.json"),
        r#"{"preload":"main.js","features":[
            {"code":"alsoDemo","cmds":[{"type":"regex","label":"demo","match":"/^x$/"}]},
            {"code":"test","cmds":["demo"]}
        ]}"#,
    )
    .unwrap();
    fs::write(source.join("main.js"),r#"
        const before=utools.dbStorage.getItem('word') || 'empty';
        utools.onPluginEnter(({code,type,payload})=>{
            if ([typeof require,typeof module,typeof process,typeof fetch,typeof document].some(v=>v!=='undefined')) throw Error('unexpected API');
            if (payload==='read') return before;
            if (payload==='formats') return [(12345).toLocaleString('zh-CN'), (-1234567).toLocaleString('de')].join('/');
            utools.copyText(code+':'+type+':'+payload);
            utools.dbStorage.setItem('word',payload);
        });"#).unwrap();
    let dir = preview(&source)
        .unwrap()
        .install(&root.join("local"))
        .unwrap();
    let run = |input: &str, action| render_in(storage, &dir, input, action).unwrap();
    assert_eq!(
        discover(&root.join("local"))
            .iter()
            .find(|p| p.dir == dir)
            .unwrap()
            .commands,
        ["demo"]
    );
    assert_eq!(run("demo formats", None).text, "12,345/-1.234.567");
    let input = "demo 输入😸";
    let home = run(input, None);
    assert!(home.copy.is_none());
    assert_eq!(run("read", None).text, "empty");
    let copy = home.rows.iter().find(|r| r.title == "准备复制").unwrap();
    assert_eq!(
        run(input, copy.action.as_deref()).copy.as_deref(),
        Some("test:text:输入😸")
    );
    assert_eq!(run("read", None).text, "empty");
    let save = home
        .rows
        .iter()
        .find(|r| r.title == "保存插件数据")
        .unwrap();
    let _ = run(input, save.action.as_deref());
    assert_eq!(run("read", None).text, "输入😸");
}
