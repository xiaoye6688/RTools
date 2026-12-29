//! Local ZIP jobs. The UI collects explicit inputs only. No filesystem writes
//! occur until confirmation, and blocking work stays off the window thread.

mod job;
mod view;

use crate::task::blocking;
use iced::{Task, widget::operation};
use job::{Job, run_job};
use std::path::{Path, PathBuf};

const SOURCE: &str = "archive-source";

const MAX_INPUTS: usize = 128;

#[derive(Default)]
pub struct Panel {
    unpack: bool,
    sources: Vec<PathBuf>,
    source: String,
    output: String,
    manual_output: bool,
    confirming: bool,
    running: Option<Job>,
    result: Option<Result<String, String>>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Mode(bool),
    Source(String),
    Add,
    Remove(usize),
    Clear,
    Output(String),
    Review,
    Cancel,
    Confirm,
    Finished(Result<String, String>),
    Reveal,
}

impl Panel {
    /// 只有整批选区都有效才交给压缩页，不与其他任务的来源或输出路径混用。
    pub(crate) fn use_selection(&mut self, paths: &[PathBuf]) -> Result<(), String> {
        if self.running.is_some() {
            return Err("请等当前压缩任务结束后再操作".into());
        }
        let mut fresh = Self::default();
        for path in paths {
            fresh.add(path.clone())?;
        }
        *self = fresh;
        Ok(())
    }

    pub fn open(&mut self) -> Task<Msg> {
        self.confirming = false;
        operation::focus(SOURCE)
    }

    pub fn dropped(&mut self, path: PathBuf) -> Task<Msg> {
        if self.running.is_some() {
            return Task::none();
        }
        self.confirming = false;
        self.result = self.add(path).err().map(Err);
        operation::focus(SOURCE)
    }

    fn suggest(&mut self) {
        if self.manual_output {
            return;
        }
        self.output = self.sources.first().map_or_else(String::new, |first| {
            let stem = first.file_stem().unwrap_or_default().to_string_lossy();
            let name = if self.unpack {
                format!("{stem}_解压")
            } else if self.sources.len() > 1 {
                format!("{stem} 等 {} 项.zip", self.sources.len())
            } else if is_zip(first) {
                format!("{stem}_压缩.zip")
            } else {
                format!("{stem}.zip")
            };
            first.with_file_name(name).to_string_lossy().into_owned()
        });
    }

    fn add(&mut self, path: PathBuf) -> Result<(), String> {
        if !path.is_absolute() || path.file_name().is_none() || path.to_str().is_none() {
            return Err("请提供文件或文件夹的完整路径，不能直接选择磁盘根目录".into());
        }
        if self.sources.contains(&path) {
            return Err("已添加过这个路径".into());
        }
        if self.unpack && (!is_zip(&path) || !self.sources.is_empty()) {
            return Err("每次只解压一个 .zip 文件，可先清空当前选择".into());
        }
        if self.sources.len() >= MAX_INPUTS {
            return Err("一次最多选择 128 项，可改为拖入所在文件夹".into());
        }
        self.sources.push(path);
        self.suggest();
        Ok(())
    }

    fn add_typed(&mut self) -> bool {
        match self.add(PathBuf::from(self.source.trim().trim_matches('"'))) {
            Ok(()) => {
                self.source.clear();
                true
            }
            Err(message) => {
                self.result = Some(Err(message));
                false
            }
        }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        if let Some(job) = &self.running {
            match msg {
                Msg::Finished(result) => {
                    self.running = None;
                    self.result = Some(result);
                }
                Msg::Cancel => job.cancel(),
                _ => {}
            }
            return Task::none();
        }
        let confirmed = std::mem::take(&mut self.confirming);
        let previous = self.result.take();
        match msg {
            Msg::Mode(unpack) if unpack != self.unpack => {
                *self = Self {
                    unpack,
                    ..Self::default()
                };
                return self.open();
            }
            Msg::Source(value) => self.source = value,
            Msg::Output(value) => {
                self.manual_output = !value.is_empty();
                self.output = value;
            }
            Msg::Add => {
                self.add_typed();
                return operation::focus(SOURCE);
            }
            Msg::Remove(i) if i < self.sources.len() => {
                self.sources.remove(i);
                self.suggest();
            }
            Msg::Clear => {
                *self = Self {
                    unpack: self.unpack,
                    ..Self::default()
                }
            }
            Msg::Review => {
                if !self.source.trim().is_empty() && !self.add_typed() {
                    return Task::none();
                }
                self.output = self.output.trim().trim_matches('"').to_owned();
                if self.output.is_empty() {
                    self.suggest();
                }
                let target = Path::new(&self.output);
                if self.sources.is_empty() {
                    self.result = Some(Err("请先添加来源文件或文件夹".into()));
                } else if !target.is_absolute() || target.file_name().is_none() {
                    self.result = Some(Err("请填写新文件或新目录的完整路径".into()));
                } else if !self.unpack && !is_zip(target) {
                    self.result = Some(Err("新压缩包的文件名应以 .zip 结尾".into()));
                } else {
                    self.confirming = true;
                }
            }
            Msg::Confirm if confirmed => {
                let job = Job::default();
                self.running = Some(job.clone());
                let inputs = self.sources.clone();
                let target = PathBuf::from(&self.output);
                let unpack = self.unpack;
                return blocking(
                    move || {
                        run_job(unpack, &inputs, &target, &job).map_err(|e| format!("未完成，{e}"))
                    },
                    Msg::Finished,
                );
            }
            Msg::Reveal if matches!(previous, Some(Ok(_))) => {
                self.result = match rtools_catalog::reveal(&self.output) {
                    Ok(()) => previous,
                    Err(e) => Some(Err(e)),
                };
            }
            Msg::Cancel
            | Msg::Confirm
            | Msg::Finished(_)
            | Msg::Reveal
            | Msg::Remove(_)
            | Msg::Mode(_) => {}
        }
        Task::none()
    }
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
}
