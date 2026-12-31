//! Process monitor with explicit confirmation for ending one process. The host subscribes only while this tool is visible.

mod end;
mod fixture;
mod popup;
mod view;

use crate::task::blocking;
use iced::{
    Subscription, Task,
    widget::{operation, scrollable},
};
use rtools_i18n::tr;
use std::{cmp::Ordering, sync::Arc, time::Duration};
use sysinfo::{MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, System};

pub(crate) const SEARCH: &str = "monitor-search";
const TABLE: &str = "monitor-table";
const ROW_HEIGHT: f32 = 31.;
const PERIOD: Duration = Duration::from_secs(2);

#[derive(Debug)]
struct Entry {
    name: String,
    key: String,
    pid: u32,
    started: u64,
    cpu: f32,
    memory: u64,
}

impl Entry {
    fn new(name: String, pid: u32, started: u64, cpu: f32, memory: u64) -> Self {
        let key = name.to_lowercase();
        Self {
            name,
            key,
            pid,
            started,
            cpu,
            memory,
        }
    }

    fn matches(&self, query: &str) -> bool {
        if let Some(pid) = query.strip_prefix('#') {
            return pid.parse::<u32>() == Ok(self.pid);
        }
        self.key.contains(query) || self.pid.to_string().contains(query)
    }
}

#[derive(Default)]
pub struct Sample {
    cpu: f32,
    used: u64,
    total: u64,
    processes: Vec<Entry>,
    time: String,
}

impl std::fmt::Debug for Sample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sample")
            .field("count", &self.processes.len())
            .finish()
    }
}

fn percent(n: f32) -> f32 {
    if n.is_finite() { n.clamp(0., 100.) } else { 0. }
}

fn memory_label(bytes: u64) -> String {
    let mib = bytes as f64 / (1024. * 1024.);
    if mib >= 1024. {
        format!("{:.2} GiB", mib / 1024.)
    } else {
        format!("{mib:.1} MiB")
    }
}

fn process_name(process: &sysinfo::Process) -> String {
    process
        .name()
        .to_string_lossy()
        .replace(['\r', '\n', '\t'], " ")
}

/// Measure one short interval entirely on a blocking worker. No system object
/// (including any handles opened by sysinfo) survives between refreshes.
fn sample() -> Result<Arc<Sample>, String> {
    let mut system = System::new();
    let kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .without_tasks();
    system.refresh_cpu_usage();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(350)));
    system.refresh_cpu_usage();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
    let cores = system.cpus().len().max(1) as f32;
    let mut processes = Vec::with_capacity(system.processes().len());
    for (pid, process) in system.processes() {
        let pid = pid.as_u32();
        // Windows PID 0 accounts for idle time, not work on behalf of an app.
        if cfg!(windows) && pid == 0 {
            continue;
        }
        processes.push(Entry::new(
            process_name(process),
            pid,
            process.start_time(),
            percent(process.cpu_usage() / cores),
            process.memory(),
        ));
    }
    if processes.is_empty() {
        return Err(tr("系统暂时未提供进程列表，请重新刷新").into());
    }
    Ok(Arc::new(Sample {
        cpu: percent(system.global_cpu_usage()),
        used: system.used_memory(),
        total: system.total_memory(),
        processes,
        time: chrono::Local::now().format("%H:%M:%S").to_string(),
    }))
}

#[derive(Clone, Debug, PartialEq, Eq, Copy, Default)]
pub enum Sort {
    Name,
    Pid,
    #[default]
    Cpu,
    Memory,
}

impl Sort {
    fn cmp(self, left: &Entry, right: &Entry) -> Ordering {
        match self {
            Self::Name => left.key.cmp(&right.key),
            Self::Pid => left.pid.cmp(&right.pid),
            Self::Cpu => left.cpu.total_cmp(&right.cpu),
            Self::Memory => left.memory.cmp(&right.memory),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Search(String),
    Sort(Sort),
    FirstRow(usize),
    Automatic(bool),
    Refresh,
    Tick,
    Sampled(u64, Result<Arc<Sample>, String>),
    MenuAt(u32, u64, iced::Point),
    AskEnd,
    ConfirmEnd(u64),
    Dismiss,
    Ended(u64, Result<(), String>),
}

pub struct Panel {
    data: Arc<Sample>,
    filtered: Vec<usize>,
    query: String,
    sort: Sort,
    descending: bool,
    automatic: bool,
    first: usize,
    ticket: u64,
    busy: bool,
    error: Option<String>,
    prompt: Option<end::Prompt>,
    ending: Option<u32>,
    outcome: Option<Result<u32, String>>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            data: Arc::default(),
            filtered: vec![],
            query: String::new(),
            sort: Sort::Cpu,
            descending: true,
            automatic: true,
            first: 0,
            ticket: 0,
            busy: false,
            error: None,
            prompt: None,
            ending: None,
            outcome: None,
        }
    }
}

impl Panel {
    pub(crate) fn back_action(&self) -> Option<Msg> {
        if self.popup_open() {
            Some(Msg::Dismiss)
        } else if !self.query.is_empty() && self.ending.is_none() {
            Some(Msg::Search(String::new()))
        } else {
            None
        }
    }

    /// 释放进程快照和筛选结果。保留排序和自动刷新偏好，旧采样不能恢复已关闭的列表。
    pub(crate) fn close(&mut self) {
        *self = Self {
            sort: self.sort,
            descending: self.descending,
            automatic: self.automatic,
            ticket: self.ticket.wrapping_add(1),
            ..Self::default()
        };
    }

    pub fn open(&mut self) -> Task<Msg> {
        self.close();
        Task::batch([self.refresh(), operation::focus(SEARCH)])
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        if self.automatic && self.prompt.is_none() && self.ending.is_none() {
            iced::time::every(PERIOD).map(|_| Msg::Tick)
        } else {
            Subscription::none()
        }
    }

    fn refresh(&mut self) -> Task<Msg> {
        self.ticket += 1;
        self.busy = true;
        self.error = None;
        let ticket = self.ticket;
        blocking(sample, move |result| Msg::Sampled(ticket, result))
    }

    fn rebuild(&mut self) {
        let query = self.query.trim().to_lowercase();
        let entries = &self.data.processes;
        self.filtered = entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| entry.matches(&query).then_some(i))
            .collect();
        self.filtered.sort_unstable_by(|&left, &right| {
            let a = &entries[left];
            let b = &entries[right];
            let order = self.sort.cmp(a, b);
            let order = if self.descending {
                order.reverse()
            } else {
                order
            };
            order.then_with(|| a.pid.cmp(&b.pid))
        });
        self.first = self.first.min(self.filtered.len().saturating_sub(1));
    }

    fn reset_view(&mut self) -> Task<Msg> {
        self.outcome = None;
        self.first = 0;
        self.rebuild();
        operation::snap_to(TABLE, scrollable::RelativeOffset::START)
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Ended(ticket, result) => return self.ended(ticket, result),
            Msg::ConfirmEnd(ticket) => return self.confirm_end(ticket),
            Msg::AskEnd => self.ask_end(),
            Msg::Dismiss => self.prompt = None,
            _ if self.prompt.is_some() || self.ending.is_some() => {}
            Msg::MenuAt(pid, started, point) => self.show_menu(pid, started, point),
            Msg::Search(s) => {
                self.query = s;
                return self.reset_view();
            }
            Msg::Sort(sort) => {
                self.descending = if self.sort == sort {
                    !self.descending
                } else {
                    matches!(sort, Sort::Cpu | Sort::Memory)
                };
                self.sort = sort;
                return self.reset_view();
            }
            Msg::FirstRow(first) => self.first = first.min(self.filtered.len().saturating_sub(1)),
            Msg::Automatic(enabled) => self.automatic = enabled,
            Msg::Refresh if !self.busy => {
                self.outcome = None;
                return self.refresh();
            }
            Msg::Tick if self.automatic && !self.busy => return self.refresh(),
            Msg::Sampled(ticket, result) if ticket == self.ticket => {
                self.busy = false;
                match result {
                    Ok(data) => {
                        self.data = data;
                        self.error = None;
                        self.rebuild();
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            _ => {}
        }
        Task::none()
    }
}

fn row_range(first: usize, count: usize) -> (usize, usize) {
    let first = first.min(count.saturating_sub(1));
    (first.saturating_sub(9), (first + 20).min(count))
}

#[cfg(test)]
mod tests;
