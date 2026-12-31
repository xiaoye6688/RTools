mod adapters;

use crate::{
    Row, View, network,
    package::Bundle,
    session::{Grant, Replay, Reply},
};
use boa_engine::context::time::FixedClock;
use boa_engine::{
    Context, JsString, Module, Source, builtins::promise::PromiseState, js_string,
    module::MapModuleLoader, property::Attribute,
};
use rtools_i18n::{tr, trf};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, rc::Rc};

const MAX_ROWS: usize = 160;
const MAX_FIELD: usize = 32 * 1024;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Snapshot {
    title: String,
    text: String,
    rows: Vec<Item>,
    notice: String,
    copy: Option<String>,
    qr: Option<String>,
    storage: Option<String>,
    random: Vec<String>,
    pin_requested: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    title: String,
    subtitle: String,
    action: Option<usize>,
    editable: bool,
    value: String,
}

fn parse(name: &str, source: &str, cx: &mut Context) -> Result<Module, String> {
    Module::parse(
        Source::from_bytes(source).with_path(Path::new(name)),
        None,
        cx,
    )
    .map_err(|e| trf!("无法解析 {}：{}", name, e))
}

// 初始化模块先于用户脚本执行，保证顶层的 dbStorage 读取也能重放。
// 参数整体以 JSON 字面量编码，不把插件指令当成待执行的代码。
fn utools_driver(
    bundle: &Bundle,
    replay: &Replay,
    loader: &MapModuleLoader,
    cx: &mut Context,
) -> Result<String, String> {
    let adapter = adapters::utools(cx)?;
    loader.insert("rtools-utools", adapter);
    let state =
        serde_json::to_string(&(&replay.initial, &replay.random)).map_err(|e| e.to_string())?;
    let setup =
        format!("import {{initializeUtools}} from 'rtools-utools'; initializeUtools(...{state});");
    evaluate(&parse("setup.js", &setup, cx)?, cx)?;

    // uTools 的 preload 是经典脚本。仅在这个隔离上下文运行，保留脚本自己的
    // "use strict" 选择，且绝不把用户代码或查询拼到宿主模块中。
    let source = bundle
        .modules
        .get(&bundle.entry)
        .ok_or_else(|| tr("找不到插件入口脚本或脚本为空"))?;
    cx.eval(Source::from_bytes(source).with_path(Path::new(&bundle.entry)))
        .map_err(|e| trf!("插件执行失败：{}", e))?;
    let args = serde_json::to_string(&(
        &bundle.features,
        &replay.query,
        &replay.steps,
        bundle.clipboard,
    ))
    .map_err(|e| e.to_string())?;
    Ok(format!(
        "import {{renderUtools}} from 'rtools-utools'; export default JSON.stringify(await renderUtools(...{args}));"
    ))
}

fn evaluate(main: &Module, cx: &mut Context) -> Result<(), String> {
    let evaluated = main.load_link_evaluate(cx);
    cx.run_jobs().map_err(|e| e.to_string())?;
    match evaluated.state() {
        PromiseState::Pending => return Err(tr("插件仍在等待不受支持的异步操作").into()),
        PromiseState::Rejected(error) => {
            let reason = error
                .to_string(cx)
                .map(|s| s.to_std_string_escaped())
                .unwrap_or_else(|_| error.display().to_string());
            return Err(trf!("插件执行失败：{}", reason));
        }
        PromiseState::Fulfilled(_) => {}
    }
    Ok(())
}

fn snapshot(bundle: &Bundle, replay: &Replay, grant: Option<&Grant>) -> Result<Snapshot, String> {
    // MapModuleLoader only knows about the modules explicitly provided below.
    // Neither static nor dynamic imports fall back to the host filesystem.
    let loader = Rc::new(MapModuleLoader::new());
    let mut cx = Context::builder()
        .clock(Rc::new(FixedClock::from_millis(replay.clock)))
        .module_loader(loader.clone())
        .build()
        .map_err(|e| e.to_string())?;
    let limits = cx.runtime_limits_mut();
    limits.set_loop_iteration_limit(1_000_000);
    limits.set_recursion_limit(512);
    limits.set_stack_size_limit(128 * 1024);
    crate::data::install(&mut cx).map_err(|e| e.to_string())?;
    // 两种 JS 入口都可以在模块加载时创建翻译表。只读语言不依赖文件或网络权限。
    cx.register_global_property(
        js_string!("__rtoolsLanguage"),
        JsString::from(replay.language.as_str()),
        Attribute::empty(),
    )
    .map_err(|_| tr("加载插件语言失败"))?;
    if bundle.features.is_empty() {
        network::install(&mut cx, grant).map_err(|_| tr("加载插件输入失败"))?;
        let sdk = adapters::compat(&mut cx)?;
        for name in ["@rtools/declarative-ui", "react"] {
            loader.insert(name, sdk.clone());
        }
        for (name, source) in &bundle.modules {
            let path = format!("bundle/{name}");
            let module = parse(&path, source, &mut cx)?;
            loader.insert(path, module);
        }
    }
    // Only trusted glue is generated. Data is encoded as JSON, including any
    // control characters, quotes and backslashes in the search text.
    let entry =
        serde_json::to_string(&format!("bundle/{}", bundle.entry)).map_err(|e| e.to_string())?;
    let driver = if !bundle.features.is_empty() {
        utools_driver(bundle, replay, &loader, &mut cx)?
    } else {
        let parameters = serde_json::to_string(&(
            &replay.query,
            &replay.steps,
            bundle.clipboard,
            &replay.initial,
            &replay.random,
        ))
        .map_err(|e| e.to_string())?;
        format!(
            "import {{ renderPlugin }} from '@rtools/declarative-ui';\n\
         import * as plugin from {entry};\n\
         export default JSON.stringify(await renderPlugin(plugin.default, ...{parameters}));"
        )
    };
    let main = parse("driver.js", &driver, &mut cx)?;
    evaluate(&main, &mut cx)?;
    let result = main
        .get_value(js_string!("default"), &mut cx)
        .map_err(|e| e.to_string())?
        .as_string()
        .ok_or(tr("插件未返回视图"))?
        .to_std_string_escaped();
    if result.len() > 768 * 1024 {
        return Err(tr("插件返回内容过长").into());
    }
    serde_json::from_str(&result).map_err(|e| trf!("插件视图无效：{}", e))
}

pub(super) fn run(bundle: Bundle, replay: &Replay, grant: Option<&Grant>) -> Result<Reply, String> {
    if !bundle.features.is_empty() && grant.is_some() {
        return Err(tr("uTools 文本插件不支持此类授权").into());
    }
    let mut digest = Sha256::new()
        .chain_update(bundle.entry.as_bytes())
        .chain_update([u8::from(bundle.clipboard)]);
    // 变更命令、功能顺序或说明后，旧视图中的行操作不能沿用。
    let features = serde_json::to_vec(&bundle.features).map_err(|e| e.to_string())?;
    digest.update(features.len().to_le_bytes());
    digest.update(features);
    for (name, code) in &bundle.modules {
        digest.update(name.len().to_le_bytes());
        digest.update(name.as_bytes());
        digest.update(code.len().to_le_bytes());
        digest.update(code.as_bytes());
    }
    let script_version = format!("{:x}", digest.finalize());
    if bundle.id != replay.plugin_id
        || replay
            .script_version
            .as_ref()
            .is_some_and(|v| *v != script_version)
    {
        return Err(tr("插件文件已变化，请重新运行").into());
    }
    let (view, network) =
        network::with_client(grant, &replay.network, || snapshot(&bundle, replay, grant))?;
    let mut rows = Vec::new();
    for item in view.rows.into_iter().take(MAX_ROWS) {
        let action = item.action.filter(|i| *i < MAX_ROWS).map(|i| i.to_string());
        rows.push(Row {
            title: item.title,
            subtitle: item.subtitle,
            editable: item.editable && action.is_some() && item.value.len() <= MAX_FIELD,
            value: item.value,
            action,
        });
    }
    Ok(Reply {
        storage: view.storage,
        random: view.random,
        script_version,
        network,
        view: View {
            title: if view.title.is_empty() {
                bundle.name
            } else {
                view.title
            },
            rows,
            text: view.text,
            notice: view.notice,
            // Enforce permissions in Rust even if the plugin alters JS globals.
            copy: view
                .copy
                .filter(|_| bundle.clipboard && !replay.steps.is_empty()),
            image: view.qr.as_deref().and_then(crate::preview::rasterize),
            image_copy_allowed: bundle.clipboard,
            pin_requested: view.pin_requested && bundle.features.is_empty(),
        },
    })
}
