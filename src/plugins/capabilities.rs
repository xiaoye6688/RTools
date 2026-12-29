//! 显式授权只适用于当前插件和当前输入。选区、截图、目录和权限不会进入固定项。
use super::{Msg, Page, Panel, Runner, inputs};
use crate::task::blocking;
use iced::Task;
use rtools_i18n::{tr, trf};
use rtools_store::Item;
use std::path::PathBuf;

#[derive(Clone, Default)]
pub(super) struct Grant {
    pub(super) files: Vec<PathBuf>,
    pub(super) capture: bool,
    pub(super) confirming: bool,
    pub(super) install: Option<usize>,
}

#[derive(Clone)]
pub enum Access {
    ToggleMenu,
    Choose,
    Chosen(u64, Result<Vec<PathBuf>, String>),
    Clear,
    Capture,
    Cancel,
    Approve(u64),
    Folder(Directory),
    Install(usize),
    Done(u64, Result<String, String>),
    DismissPin,
}

#[derive(Clone, Copy)]
pub enum Directory {
    Tools,
    Data,
    Cache,
}

enum ToolAction {
    Open(Directory),
    Download(usize),
}

impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Access")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

impl Runner {
    pub(super) fn leave(&mut self) {
        self.reset(String::new());
        self.grant = Grant::default();
    }

    fn replace_files(&mut self, files: Vec<PathBuf>) {
        self.reset(self.input.clone());
        self.grant.files = files;
    }
}

impl Panel {
    pub(crate) fn text_entries(&self) -> Vec<Item> {
        self.local
            .iter()
            .filter(|p| p.state.available() && p.extension.file_types.is_empty())
            .map(|p| p.item.clone())
            .collect()
    }

    pub(crate) fn file_entries(&self, paths: &[PathBuf]) -> Vec<Item> {
        self.local
            .iter()
            .filter(|p| {
                p.state.available()
                    && self.can_open(p)
                    && self.file_menu.contains(&p.item.target)
                    && p.extension.matches_files(paths)
            })
            .map(|p| p.item.clone())
            .collect()
    }

    pub(crate) fn attach_files(&mut self, item: &Item, files: Vec<PathBuf>) {
        if self.active_item() == Some(item) && self.file_entries(&files).contains(item) {
            self.runner.leave();
            self.runner.grant.files = files;
        }
    }

    pub(crate) fn pin_requested(&self) -> bool {
        !self.runner.dismissed
            && self
                .runner
                .result
                .as_ref()
                .is_some_and(|v| v.view.pin_requested)
    }

    pub(crate) fn dismiss_pin() -> Msg {
        Msg::Access(Access::DismissPin)
    }

    fn files_chosen(&mut self, revision: u64, result: Result<Vec<PathBuf>, String>) {
        if self.runner.revision != revision {
            return;
        }
        self.runner.busy = false;
        let Page::Runner(plugin) = &self.page else {
            return;
        };
        match result {
            Ok(files) if files.is_empty() => {}
            Ok(files)
                if plugin.extension.files
                    && files.len() <= 64
                    && (plugin.extension.file_types.is_empty()
                        || plugin.extension.matches_files(&files)) =>
            {
                self.runner.replace_files(files);
            }
            Ok(_) => self.message = Some(tr("请选择该插件支持的文件，最多 64 个。").into()),
            Err(err) => self.message = Some(err),
        }
    }

    pub(super) fn access(&mut self, action: Access) -> Task<Msg> {
        let Page::Runner(plugin) = &self.page else {
            return Task::none();
        };
        if let Access::Chosen(rev, files) = action {
            self.files_chosen(rev, files);
            return Task::none();
        }
        if let Access::Done(rev, result) = action {
            if self.runner.revision == rev {
                self.runner.busy = false;
                self.message = Some(result.unwrap_or_else(|e| e));
            }
            return Task::none();
        }
        if self.runner.busy {
            return Task::none();
        }
        let profile = &plugin.extension;
        self.message = None;
        let runner = &mut self.runner;
        if runner.grant.confirming {
            match action {
                Access::Approve(rev) if rev == runner.revision => {
                    if let Some(idx) = runner.grant.install {
                        return self.tool_action(ToolAction::Download(idx));
                    }
                    return self.run(None, Some(rev));
                }
                Access::Cancel => {
                    runner.grant.confirming = false;
                    runner.grant.install = None;
                    runner.grant.capture = false;
                    runner.revision += 1;
                }
                _ => {}
            }
            return Task::none();
        }
        match action {
            Access::ToggleMenu if !profile.file_types.is_empty() => {
                let id = &plugin.item.target;
                if self.file_menu.contains(id) {
                    self.file_menu.retain(|t| t != id);
                } else {
                    self.file_menu.push(id.clone());
                }
            }
            Access::Choose if profile.files => {
                let extensions = profile.file_types.clone();
                runner.busy = true;
                runner.revision += 1;
                let rev = runner.revision;
                return blocking(
                    move || inputs::choose(&extensions),
                    move |r| Msg::Access(Access::Chosen(rev, r)),
                );
            }
            Access::Capture if profile.screenshot => {
                runner.reset(runner.input.clone());
                runner.grant.capture = !runner.grant.capture;
            }
            Access::Clear => runner.replace_files(Vec::new()),
            Access::Folder(which) if profile.kind.program().is_some() => {
                return self.tool_action(ToolAction::Open(which));
            }
            Access::Install(idx) if idx < profile.tools.len() => {
                runner.revision += 1;
                runner.grant.install = Some(idx);
                runner.grant.confirming = true;
            }
            Access::DismissPin => runner.dismissed = true,
            _ => {}
        }
        Task::none()
    }

    fn tool_action(&mut self, action: ToolAction) -> Task<Msg> {
        let Page::Runner(plugin) = &self.page else {
            return Task::none();
        };
        let plugin = plugin.clone();
        self.runner.grant.confirming = false;
        self.runner.grant.install = None;
        self.runner.busy = true;
        self.runner.revision += 1;
        self.message = Some(match action {
            ToolAction::Download(_) => tr("正在下载并校验，完成前不会运行工具。").into(),
            ToolAction::Open(_) => tr("正在打开插件目录…").into(),
        });
        let rev = self.runner.revision;
        blocking(
            move || {
                plugin.verify()?;
                match action {
                    ToolAction::Download(index) => {
                        let dep = plugin
                            .extension
                            .tools
                            .get(index)
                            .ok_or_else(|| tr("工具清单已变更"))?;
                        dep.install(&plugin.dir)?;
                        Ok(trf!("已校验并安装 {}，未执行。", dep.name))
                    }
                    ToolAction::Open(which) => {
                        let paths = rtools_plugins::tools::prepare(&plugin.dir)?;
                        let path = match which {
                            Directory::Tools => paths.tools,
                            Directory::Data => paths.data,
                            Directory::Cache => paths.cache,
                        };
                        rtools_catalog::open(&path.to_string_lossy())?;
                        Ok(tr("已打开当前插件的专属目录。").into())
                    }
                }
            },
            move |r| Msg::Access(Access::Done(rev, r)),
        )
    }
}

#[cfg(test)]
mod tests;
