//! A menu refers to a process instance, never to a sortable row or a bare PID.
use super::{Entry, Msg, Panel, blocking};
use iced::{Point, Task};
use rtools_i18n::tr;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub(super) struct Prompt {
    pub target: Target,
    pub menu_at: Option<Point>,
}

pub(super) struct Target {
    pub pid: u32,
    pub name: String,
    started: u64,
}

impl Target {
    pub fn protected(&self) -> bool {
        self.pid <= 1
            || (cfg!(windows) && self.pid == 4)
            || self.pid == std::process::id()
            || self.started == 0
            || self.name.is_empty()
    }

    fn matches(&self, pid: u32, started: u64, name: &str) -> bool {
        self.pid == pid && self.started == started && self.name == name
    }

    fn submit(self) -> Result<(), String> {
        if self.protected() {
            return Err(tr("无法安全结束该进程").into());
        }
        // 重新查询这一项。原生层会在执行前再检查启动时间、所属用户和系统保护标记。
        let pid = Pid::from_u32(self.pid);
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().without_tasks(),
        );
        let changed = tr("进程已退出或发生变化，请刷新后重试");
        let process = system.process(pid).ok_or(changed)?;
        let name = super::process_name(process);
        if !self.matches(process.pid().as_u32(), process.start_time(), &name) {
            return Err(changed.into());
        }
        rtools_desktop::end_process(self.pid, self.started)
    }
}

impl Panel {
    pub(crate) fn popup_open(&self) -> bool {
        self.prompt.is_some()
    }

    pub(super) fn selected(&self, entry: &Entry) -> bool {
        self.prompt
            .as_ref()
            .is_some_and(|prompt| prompt.target.matches(entry.pid, entry.started, &entry.name))
    }

    pub(super) fn show_menu(&mut self, pid: u32, started: u64, point: Point) {
        let Some(entry) = self
            .filtered
            .iter()
            .map(|&i| &self.data.processes[i])
            .find(|p| p.pid == pid && p.started == started)
        else {
            self.outcome = Some(Err(tr("进程已退出或发生变化，请重新选择").into()));
            return;
        };
        // Freeze this snapshot, including any refresh already in flight.
        self.ticket += 1;
        self.busy = false;
        self.error = None;
        self.outcome = None;
        self.prompt = Some(Prompt {
            target: Target {
                pid,
                started,
                name: entry.name.clone(),
            },
            menu_at: Some(point),
        });
    }

    pub(super) fn ask_end(&mut self) {
        if let Some(prompt) = &mut self.prompt
            && !prompt.target.protected()
        {
            prompt.menu_at = None;
        }
    }

    pub(super) fn confirm_end(&mut self, ticket: u64) -> Task<Msg> {
        if self.ticket != ticket
            || !self
                .prompt
                .as_ref()
                .is_some_and(|p| p.menu_at.is_none() && !p.target.protected())
        {
            return Task::none();
        }
        let Some(Prompt { target, .. }) = self.prompt.take() else {
            return Task::none();
        };
        self.ending = Some(target.pid);
        blocking(
            move || target.submit(),
            move |result| Msg::Ended(ticket, result),
        )
    }

    pub(super) fn ended(&mut self, ticket: u64, result: Result<(), String>) -> Task<Msg> {
        if self.ticket != ticket {
            return Task::none();
        }
        let Some(pid) = self.ending.take() else {
            return Task::none();
        };
        self.outcome = Some(result.map(|_| pid));
        self.refresh()
    }
}
