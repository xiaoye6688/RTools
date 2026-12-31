//! 按工具隔离的下载、更新、版本记录和入口选择。只在用户发起操作后执行命令或联网。
mod catalog;
mod release;
mod view;

use super::super::{Event, Launcher, Msg};
use crate::task::blocking;
use catalog::{Catalog, Original, Source};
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
    Review,
    UpdateOriginal,
    Select(Source),
}

#[derive(Clone)]
pub(in crate::launcher) struct Action(Tool, Command);

#[derive(Clone)]
enum Command {
    Start(Job),
    Review(u64),
    Confirm(u64),
    Dismiss(u64),
    Cancel,
    Done(u64, Result<Box<Outcome>, String>),
}

#[derive(Clone)]
struct Outcome {
    catalog: Catalog,
    release: Option<Release>,
    plan: Option<Original>,
    notice: Option<String>,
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
    plan: Option<Original>,
    notice: Option<String>,
    error: Option<String>,
}

struct Request {
    known: Option<Release>,
    displayed: Option<Catalog>,
    confirmed: Option<Original>,
}

fn execute(
    tool: Tool,
    job: Job,
    request: Request,
    progress: &Progress,
) -> Result<Box<Outcome>, String> {
    let Request {
        known,
        displayed,
        confirmed,
    } = request;
    let mut repo = catalog::Repository::new(tool);
    let mut plan = None;
    let mut notice = None;
    let release = match job {
        Job::Review => {
            let info = displayed
                .filter(|_| known.is_some())
                .ok_or_else(|| tr("请先检查更新"))?;
            plan = Some(repo.review(&info, progress)?);
            known
        }
        Job::UpdateOriginal => {
            let (Some(plan), Some(release)) = (confirmed, known) else {
                return Err(tr("请先检查更新").into());
            };
            notice = Some(repo.update_original(&plan, &release, progress)?);
            None
        }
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
        plan,
        notice,
    }))
}

#[cfg(windows)]
pub(super) fn refreshed(name: &str, previous: &std::path::Path) -> Option<PathBuf> {
    let tool = Tool::ALL.into_iter().find(|tool| tool.name() == name)?;
    catalog::refreshed(tool, previous)
}

fn message(tool: Tool, cmd: Command) -> Msg {
    Msg::Super(Event::Dependency(Action(tool, cmd)))
}

impl Entry {
    fn cancellable(&self) -> bool {
        self.job == Some(Job::Install)
            || (self.job == Some(Job::UpdateOriginal)
                && self.plan.as_ref().is_some_and(|p| p.channel().is_none()))
    }

    fn update(&mut self, tool: Tool, command: Command) -> Task<Msg> {
        let command = match command {
            Command::Start(Job::Review | Job::UpdateOriginal) => return Task::none(),
            Command::Review(seq)
                if self.seq == seq && self.release.is_some() && self.plan.is_none() =>
            {
                Command::Start(Job::Review)
            }
            Command::Confirm(seq) if self.seq == seq && self.plan.is_some() => {
                Command::Start(Job::UpdateOriginal)
            }
            Command::Dismiss(seq) if self.seq == seq && self.job.is_none() => {
                self.plan = None;
                return Task::none();
            }
            other => other,
        };
        match command {
            Command::Start(job) if self.job.is_none() => {
                self.seq = self.seq.wrapping_add(1);
                let seq = self.seq;
                self.job = Some(job);
                self.error = None;
                self.notice = None;
                if job != Job::UpdateOriginal {
                    self.plan = None;
                }
                self.progress = Arc::default();
                let progress = self.progress.clone();
                if matches!(job, Job::Scan | Job::Check) {
                    self.release = None;
                }
                let request = Request {
                    known: self.release.clone(),
                    displayed: self.info.clone(),
                    confirmed: self.plan.clone(),
                };
                return blocking(
                    move || execute(tool, job, request, &progress),
                    move |result| message(tool, Command::Done(seq, result)),
                );
            }
            Command::Cancel if self.cancellable() => {
                self.progress.cancel.store(true, Ordering::Release)
            }
            Command::Done(seq, result) if self.seq == seq && self.job.is_some() => {
                self.job = None;
                self.plan = None;
                match result {
                    Ok(out) => {
                        self.info = Some(out.catalog);
                        self.release = out.release;
                        self.plan = out.plan;
                        self.notice = out.notice;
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
                .any(Entry::cancellable)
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
