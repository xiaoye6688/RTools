//! 按工具隔离的下载、更新、版本记录和入口选择。只在用户发起操作后执行命令或联网。
mod catalog;
mod release;
mod view;

use super::super::{Event, Launcher, Msg};
use crate::task::blocking;
use catalog::{Catalog, Source};
use iced::Task;
use release::Release;
use rtools_i18n::tr;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(in crate::launcher) enum Tool {
    Ffmpeg,
    YtDlp,
}

impl Tool {
    const ALL: [Self; 2] = [Self::Ffmpeg, Self::YtDlp];

    fn name(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::YtDlp => "yt-dlp",
        }
    }

    fn filename(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Ffmpeg, true) => "ffmpeg.exe",
            (Self::YtDlp, true) => "yt-dlp.exe",
            (_, false) => self.name(),
        }
    }
}

#[derive(Default)]
struct Progress {
    cancel: AtomicBool,
    received: AtomicU64,
    total: AtomicU64,
}

impl Progress {
    fn report(&self, downloaded: u64, total: u64) {
        self.total.store(total, Ordering::Relaxed);
        self.received.store(downloaded, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

pub(in crate::launcher::super_panel) fn find_tool(name: &str) -> Option<PathBuf> {
    let tool = Tool::ALL.into_iter().find(|t| t.name() == name)?;
    catalog::Repository::new(tool).resolve().ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Scan,
    Detect,
    Check,
    Install,
    Select(Source),
}

#[derive(Clone)]
pub(in crate::launcher) struct Action(Tool, Command);

#[derive(Clone)]
enum Command {
    Start(Job),
    Cancel,
    Done(u64, Result<Box<Outcome>, String>),
}

#[derive(Clone)]
struct Outcome {
    catalog: Catalog,
    release: Option<Release>,
}

#[derive(Default)]
pub(in crate::launcher::super_panel) struct Manager {
    entries: [Entry; 2],
}

#[derive(Default)]
struct Entry {
    seq: u64,
    job: Option<Job>,
    progress: Arc<Progress>,
    info: Option<Catalog>,
    release: Option<Release>,
    error: Option<String>,
}

fn execute(
    tool: Tool,
    job: Job,
    known: Option<Release>,
    progress: &Progress,
) -> Result<Box<Outcome>, String> {
    let repo = catalog::Repository::new(tool);
    let release = match job {
        Job::Check => {
            repo.verify_managed()?;
            Some(release::check(tool)?)
        }
        Job::Install => {
            let latest = match known {
                Some(release) => release,
                None => release::check(tool)?,
            };
            if progress.cancelled() {
                return Err(tr("已取消").into());
            }
            repo.install(&latest, progress)?;
            Some(latest)
        }
        Job::Detect => {
            repo.detect(None, progress)?;
            known
        }
        Job::Select(source) => {
            repo.detect(Some(source), progress)?;
            known
        }
        Job::Scan => known,
    };
    Ok(Box::new(Outcome {
        catalog: repo.scan()?,
        release,
    }))
}

fn message(tool: Tool, cmd: Command) -> Msg {
    Msg::Super(Event::Dependency(Action(tool, cmd)))
}

impl Entry {
    fn update(&mut self, tool: Tool, command: Command) -> Task<Msg> {
        match command {
            Command::Start(job) if self.job.is_none() => {
                self.seq = self.seq.wrapping_add(1);
                let seq = self.seq;
                self.job = Some(job);
                self.error = None;
                self.progress = Arc::default();
                let progress = self.progress.clone();
                if matches!(job, Job::Scan | Job::Check) {
                    self.release = None;
                }
                let known = self.release.clone();
                return blocking(
                    move || execute(tool, job, known, &progress),
                    move |result| message(tool, Command::Done(seq, result)),
                );
            }
            Command::Cancel => self.progress.cancel.store(true, Ordering::Release),
            Command::Done(seq, result) if self.seq == seq && self.job.is_some() => {
                self.job = None;
                match result {
                    Ok(out) => {
                        self.info = Some(out.catalog);
                        self.release = out.release;
                    }
                    Err(error) => {
                        self.release = None;
                        self.error = Some(error);
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        for entry in &self.entries {
            entry.progress.cancel.store(true, Ordering::Release);
        }
    }
}

impl Launcher {
    // 两个下载共用一次刷新。只在面板设置可见且仍在下载时唤醒界面。
    pub(in crate::launcher) fn dependency_subscription(&self) -> iced::Subscription<Msg> {
        if self.main_window.is_some()
            && self.section == crate::launcher::Section::Super
            && self
                .panel
                .dependencies
                .entries
                .iter()
                .any(|entry| entry.job == Some(Job::Install))
        {
            iced::time::every(std::time::Duration::from_millis(200))
                .map(|_| Msg::Super(Event::DependencyProgress))
        } else {
            iced::Subscription::none()
        }
    }

    pub(in crate::launcher) fn scan_dependencies(&mut self) -> Task<Msg> {
        if self.smoke.is_some() {
            self.panel.dependencies.samples();
            return Task::none();
        }
        Task::batch(
            Tool::ALL.map(|tool| self.dependency_action(Action(tool, Command::Start(Job::Scan)))),
        )
    }

    pub(in crate::launcher::super_panel) fn dependency_action(
        &mut self,
        action: Action,
    ) -> Task<Msg> {
        if self.smoke.is_some() {
            return Task::none();
        }
        let Action(tool, cmd) = action;
        self.panel.dependencies.entries[tool as usize].update(tool, cmd)
    }
}

#[cfg(test)]
mod tests;
