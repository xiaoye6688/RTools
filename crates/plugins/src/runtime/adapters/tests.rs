//! 经真实脚本入口解析和重放小型测试插件。仅使用临时目录，不调用桌面和剪贴板。
use crate::{
    package, runtime,
    session::{Replay, Reply},
};
use std::fs;

fn run(
    script: &str,
    input: &str,
    initial: &str,
    history: &[(usize, Option<&str>)],
) -> Result<Reply, String> {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("plugin.json"),
        r#"{"preload":"main.js","features":[{"code":"one","cmds":["test"]}]}"#,
    )
    .unwrap();
    fs::write(dir.path().join("main.js"), script).unwrap();
    let bundle = package::load(dir.path())?;
    let replay = Replay {
        plugin_id: bundle.id.clone(),
        script_version: None,
        query: input.into(),
        language: "zh-CN".into(),
        initial: initial.into(),
        steps: history
            .iter()
            .map(|(row, value)| (*row, value.map(String::from)))
            .collect(),
        clock: 42,
        random: vec![],
        network: Default::default(),
    };
    runtime::run(bundle, &replay, None)
}

#[test]
fn ready_resolves_before_enter_and_respects_platform_and_utf8() {
    let script = r#"
        let ready = false;
        utools.onPluginReady(async () => {
            await new Promise(resolve => setTimeout(resolve, 0));
            ready = true;
        });
        utools.onPluginEnter(({payload}) => {
            const bytes = new TextEncoder().encode("?" + payload);
            const value = new TextDecoder().decode(bytes.subarray(1));
            return [ready, utools.isMacOS(), utools.isMacOs(), utools.isWindows(),
                utools.isLinux(), value].join("/");
        });"#;
    let reply = run(script, "test 文字😸", "[]", &[]).unwrap();
    let mac = cfg!(target_os = "macos");
    assert_eq!(
        reply.view.text,
        format!(
            "true/{mac}/{mac}/{}/{}/文字😸",
            cfg!(windows),
            cfg!(target_os = "linux")
        )
    );
}

#[test]
fn list_can_seed_then_replace_the_query_and_copy_only_after_selection() {
    let script = r#"
        window.exports = { one: { mode: "list", args: {
            enter(action) {
                const skipped = setTimeout(() => { throw Error("cancelled") }, 0);
                clearTimeout(skipped);
                setTimeout(v => utools.setSubInputValue(v), 0, "21");
            },
            search(action, word, update) {
                console.log(word);
                update([{title: Number(word) * 2}, {title: word}]);
            },
            select(action, item) {
                if (item.title === 42) utools.setSubInputValue(item.title);
                else { utools.copyText(item.title); utools.hideMainWindow(); utools.outPlugin(); }
            }
        } } };"#;
    let show = |steps: &[(usize, Option<&str>)]| run(script, "test 3", "[]", steps).unwrap().view;
    let first = show(&[]);
    assert_eq!(first.rows[0].title, "42");
    assert!(first.rows[2].editable);
    assert_eq!(first.rows[2].value, "21");
    let next = show(&[(0, None)]);
    assert_eq!(next.rows[2].value, "42");
    assert!(next.copy.is_none());
    let edited = show(&[(0, None), (2, Some("34"))]);
    assert_eq!(edited.rows[0].title, "68");
    let selected = show(&[(0, None), (2, Some("34")), (0, None)]);
    assert_eq!(selected.copy.as_deref(), Some("68"));
}

#[test]
fn custom_input_changes_are_replayed_and_can_remove_the_field() {
    let script = r#"
        utools.onPluginEnter(() => {
            utools.setSubInput(async ({text}) => {
                if (text === "finish") utools.removeSubInput();
                return text.toUpperCase();
            }, "Filter");
            utools.setSubInputValue("start");
        });"#;
    let first = run(script, "test", "[]", &[]).unwrap().view;
    assert!(first.rows[0].editable);
    assert_eq!(first.rows[0].value, "start");
    let done = run(script, "test", "[]", &[(0, Some("finish"))])
        .unwrap()
        .view;
    assert_eq!(done.text, "FINISH");
    assert!(done.rows.is_empty());
}

#[test]
fn documents_roundtrip_after_save_independently_of_legacy_storage() {
    let script = r#"
        const {db, dbStorage} = utools;
        const prior = db.get("a/1");
        utools.onPluginEnter(async ({payload}) => {
            if (payload === "read") {
                const doc = await db.promises.get("a/1");
                const value = doc.data;
                doc.data = "modified";
                return [value, db.get("a/1").data, dbStorage.getItem("a/1"),
                    dbStorage.getItem("\0rtools.utools.db"), db.allDocs("a/").length,
                    db.allDocs(["a/1","missing"]).length].join("/");
            }
            if (prior) throw Error("unexpected existing document");
            const created = await db.promises.bulkDocs([{_id:"a/1", data:"old"}, {_id:"b"}]);
            const result = db.put({_id:"a/1", data:"new", _rev:created[0].rev});
            const stale = db.put({_id:"a/1", _rev:created[0].rev});
            const conflict = db.remove({_id:"a/1", _rev:created[0].rev});
            const removed = await db.promises.remove("b");
            return [result.ok, stale.name, conflict.error, removed.ok, db.allDocs().length].join("/");
        });"#;
    let legacy = r#"[["a/1","legacy"],["\u0000rtools.utools.db","special"]]"#;
    let preview = run(script, "write", legacy, &[]).unwrap();
    assert!(preview.storage.is_none());
    assert_eq!(preview.view.text, "true/conflict/true/true/1");
    let saved = run(script, "write", legacy, &[(0, None)])
        .unwrap()
        .storage
        .unwrap();
    let read = run(script, "read", &saved, &[]).unwrap();
    assert_eq!(read.view.text, "new/new/legacy/special/1/1");
    assert!(read.storage.is_none());
}

#[test]
fn user_action_saves_only_the_current_batch_and_rejects_stale_revisions() {
    let script = r#"
        const {db, dbStorage} = utools;
        window.exports = { one: { mode: "list", args: {
            enter(action, list) { list(["add", "remove"]) },
            async select(action, item) {
                if (item === "add") {
                    dbStorage.setItem("item", 1);
                    return String(db.put({_id:"item", data:[1]}).ok);
                }
                dbStorage.clear();
                const prev = await db.promises.get("item");
                const deleted = db.bulkDocs([{...prev, _deleted:true}])[0];
                const next = db.put({_id:"item", data:[2]});
                return [deleted.ok, next.ok, db.put(prev).name, db.get("item").data].join("/");
            }
        } } };"#;
    let first = run(script, "test", "[]", &[(0, None)]).unwrap();
    assert!(first.storage.is_some());
    let last = run(script, "test", "[]", &[(0, None), (1, None)]).unwrap();
    assert_eq!(last.view.text, "true/true/conflict/2");
    assert!(last.storage.is_some());
}

#[test]
fn documents_and_keys_share_entry_limits_without_replacing_previous_values() {
    let mut keys = Vec::new();
    for id in 0..255 {
        keys.push((id.to_string(), id));
    }
    let initial = serde_json::to_string(&keys).unwrap();
    let script = r#"
        const {db, dbStorage} = utools;
        utools.onPluginEnter(() => {
            const tooLong = db.put({_id:"中".repeat(86)});
            const ok = db.put({_id:"last"});
            const over = db.put({_id:"extra"});
            let blocked = false;
            try { dbStorage.setItem("extra", true) } catch { blocked = true }
            dbStorage.setItem("1", 7);
            return [tooLong.error, ok.ok, over.error, blocked, dbStorage.getItem("1"),
                db.get("extra"), dbStorage.getItem("extra")].join("/");
        });"#;
    let reply = run(script, "test", &initial, &[(0, None)]).unwrap();
    assert_eq!(reply.view.text, "true/true/true/true/7//");
    let saved: Vec<(String, serde_json::Value)> =
        serde_json::from_str(&reply.storage.unwrap()).unwrap();
    assert_eq!(saved.len(), 256);
    assert_eq!(saved[254].1, 254);
}

#[test]
fn delayed_or_string_timers_and_async_errors_fail_closed() {
    for timer in [
        "setTimeout(() => {},1000)",
        "setTimeout('utools.copyText(1)',0)",
        "setTimeout(async () => { throw Error('bad') },0)",
        "for(let n=0; n<129; ++n) setTimeout(() => {},0)",
    ] {
        let script = format!("utools.onPluginEnter(() => {{ {timer}; return 'ok' }});");
        assert!(run(&script, "test", "[]", &[]).is_err());
    }
}
