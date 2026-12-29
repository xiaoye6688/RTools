//! 运行入口与能力校验。只有用户明确确认的本机程序才能接收私有目录的完整路径。
use super::{Output, Plugin, Runtime, capabilities::Grant, inputs, webview};
use rtools_i18n::{language, tr};
use rtools_plugins::{View, extension::Kind};
use std::sync::Arc;

impl Plugin {
    pub(super) fn label(&self) -> &'static str {
        match self.extension.kind {
            Kind::Js => self.runtime.label(),
            Kind::Webview => tr("自定义窗口"),
            Kind::Node => "Node.js",
            Kind::Typescript => "TypeScript",
            Kind::Rust => "Rust",
        }
    }

    pub(super) fn execute(&self, query: &str, action: Option<&str>) -> Result<Arc<Output>, String> {
        if self.extension.local_only() {
            return Err(tr("本地能力需要用户授权").into());
        }
        self.verify()?;
        let view = match self.runtime {
            Runtime::Js => rtools_plugins::render_localized(&self.dir, query, action, language())?,
            Runtime::Wasm => View {
                copy: Some(rtools_wasm::run_localized(&self.dir, query, language())?),
                ..View::default()
            },
        };
        Output::new(view)
    }

    pub(super) fn execute_with(
        &self,
        query: &str,
        action: Option<&str>,
        grant: Grant,
    ) -> Result<Arc<Output>, String> {
        let ext = &self.extension;
        if !ext.local_only() {
            return self.execute(query, action);
        }
        if (grant.capture && !ext.screenshot)
            || (!grant.files.is_empty()
                && (!ext.files || (!ext.file_types.is_empty() && !ext.matches_files(&grant.files))))
        {
            return Err(tr("当前插件没有申请这类输入").into());
        }
        self.verify()?;
        let language = language();
        // 重放时只使用首次授权时的输入副本，不再次读取文件、截图或运行本机程序。
        let mut input = if action.is_some() {
            if ext.kind != Kind::Js {
                return Err(tr("不支持重复执行本机操作").into());
            }
            serde_json::Value::Null
        } else {
            if !grant.confirming || grant.install.is_some() {
                return Err(tr("请先核对本次运行权限").into());
            }
            let mut input = if ext.file_paths && ext.kind.program().is_some() {
                inputs::with_paths(query, &grant.files, grant.capture)?
            } else {
                inputs::prepare(query, &grant.files, grant.capture)?
            };
            self.verify()?;
            input["language"] = language.into();
            input
        };
        let view = match ext.kind {
            Kind::Js => rtools_plugins::render_authorized_localized(
                &self.dir,
                query,
                action,
                &input,
                &ext.origins,
                language,
            )?,
            Kind::Webview => {
                let requested = webview::open(
                    &self.dir,
                    &ext.entry,
                    &self.item.name,
                    &input,
                    &ext.origins,
                    ext.size,
                )?;
                View {
                    notice: tr("插件窗口已关闭。").into(),
                    pin_requested: requested,
                    ..Default::default()
                }
            }
            kind => {
                let paths = rtools_plugins::tools::prepare(&self.dir)?;
                input["paths"] =
                    serde_json::to_value(paths).map_err(|_| tr("插件私有目录无法编码"))?;
                let output = rtools_plugins::program::run(&self.dir, &ext.entry, kind, &input)?;
                View {
                    copy: (!output.is_empty()).then_some(output),
                    ..Default::default()
                }
            }
        };
        Output::new(view)
    }
}
