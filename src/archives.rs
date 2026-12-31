//! Local ZIP jobs. Collect explicit inputs only. No filesystem writes occur
//! until confirmation, and blocking work stays off the window thread.

mod draft;
mod job;
#[cfg(test)]
mod tests;
mod view;

use crate::task::blocking;
use draft::Draft;
use iced::{Task, widget::operation};
use job::{Job, run_job};
use rtools_i18n::{tr, trf};
use std::path::{Path, PathBuf};

const SOURCE: &str = "archive-source";
const MAX_INPUTS: usize = 128;

#[derive(Default)]
pub struct Panel {
    unpack: bool,
    form: Draft,
    other: Draft,
    replacement: Option<Selection>,
    confirming: bool,
    running: Option<Job>,
}

pub(crate) struct Selection {
    unpack: bool,
    draft: Draft,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Mode(bool),
    Source(String),
    Add,
    Remove(usize),
    Clear,
    Output(String),
    ResetOutput,
    Transfer,
    ReplaceDraft,
    Review,
    Cancel,
    Confirm,
    Finished(Result<String, String>),
    Reveal,
}

impl Panel {
    pub(crate) fn back_action(&self) -> Option<Msg> {
        // 只收起确认，运行中的任务只能通过明确的取消按钮停止。
        (self.running.is_none() && (self.confirming || self.replacement.is_some()))
            .then_some(Msg::Cancel)
    }

    /// 打开工具前验证整批选区。正在操作或路径无效时保留两页现有草稿。
    pub(crate) fn prepare_selection(
        &self,
        paths: &[PathBuf],
        unpack: bool,
    ) -> Result<Selection, String> {
        if self.running.is_some() {
            return Err(tr("请等当前任务结束后再操作").into());
        }
        let mut draft = Draft::default();
        for path in paths {
            draft.add(path.clone(), unpack)?;
        }
        Ok(Selection { unpack, draft })
    }

    /// 选中 ZIP 时直接在解压页处理替换确认，保留压缩页的列表和手填输出。
    pub(crate) fn use_selection(&mut self, selected: Selection) {
        self.select(selected.unpack);
        if selected.unpack {
            self.offer_replacement(selected);
        } else {
            self.form = selected.draft;
        }
    }

    pub fn open(&mut self) -> Task<Msg> {
        self.confirming = false;
        self.replacement = None;
        operation::focus(SOURCE)
    }

    pub fn dropped(&mut self, path: PathBuf) -> Task<Msg> {
        if self.running.is_some() {
            return Task::none();
        }
        self.form.result = self.form.add(path, self.unpack).err().map(Err);
        self.open()
    }

    fn select(&mut self, unpack: bool) {
        self.confirming = false;
        self.replacement = None;
        if self.unpack != unpack {
            self.unpack = unpack;
            std::mem::swap(&mut self.form, &mut self.other);
        }
    }

    // 先在新草稿里验证来源。反向操作只填表，不能跳过检查、确认或文件系统验证。
    fn transfer(&mut self) -> Task<Msg> {
        let Some(path) = self.form.transfer_path(self.unpack) else {
            return Task::none();
        };
        let mut next = Draft::default();
        if let Err(error) = next.add(path.to_owned(), !self.unpack) {
            self.form.result = Some(Err(error));
            return Task::none();
        }
        if self.unpack {
            // 解压结果一定是目录，保留目录名里的点和版本号。
            next.output = format!("{}.zip", path.display());
        }
        self.offer_replacement(Selection {
            unpack: !self.unpack,
            draft: next,
        });
        if self.replacement.is_some() {
            return Task::none();
        }
        self.open()
    }

    fn offer_replacement(&mut self, selected: Selection) {
        let target = if self.unpack == selected.unpack {
            &self.form
        } else {
            &self.other
        };
        if target.sources == selected.draft.sources && target.source.is_empty() {
            self.select(selected.unpack);
        } else if target.empty() {
            self.select(selected.unpack);
            self.form = selected.draft;
        } else {
            self.replacement = Some(selected);
        }
    }

    fn start(&mut self) -> Task<Msg> {
        let job = Job::default();
        self.running = Some(job.clone());
        let inputs = self.form.sources.clone();
        let target = PathBuf::from(&self.form.output);
        let unpack = self.unpack;
        blocking(
            move || run_job(unpack, &inputs, &target, &job).map_err(|e| trf!("未完成，{}", e)),
            Msg::Finished,
        )
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        if let Some(job) = &self.running {
            match msg {
                Msg::Finished(result) => {
                    self.running = None;
                    self.form.result = Some(result);
                }
                Msg::Cancel => job.cancel(),
                _ => {}
            }
            return Task::none();
        }
        let confirmed = std::mem::take(&mut self.confirming);
        let replacement = self.replacement.take();
        match msg {
            Msg::Mode(unpack) => {
                // 空白解压页可沿用刚选中的单个 ZIP，已有草稿始终优先。
                if unpack && !self.unpack && self.other.empty() && self.form.single_zip().is_some()
                {
                    return self.transfer();
                }
                self.select(unpack);
                return self.open();
            }
            Msg::Transfer => return self.transfer(),
            Msg::ReplaceDraft => {
                if let Some(selected) = replacement {
                    self.select(selected.unpack);
                    self.form = selected.draft;
                    return self.open();
                }
            }
            Msg::Source(value) => {
                self.form.source = value;
                self.form.result = None;
            }
            Msg::Output(value) => {
                self.form.manual_output = !value.trim().is_empty();
                self.form.output = value;
                self.form.result = None;
            }
            Msg::ResetOutput => {
                self.form.manual_output = false;
                self.form.suggest(self.unpack);
                self.form.result = None;
            }
            Msg::Add => {
                self.form.result = self.form.add_typed(self.unpack).err().map(Err);
                return operation::focus(SOURCE);
            }
            Msg::Remove(i) if i < self.form.sources.len() => {
                self.form.sources.remove(i);
                self.form.suggest(self.unpack);
                self.form.result = None;
            }
            Msg::Clear => {
                self.form = Draft::default();
                return self.open();
            }
            Msg::Review => {
                self.form.result = self.form.review(self.unpack).err().map(Err);
                self.confirming = self.form.result.is_none();
            }
            Msg::Confirm if confirmed => return self.start(),
            Msg::Reveal if matches!(self.form.result, Some(Ok(_))) => {
                if let Err(e) = rtools_catalog::reveal(&self.form.output) {
                    self.form.result = Some(Err(e));
                }
            }
            Msg::Cancel => return operation::focus(SOURCE),
            Msg::Confirm | Msg::Finished(_) | Msg::Reveal | Msg::Remove(_) => {}
        }
        Task::none()
    }
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
}
