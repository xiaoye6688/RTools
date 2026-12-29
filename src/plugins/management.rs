//! 管理操作和结果回写。安装、升级和卸载在后台校验来源和文件。

use super::{
    Msg, Page, Panel, Plugin,
    catalog::{State, discover, recover, root},
};
use crate::task::blocking;
use iced::Task;
use rtools_i18n::{tr, trf};
use rtools_market::{UpdateMode, managed};
use std::path::PathBuf;

impl Panel {
    pub(super) fn refresh(&mut self) -> Task<Msg> {
        self.message = None;
        match self.page {
            Page::Local if !self.busy() && self.removing.is_none() => {
                self.refreshing = true;
                blocking(
                    || {
                        recover()?;
                        Ok(discover())
                    },
                    Msg::Discovered,
                )
            }
            Page::Market if !self.listing => {
                self.listing = true;
                blocking(rtools_market::browse, Msg::Listed)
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
        let previous = self.local_plugin(&item).and_then(|p| p.receipt.clone());
        self.installing = Some(item.id.clone());
        self.message = None;
        blocking(
            move || {
                let base = root(item.runtime);
                let dir = if let Some(old) = &previous {
                    rtools_market::update(&item, &base, old, UpdateMode::Confirmed)?
                } else {
                    rtools_market::install(&item, &base)?
                };
                let plugins = discover();
                let message = if plugins.iter().any(|p| {
                    p.runtime == item.runtime
                        && p.dir.file_name() == dir.file_name()
                        && p.state != State::Invalid
                }) {
                    if previous.is_some() {
                        trf!("已更新 {} v{}。", item.name, item.version)
                    } else {
                        trf!("已安装 {} v{}。", item.name, item.version)
                    }
                } else {
                    trf!("已保存 {}，但当前无法加载此插件。", item.name)
                };
                Ok((plugins, message))
            },
            Msg::InstalledResult,
        )
    }

    pub(super) fn finish_install(&mut self, result: Result<(Vec<Plugin>, String), String>) {
        self.installing = None;
        self.message = Some(match result {
            Ok((plugins, message)) => {
                self.local = plugins;
                self.report = None;
                message
            }
            Err(e) => trf!("安装或更新失败 · {}", e),
        });
    }

    pub(super) fn remove(&mut self, dir: PathBuf) {
        if matches!(self.page, Page::Local)
            && !self.busy()
            && self
                .local
                .iter()
                .any(|p| p.dir == dir && p.receipt.is_some())
        {
            self.message = None;
            self.removing = Some(dir);
        }
    }

    pub(super) fn uninstall_confirmed(&mut self) -> Task<Msg> {
        if !matches!(self.page, Page::Local) || self.busy() {
            return Task::none();
        }
        let Some(dir) = self.removing.take() else {
            return Task::none();
        };
        let Some(plugin) = self.local.iter().find(|p| p.dir == dir) else {
            return Task::none();
        };
        let Some(receipt) = plugin.receipt.clone() else {
            return Task::none();
        };
        let target = plugin.item.target.clone();
        self.refreshing = true;
        blocking(
            move || {
                managed::uninstall(&dir, &receipt)?;
                Ok((discover(), target))
            },
            Msg::Removed,
        )
    }

    pub(super) fn finish_remove(&mut self, result: Result<(Vec<Plugin>, String), String>) {
        self.refreshing = false;
        self.message = Some(match result {
            Ok((plugins, _)) => {
                self.local = plugins;
                self.report = None;
                tr("已卸载，插件数据已保留。").to_owned()
            }
            Err(e) => trf!("卸载失败 · {}", e),
        });
    }

    pub(super) fn toggle(&mut self, dir: PathBuf) -> Task<Msg> {
        if self.busy()
            || self.removing.is_some()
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
                            Some(State::Disabled) => {
                                tr("已停用，插件和数据已保留，可随时重新启用。")
                            }
                            Some(State::Enabled) => tr("已重新启用，现在可从启动器打开。"),
                            _ => tr("插件目录已变化，请刷新"),
                        }
                        .into(),
                    );
                }
            }
            Err(e) => self.message = Some(e),
        }
    }
}
