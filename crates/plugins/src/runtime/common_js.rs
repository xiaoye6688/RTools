//! 只有明确使用 CommonJS 的文本插件才加载适配器，普通脚本保留原有全局环境。
use crate::package::Bundle;
use boa_engine::{Context, JsNativeError, JsResult, JsString, JsValue, Source, object::JsObject};
use rtools_i18n::tr;
use std::path::Path;

pub(super) fn run(bundle: &Bundle, source: &str, cx: &mut Context) -> JsResult<()> {
    let finish = if bundle.imports.is_empty() {
        None
    } else {
        Some(initialize(bundle, cx)?)
    };
    cx.eval(Source::from_bytes(source).with_path(Path::new(&bundle.entry)))?;
    if let Some(finish) = finish {
        finish.call(&JsValue::undefined(), &[], cx)?;
    }
    Ok(())
}

fn initialize(bundle: &Bundle, cx: &mut Context) -> JsResult<JsObject> {
    let platform = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    };
    // 以数据参数传入依赖图，绝不将插件源码或文件名拼入宿主程序。
    let args = serde_json::to_string(&(
        &bundle.entry,
        &bundle.modules,
        &bundle.imports,
        platform,
        arch,
        tr("兼容模式不开放此系统功能"),
    ))
    .map_err(|e| JsNativeError::typ().with_message(e.to_string()))?;
    let invalid = || JsNativeError::typ().with_message(tr("插件使用了不支持的系统接口或模块语法"));
    let init = cx.eval(Source::from_bytes(include_str!("common_js.js")))?;
    let done = init.as_callable().ok_or_else(invalid)?.call(
        &JsValue::undefined(),
        &[JsString::from(args.as_str()).into()],
        cx,
    )?;
    Ok(done.as_callable().ok_or_else(invalid)?)
}
