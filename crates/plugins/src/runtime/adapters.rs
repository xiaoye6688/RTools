//! 两个受信任的适配器各自持有模块私有文案，避免向插件增加全局方法。
//! 仅将宿主提供的字符串序列化成 JSON，插件内容不参与源码拼接。

use super::parse;
use boa_engine::{Context, Module, module::MapModuleLoader};
use rtools_i18n::tr;
use serde_json::json;

pub(super) fn compat(cx: &mut Context) -> Result<Module, String> {
    let labels = json!({
        "unsupported": tr("兼容模式不开放此系统功能"),
        "networkDenied": tr("本次运行未授权网络请求"),
        "copyDenied": tr("兼容模式只允许用户主动复制文本"),
        "utf8Only": tr("只支持 UTF-8"),
        "stateChanged": tr("插件状态已变化，请重新运行"),
        "bytesOnly": tr("只支持 Uint8Array"),
        "unsupportedView": tr("此插件未返回受支持的声明式界面"),
        "selected": tr("已选"),
        "notSelected": tr("未选"),
        "filter": tr("筛选"),
        "moreActions": tr("更多操作"),
        "back": tr("返回上一级"),
        "missingExport": tr("插件缺少默认导出的声明式组件"),
        "actionChanged": tr("操作已变更，请重新运行插件"),
        "confirmAction": tr("确认操作"),
        "cancel": tr("取消"),
        "confirm": tr("确认"),
        "copyReady": tr("已生成文本，请手动复制"),
    });
    let source = format!("const ui = {labels};\n{}", include_str!("../compat.mjs"));
    parse("sdk.js", &source, cx)
}

pub(super) fn utools(cx: &mut Context, loader: &MapModuleLoader) -> Result<Module, String> {
    let database = parse("database.js", crate::utools::DATABASE_JS, cx)?;
    loader.insert("rtools-utools-db", database);
    let labels = json!({
        "os": std::env::consts::OS,
        "utf8Only": tr("只支持 UTF-8"),
        "systemDenied": tr("兼容模式不开放此系统功能"),
        "randomLimit": tr("插件随机数调用次数超限"),
        "invalidData": tr("插件数据必须可转换为 JSON"),
        "missingCallback": tr("插件进入事件缺少回调函数"),
        "invalidList": tr("插件列表必须是数组"),
        "missingHandler": tr("插件缺少相应的文本处理函数"),
        "unsupported": tr("插件执行出错或使用了不支持的接口：{}"),
        "missingFeature": tr("没有找到对应的 window.exports 功能或 onPluginEnter 回调"),
        "invalidTemplate": tr("仅支持 uTools 的 none 和 list 文本模板"),
        "missingListHandler": tr("列表模板缺少 enter 或 search 回调"),
        "search": tr("搜索列表"),
        "noCommands": tr("插件没有可用的文本指令"),
        "noMatch": tr("输入与插件的匹配规则不符，请检查文字内容和长度。"),
        "chooseFeature": tr("选择插件功能"),
        "saved": tr("已保存插件数据"),
        "untitled": tr("未命名项目"),
        "copy": tr("准备复制"),
        "save": tr("保存插件数据"),
        "saveHint": tr("保存到此插件的本地存储"),
        "actionChanged": tr("插件操作已变化，请重新运行"),
        "copyReady": tr("已生成文本，请手动复制"),
        "copyDenied": tr("此插件未获复制权限"),
        "noResult": tr("插件未返回文本或列表"),
    });
    let source = format!("const ui = {labels};\n{}", include_str!("../utools.mjs"));
    parse("utools.js", &source, cx)
}

#[cfg(test)]
mod tests;
