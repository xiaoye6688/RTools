//! 下载和打开安装包都在后台进行，只有用户操作才能启动它们。
use crate::{
    app_update::{Package, Release, download},
    task::blocking,
};
use iced::Task;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::launcher) enum Kind {
    Installer,
    Portable,
}

impl Kind {
    pub(in crate::launcher) fn package(self, release: &Release) -> Option<&Package> {
        match self {
            Self::Installer => release.download.as_ref(),
            Self::Portable => release.portable.as_ref(),
        }
    }
}

#[derive(Clone)]
pub(in crate::launcher) enum Action {
    Start(Kind),
    Progress,
    Cancel,
    Open,
    Reveal,
    Finished(u64, Result<PathBuf, String>),
    OpenFailed(u64, PathBuf, String),
}

#[derive(Default)]
pub(in crate::launcher) struct Worker {
    progress: AtomicU64,
    cancelled: AtomicBool,
}

#[derive(Default)]
pub(in crate::launcher) enum Phase {
    #[default]
    Idle,
    Fetching {
        worker: Arc<Worker>,
        received: u64,
        total: u64,
    },
    Ready(PathBuf, Option<String>),
    Opening,
    Failed(String),
}

#[derive(Default)]
pub(in crate::launcher) struct Transfer {
    pub(in crate::launcher) phase: Phase,
    kind: Option<Kind>,
    pub(super) ticket: u64,
}

impl Transfer {
    pub(in crate::launcher) fn kind(&self) -> Option<Kind> {
        self.kind
    }

    pub(in crate::launcher) fn busy(&self) -> bool {
        matches!(self.phase, Phase::Fetching { .. } | Phase::Opening)
    }

    pub(in crate::launcher) fn cancelling(&self) -> bool {
        matches!(&self.phase, Phase::Fetching { worker, .. } if worker.cancelled.load(Ordering::Relaxed))
    }

    pub(in crate::launcher) fn cancel(&self) {
        if let Phase::Fetching { worker, .. } = &self.phase {
            worker.cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn reset(&mut self) {
        self.ticket = self.ticket.wrapping_add(1);
        self.phase = Phase::Idle;
        self.kind = None;
    }

    pub(super) fn begin(&mut self, kind: Kind, size: u64) -> Arc<Worker> {
        self.reset();
        self.kind = Some(kind);
        let worker = Arc::new(Worker::default());
        self.phase = Phase::Fetching {
            worker: worker.clone(),
            received: 0,
            total: size,
        };
        worker
    }

    pub(super) fn finish(&mut self, ticket: u64, result: Result<PathBuf, String>) {
        if ticket != self.ticket || !self.busy() {
            return;
        }
        // 如取消和最终落盘同时发生，已成功保存的文件仍应可见。
        match result {
            Ok(path) => self.phase = Phase::Ready(path, None),
            Err(_) if self.cancelling() => self.reset(),
            Err(error) => self.phase = Phase::Failed(error),
        }
    }

    pub(super) fn update(&mut self, action: Action, release: &Release) -> Task<Action> {
        match action {
            Action::Start(kind) if !self.busy() => {
                let Some(package) = kind.package(release).cloned() else {
                    return Task::none();
                };
                let worker = self.begin(kind, package.size);
                let ticket = self.ticket;
                return blocking(
                    move || {
                        let dir = dirs::download_dir()
                            .filter(|p| p.is_absolute())
                            .ok_or("找不到系统下载目录，请从更新日志手动下载")?;
                        download::fetch(&package, &dir, &worker.progress, &worker.cancelled)
                    },
                    move |result| Action::Finished(ticket, result),
                );
            }
            Action::Progress => {
                if let Phase::Fetching {
                    worker, received, ..
                } = &mut self.phase
                {
                    *received = worker.progress.load(Ordering::Relaxed);
                }
            }
            Action::Cancel => self.cancel(),
            Action::Open | Action::Reveal => {
                let Phase::Ready(path, _) = &self.phase else {
                    return Task::none();
                };
                let Some(package) = self.kind.and_then(|k| k.package(release)).cloned() else {
                    return Task::none();
                };
                let path = path.clone();
                self.ticket = self.ticket.wrapping_add(1);
                let ticket = self.ticket;
                self.phase = Phase::Opening;
                return blocking(
                    move || {
                        // 下载目录中的文件可能被移除或替换，交给系统前重新校验。
                        download::verify(&package, &path)?;
                        let target = path.to_str().ok_or("无法读取安装包路径")?;
                        let opened = if matches!(action, Action::Reveal) {
                            rtools_catalog::reveal(target)
                        } else {
                            rtools_catalog::open(target)
                        };
                        Ok((path, opened))
                    },
                    move |result| match result {
                        Ok((path, Err(error))) => Action::OpenFailed(ticket, path, error),
                        Ok((path, Ok(()))) => Action::Finished(ticket, Ok(path)),
                        Err(error) => Action::Finished(ticket, Err(error)),
                    },
                );
            }
            Action::OpenFailed(ticket, path, reason) => {
                // 系统拒绝打开时保留已通过复验的文件，允许重试或在文件管理器中定位。
                if ticket == self.ticket && matches!(self.phase, Phase::Opening) {
                    self.phase = Phase::Ready(path, Some(reason));
                }
            }
            Action::Finished(ticket, result) => self.finish(ticket, result),
            Action::Start(_) => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_and_stale_download_results_do_not_replace_a_retry() {
        let mut transfer = Transfer::default();
        let r = Release {
            version: "1.2.3".into(),
            page: String::new(),
            download: None,
            portable: None,
        };
        let _ = transfer.update(Action::Start(Kind::Portable), &r);
        assert!(!transfer.busy());
        let worker = transfer.begin(Kind::Installer, 100);
        let first = transfer.ticket;
        assert!(transfer.busy());
        worker.progress.store(67, Ordering::Relaxed);
        let _ = transfer.update(Action::Progress, &r);
        assert!(matches!(
            transfer.phase,
            Phase::Fetching { received: 67, .. }
        ));
        let _ = transfer.update(Action::Cancel, &r);
        assert!(worker.cancelled.load(Ordering::Relaxed));
        transfer.finish(first, Err("已取消".into()));
        assert!(matches!(transfer.phase, Phase::Idle));
        transfer.begin(Kind::Portable, 100);
        let second = transfer.ticket;
        transfer.finish(first, Ok("stale".into()));
        assert!(transfer.busy());
        transfer.finish(second, Err("失败".into()));
        assert!(matches!(transfer.phase, Phase::Failed(_)));
        transfer.begin(Kind::Installer, 100);
        transfer.finish(transfer.ticket, Ok("file".into()));
        assert!(matches!(transfer.phase, Phase::Ready(_, None)));
        transfer.phase = Phase::Opening;
        let _ = transfer.update(
            Action::OpenFailed(transfer.ticket, "file".into(), "取消".into()),
            &r,
        );
        assert!(matches!(transfer.phase, Phase::Ready(_, Some(_))));
        assert!(!transfer.busy());
    }
}
