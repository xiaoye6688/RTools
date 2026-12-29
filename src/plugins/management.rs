//! 管理操作和结果回写。只有显式安装、启停消息会更改本地目录。

use super::{
    Msg, Page, Panel, Plugin, Runtime,
    catalog::{State, discover, register},
};
use crate::task::blocking;
use iced::Task;
use std::path::PathBuf;

impl Panel {
    pub(super) fn refresh(&mut self) -> Task<Msg> {
        self.message = None;
        match self.page {
            Page::Local if !self.refreshing && self.installing.is_none() => {
                self.refreshing = true;
                blocking(|| Ok(discover()), Msg::Discovered)
            }
            Page::Market if !self.listing => {
                self.listing = true;
                blocking(rtools_market::list, Msg::Listed)
            }
            _ => Task::none(),
        }
    }

    pub(super) fn install(&mut self) -> Task<Msg> {
        let Page::Details(index) = self.page else {
            return Task::none();
        };
        let Some(item) = self.listing(index).filter(|i| self.can_install(i)).cloned() else {
            return Task::none();
        };
        self.installing = Some(item.id.clone());
        self.message = None;
        blocking(
            move || {
                let dir = rtools_market::install(&item, &Runtime::Js.root())?;
                let warning = register(&dir).err();
                Ok((discover(), warning))
            },
            Msg::InstalledResult,
        )
    }

    pub(super) fn finish_install(&mut self, result: Result<(Vec<Plugin>, Option<String>), String>) {
        let id = self.installing.take().unwrap_or_default();
        self.message = Some(match result {
            Ok((plugins, warning)) => {
                self.local = plugins;
                if let Some(warning) = warning {
                    format!("已安装 {id}，但{warning}，请手动管理。")
                } else if self.installed(&id) {
                    format!("已安装 {id}，可在「我的插件」或启动器中打开。")
                } else {
                    format!("已保存 {id}，当前兼容模式无法加载此插件。")
                }
            }
            Err(e) => format!("安装失败 · {e}"),
        });
    }

    pub(super) fn toggle(&mut self, dir: PathBuf) -> Task<Msg> {
        if self.refreshing
            || self.installing.is_some()
            || self.runner.busy
            || !matches!(self.page, Page::Local | Page::Details(_))
        {
            return Task::none();
        }
        let Some(plugin) = self
            .local
            .iter()
            .find(|p| p.dir == dir && p.state.manageable())
            .cloned()
        else {
            return Task::none();
        };
        self.toggling = Some(dir);
        self.refreshing = true;
        self.message = None;
        blocking(
            move || {
                plugin.toggle()?;
                Ok(discover())
            },
            Msg::Discovered,
        )
    }

    pub(super) fn apply_catalog(&mut self, result: Result<Vec<Plugin>, String>) {
        self.refreshing = false;
        let changed = self.toggling.take();
        match result {
            Ok(plugins) => {
                self.local = plugins;
                if let Some(dir) = changed {
                    self.message = Some(
                        match self.local.iter().find(|p| p.dir == dir).map(|p| p.state) {
                            Some(State::Disabled) => "已停用，插件和数据已保留，可随时重新启用。",
                            Some(State::Enabled) => "已重新启用，现在可从启动器打开。",
                            _ => "插件目录已变化，请刷新。",
                        }
                        .into(),
                    );
                }
            }
            Err(e) => self.message = Some(e),
        }
    }
}
