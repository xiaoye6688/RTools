//! 用户选择或拖入文件后只读取静态资源。确认时仅复制预览快照，运行仍需单独操作。
pub(super) mod web;
use super::{
    Msg, Page, Panel, Plugin, Runtime,
    catalog::{discover, root},
};
use crate::task::blocking;
use iced::Task;
use rtools_i18n::{tr, trf};
use rtools_plugins::utools::{self, Feature};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug)]
pub(crate) enum Import {
    Text(utools::Import),
    Web(web::WebImport),
}

impl Import {
    pub(super) fn preview(path: &Path) -> Result<Self, String> {
        if !path.is_absolute() {
            return Err(tr("请选择插件目录或完整的 plugin.json 文件路径。").into());
        }
        if !path.is_dir()
            && let Some(ext) = path.extension()
        {
            if ext.eq_ignore_ascii_case("upxs") {
                return Err(tr("不支持加密插件，请向作者获取公开的插件目录。").into());
            }
            if ext.eq_ignore_ascii_case("upx") || ext.eq_ignore_ascii_case("zip") {
                return match utools::preview_package(path)? {
                    utools::PackagePreview::Text(value) => Ok(Self::Text(value)),
                    utools::PackagePreview::Web(dir) => web::preview(dir.path()).map(Self::Web),
                };
            }
        }
        if utools::has_web_entry(path)? {
            web::preview(path).map(Self::Web)
        } else {
            utools::preview(path).map(Self::Text)
        }
    }

    pub(super) fn id(&self) -> &str {
        match self {
            Self::Text(p) => &p.id,
            Self::Web(p) => &p.id,
        }
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Self::Text(p) => &p.name,
            Self::Web(p) => &p.name,
        }
    }

    pub(super) fn features(&self) -> &[Feature] {
        match self {
            Self::Text(p) => &p.features,
            Self::Web(p) => &p.features,
        }
    }

    pub(super) fn install(&self, root: &Path) -> Result<PathBuf, String> {
        match self {
            Self::Text(p) => p.install(root),
            Self::Web(p) => p.install(root),
        }
    }
}

pub(super) enum Source {
    Picker,
    Dropped(PathBuf),
    Example,
}

impl Source {
    fn preview(self) -> Result<Option<Arc<Import>>, String> {
        let preview = match self {
            Self::Picker => {
                let Some(path) = rtools_utilities::choose_plugin_manifest()? else {
                    return Ok(None);
                };
                Import::preview(&path)?
            }
            Self::Dropped(path) => Import::preview(&path)?,
            Self::Example => {
                let dir = tempfile::tempdir().map_err(|_| tr("无法准备示例插件"))?;
                write_example(dir.path()).map_err(|_| tr("无法准备示例插件"))?;
                // 走正常预检，之后安装仅依赖快照，不再保留临时目录。
                Import::preview(dir.path())?
            }
        };
        Ok(Some(Arc::new(preview)))
    }
}

// 仅写入调用方创建的空临时目录。指南与离屏自检共用同一份离线示例。
pub(crate) fn write_example(dir: &Path) -> std::io::Result<()> {
    std::fs::write(
        dir.join("plugin.json"),
        include_str!("../../crates/plugins/examples/utools-text/plugin.json"),
    )?;
    std::fs::write(
        dir.join("preload.js"),
        include_str!("../../crates/plugins/examples/utools-text/preload.js"),
    )
}

impl Panel {
    pub(super) fn preview_import(&mut self, source: Source) -> Task<Msg> {
        if self.local_busy()
            || self.removing.is_some()
            || self.importing.is_some()
            || !matches!(self.page, Page::Local | Page::Market | Page::ImportGuide)
            || (matches!(source, Source::Example) && !matches!(self.page, Page::ImportGuide))
        {
            return Task::none();
        }
        self.message = None;
        self.previewing = true;
        let revision = self.runner.revision;
        blocking(
            move || source.preview(),
            move |result| Msg::Previewed(revision, result),
        )
    }

    pub(super) fn previewed(&mut self, revision: u64, result: Result<Option<Arc<Import>>, String>) {
        self.previewing = false;
        if self.runner.revision != revision
            || !matches!(self.page, Page::Local | Page::Market | Page::ImportGuide)
        {
            return;
        }
        match result {
            Err(error) => self.message = Some(trf!("无法导入 · {}", error)),
            Ok(None) => (),
            Ok(Some(preview)) => {
                let target = format!("plugin:{}", preview.id());
                if self.local.iter().any(|p| p.item.target == target) {
                    self.message =
                        Some(trf!("{} 已在插件列表中，未覆盖已有文件。", preview.name()));
                    return;
                }
                self.filter.clear();
                self.importing = Some(preview);
                self.page = Page::Local;
            }
        }
    }

    pub(super) fn install_import(&mut self) -> Task<Msg> {
        if self.local_busy() || !matches!(self.page, Page::Local) {
            return Task::none();
        }
        let Some(preview) = self.importing.take() else {
            return Task::none();
        };
        self.installing = Some(preview.id().to_owned());
        self.message = Some(tr("正在导入插件…").into());
        blocking(
            move || {
                let dir = preview.install(&root(Runtime::Js))?;
                let plugins = discover();
                let target = format!("plugin:{}", preview.id());
                let message = if plugins
                    .iter()
                    .any(|p| p.dir == dir && p.state.available() && p.item.target == target)
                {
                    trf!("已导入「{}」，打开后可输入命令。", preview.name())
                } else {
                    tr("已保存插件文件，但未能加入列表，请检查目录后刷新。").into()
                };
                Ok((plugins, message))
            },
            Msg::Imported,
        )
    }

    pub(super) fn finish_import(&mut self, result: Result<(Vec<Plugin>, String), String>) {
        self.installing = None;
        self.message = Some(match result {
            Ok((local, message)) => {
                self.local = local;
                message
            }
            Err(e) => trf!("导入失败 · {}", e),
        });
    }
}

#[cfg(test)]
mod samples;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_example_uses_normal_confirmation_and_an_independent_snapshot() {
        let mut panel = Panel::with_plugins(vec![]);
        let _ = panel.update(Msg::ImportGuide);
        assert!(matches!(panel.page, Page::ImportGuide));
        let _ = panel.view();
        let _ = panel.update(Msg::PreviewExample);
        assert!(panel.previewing && panel.installing.is_none());
        let preview = Source::Example.preview().unwrap().unwrap();
        assert_eq!(preview.name(), "文本小助手");
        assert!(
            preview
                .features()
                .iter()
                .any(|feature| feature.cmds.iter().any(|cmd| cmd == "convert"))
        );
        let _ = panel.update(Msg::Previewed(
            panel.runner.revision,
            Ok(Some(preview.clone())),
        ));
        assert!(matches!(panel.page, Page::Local));
        assert!(panel.importing.is_some() && panel.local.is_empty());
        let _ = panel.update(Msg::CancelImport);
        assert!(panel.importing.is_none() && panel.installing.is_none());

        // 预览临时目录已释放，仍可仅靠快照安装到隔离目录。
        let sandbox = tempfile::tempdir().unwrap();
        let root = sandbox.path().join("plugins");
        let target = preview.install(&root).unwrap();
        assert!(target.join("plugin.json").is_file());
        panel.local = super::super::catalog::discover_in(&root, &sandbox.path().join("wasm"));
        let _ = panel.update(Msg::Filter("convert".into()));
        let _ = panel.update(Msg::ImportGuide);
        let _ = panel.update(Msg::PreviewExample);
        let _ = panel.update(Msg::Previewed(panel.runner.revision, Ok(Some(preview))));
        assert!(panel.message.is_some() && panel.importing.is_none());
        let _ = panel.update(Msg::Back);
        assert!(matches!(panel.page, Page::Local));
        assert_eq!(panel.filter, "convert");
    }

    #[test]
    fn leaving_guide_ignores_inflight_example_preview() {
        let mut panel = Panel::with_plugins(vec![]);
        let _ = panel.update(Msg::ImportGuide);
        let _ = panel.update(Msg::PreviewExample);
        let revision = panel.runner.revision;
        let _ = panel.update(Msg::Back);
        let _ = panel.update(Msg::Previewed(revision, Source::Example.preview()));
        assert!(matches!(panel.page, Page::Local));
        assert!(!panel.previewing && panel.importing.is_none());
    }

    #[test]
    fn local_import_does_not_wait_for_market_listing() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/plugins/examples/utools-text");
        let preview = Arc::new(Import::preview(&dir).unwrap());
        let mut panel = Panel::with_plugins(vec![]);
        let _ = panel.update(Msg::Market);
        assert!(panel.listing && !panel.local_busy());
        let _ = panel.update(Msg::PreviewImport(dir));
        assert!(panel.previewing && panel.local_busy());
        let _ = panel.update(Msg::Previewed(
            panel.runner.revision,
            Ok(Some(preview.clone())),
        ));
        assert!(panel.importing.is_some() && !panel.local_busy());
        // 仅检查任务分发，不执行写入本机插件目录的任务。
        let _ = panel.update(Msg::ConfirmImport);
        assert_eq!(panel.installing.as_deref(), Some(preview.id()));
        let _ = panel.update(Msg::Listed(Err("超时".into())));
        assert!(panel.local_busy() && !panel.market_open());
        assert_eq!(panel.message.as_deref(), Some("正在导入插件…"));
    }

    #[test]
    fn cancelled_or_late_previews_cannot_install_or_change_the_page() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/plugins/examples/utools-text");
        let preview = Arc::new(Import::preview(&dir).unwrap());
        let mut panel = Panel::with_plugins(vec![]);
        let _ = panel.update(Msg::PreviewImport(dir.clone()));
        let revision = panel.runner.revision;
        let _ = panel.update(Msg::Market);
        let _ = panel.update(Msg::Previewed(revision, Ok(Some(preview.clone()))));
        assert!(panel.importing.is_none() && panel.market_open());
        let _ = panel.update(Msg::Listed(Ok((vec![], false))));
        let _ = panel.update(Msg::PreviewImport(dir));
        let _ = panel.update(Msg::Previewed(panel.runner.revision, Ok(Some(preview))));
        assert!(panel.importing.is_some() && !panel.market_open());
        let _ = panel.update(Msg::CancelImport);
        let _ = panel.update(Msg::ConfirmImport);
        assert!(panel.installing.is_none() && panel.local.is_empty());
    }
}
