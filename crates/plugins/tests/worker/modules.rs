//! 用合成模块检查真实工作进程的加载顺序、重放及系统权限隔离。
use super::*;
use rtools_plugins::utools::preview;

pub(super) fn verify() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("project");
    let data = tmp.path().join("profile");
    fs::create_dir_all(project.join("lib")).unwrap();
    fs::create_dir_all(project.join("node_modules/demo/dist")).unwrap();
    fs::write(
        project.join("plugin.json"),
        r#"{"name":"modules","preload":"main.js","features":[{"code":"demo","cmds":["test"]}]}"#,
    )
    .unwrap();
    fs::write(
        project.join("main.js"),
        r#"
        const { clipboard } = require('electron');
        const path = require("node:path/posix");
        const param = require("querystring");
        const { Buffer } = require('node:buffer');
        module.exports = {demo: {mode: "none", args: {enter({ payload }) {
            const Calc = require("./lib/calc");
            if (Calc !== require("./lib/calc.js")) throw Error("cache");
            const title = Buffer.from(Buffer.from(payload).toString("base64"), "base64").toString();
            const file = path.join(__dirname, "abc", "../test.txt");
            const value = param.parse("n=2&n=3").n;
            clipboard.writeText([title, file, new Calc().sum(value), require('demo')].join(" "));
        }}}};
    "#,
    )
    .unwrap();
    fs::write(
        project.join("lib/calc.js"),
        r#"
        // 非严格动态函数里的 class 在某些引擎版本中曾导致工作进程异常。
        const initial = require('../seed.json');
        exports.ready = true;
        const add = require("./add");
        class Calculator {
            sum(numbers) { return numbers.reduce(add, initial.value); }
        }
        module.exports = Calculator;
    "#,
    )
    .unwrap();
    fs::write(
        project.join("lib/add.cjs"),
        r#"
        if (!require('./calc').ready) throw Error('cycle');
        module.exports = (a, b) => a + Number(b);
    "#,
    )
    .unwrap();
    fs::write(project.join("seed.json"), r#"{"value":4}"#).unwrap();
    fs::write(
        project.join("node_modules/demo/package.json"),
        r#"{"main":"dist/main"}"#,
    )
    .unwrap();
    fs::write(
        project.join("node_modules/demo/dist/main.js"),
        "module.exports = 'done'",
    )
    .unwrap();
    let snapshot = preview(&project).unwrap();
    fs::write(project.join("seed.json"), "{}").unwrap();
    let dir = snapshot.install(&tmp.path().join("plugins")).unwrap();
    let query = "test 你好 🌍";
    let run = |action| render_in(&data, &dir, query, action);
    let view = run(None).unwrap();
    assert!(view.copy.is_none());
    let token = view.rows[0].action.as_deref().unwrap();
    assert_eq!(
        run(Some(token)).unwrap().copy.as_deref(),
        Some("你好 🌍 /test.txt 9 done")
    );
    fs::write(dir.join("seed.json"), r#"{"value":6}"#).unwrap();
    assert!(run(Some(token)).is_err());
    fs::write(dir.join("main.js"), r#"
        const { clipboard } = require("electron");
        utools.onPluginEnter(() => {
            if (Object.hasOwn(process, "env") || clipboard.readText || typeof fetch !== "undefined") throw Error("privilege");
            const load = require;
            try { load('node:fs'); } catch { return utools.copyText('blocked'); }
            throw Error("dynamic access");
        });
    "#).unwrap();
    assert_eq!(run(None).unwrap().rows[0].subtitle, "blocked");
}
