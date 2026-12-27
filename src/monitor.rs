//! Read-only process monitor. The host subscribes only while this tool is visible.
use crate::style::{self, BOLD, card, glyph, line, secondary, soft};
use iced::{
    Border, Center, Element, Fill, Right, Subscription, Task, Theme,
    widget::{
        Space, button, column, container, operation, progress_bar, row, scrollable, text,
        text_input, toggler,
    },
};
use std::{cmp::Ordering, sync::Arc, time::Duration};
use sysinfo::{MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, System};

const SEARCH: &str = "monitor-search";
const TABLE: &str = "monitor-table";
const ROW_HEIGHT: f32 = 31.;
const PERIOD: Duration = Duration::from_secs(2);

#[derive(Debug)]
struct Entry {
    name: String,
    key: String,
    pid: u32,
    cpu: f32,
    memory: u64,
}

impl Entry {
    fn new(name: String, pid: u32, cpu: f32, memory: u64) -> Self {
        let key = name.to_lowercase();
        Self {
            name,
            key,
            pid,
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
        let name = process
            .name()
            .to_string_lossy()
            .replace(['\r', '\n', '\t'], " ");
        processes.push(Entry::new(
            name,
            pid,
            percent(process.cpu_usage() / cores),
            process.memory(),
        ));
    }
    if processes.is_empty() {
        return Err("系统暂时未提供进程列表，请重新刷新".into());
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
        }
    }
}

impl Panel {
    pub fn open(&mut self) -> Task<Msg> {
        self.query.clear();
        self.data = Arc::default();
        self.filtered.clear();
        self.first = 0;
        Task::batch([self.refresh(), operation::focus(SEARCH)])
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        if self.automatic {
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
        Task::perform(
            async {
                tokio::task::spawn_blocking(sample)
                    .await
                    .map_err(|_| "采集未完成，请重试".to_owned())?
            },
            move |result| Msg::Sampled(ticket, result),
        )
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
        self.first = 0;
        self.rebuild();
        operation::snap_to(TABLE, scrollable::RelativeOffset::START)
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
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
            Msg::Refresh if !self.busy => return self.refresh(),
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

    fn sort_button(&self, title: &str, sort: Sort, width: iced::Length) -> Element<'static, Msg> {
        let current = self.sort == sort;
        let suffix = if !current {
            ""
        } else if self.descending {
            " ↓"
        } else {
            " ↑"
        };
        let mut label = text(format!("{title}{suffix}")).size(13).width(Fill);
        if sort != Sort::Name {
            label = label.align_x(Right)
        }
        button(label)
            .padding([5, 8])
            .style(style::selectable(current))
            .width(width)
            .on_press(Msg::Sort(sort))
            .into()
    }

    fn rows(&self) -> Element<'_, Msg> {
        if self.filtered.is_empty() {
            let message = if self.busy && self.data.processes.is_empty() {
                "正在采集进程与资源占用…"
            } else if self.data.processes.is_empty() {
                "暂无进程数据"
            } else {
                "没有匹配的进程"
            };
            return container(text(message).size(14).style(secondary))
                .center(Fill)
                .into();
        }
        // Only shape the visible names plus a few rows of overscan. Spacers
        // preserve the scroll extent even with thousands of system processes.
        let n = self.filtered.len();
        let (start, end) = row_range(self.first, n);
        let mut list = column![Space::new().height(start as f32 * ROW_HEIGHT)].width(Fill);
        for &i in &self.filtered[start..end] {
            let entry = &self.data.processes[i];
            let name = container(
                text(entry.name.as_str())
                    .size(13)
                    .wrapping(text::Wrapping::None),
            )
            .width(Fill)
            .height(21)
            .clip(true)
            .align_y(Center);
            let cpu = text(format!("{:.1}%", entry.cpu))
                .size(13)
                .align_x(Right)
                .width(104);
            list = list.push(
                row![
                    name,
                    text(entry.pid.to_string())
                        .width(88)
                        .size(13)
                        .align_x(Right)
                        .style(secondary),
                    cpu,
                    text(memory_label(entry.memory))
                        .size(13)
                        .align_x(Right)
                        .width(120)
                ]
                .width(Fill)
                .height(ROW_HEIGHT)
                .padding([0, 8])
                .align_y(Center),
            );
        }
        list = list.push(Space::new().height((n - end) as f32 * ROW_HEIGHT));
        scrollable(list)
            .id(TABLE)
            .width(Fill)
            .height(Fill)
            .on_scroll(|view| Msg::FirstRow((view.absolute_offset().y / ROW_HEIGHT) as usize))
            .into()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let data = &self.data;
        let ready = !data.processes.is_empty();
        let memory = if data.total > 0 {
            percent(data.used as f32 * 100. / data.total as f32)
        } else {
            0.
        };
        let pair = row![
            meter("CPU", data.cpu, ready, "整机占用".to_owned()),
            meter(
                "内存",
                memory,
                data.total > 0,
                if data.total == 0 {
                    String::new()
                } else {
                    format!("{} / {}", memory_label(data.used), memory_label(data.total))
                }
            ),
        ]
        .spacing(10)
        .width(Fill);
        let search = container(
            row![
                glyph("search", 16),
                text_input("进程名或 PID，使用 #123 精确查找", &self.query)
                    .id(SEARCH)
                    .style(style::search)
                    .size(13)
                    .padding([4, 6])
                    .on_input(Msg::Search),
            ]
            .spacing(3)
            .align_y(Center),
        )
        .padding([4, 10])
        .width(Fill)
        .style(card);
        let controls = row![
            search,
            text("每 2 秒刷新").size(13).style(secondary),
            toggler(self.automatic).size(17).on_toggle(Msg::Automatic),
            button(
                text(if self.busy { "采集中" } else { "刷新" })
                    .size(13)
                    .align_x(Center)
                    .width(Fill)
            )
            .style(soft)
            .padding([6, 5])
            .width(64)
            .on_press_maybe((!self.busy).then_some(Msg::Refresh))
        ]
        .spacing(10)
        .align_y(Center);
        let header = row![
            self.sort_button("进程名称", Sort::Name, Fill),
            self.sort_button("PID", Sort::Pid, 88.into()),
            self.sort_button("CPU", Sort::Cpu, 104.into()),
            self.sort_button("内存", Sort::Memory, 120.into()),
        ];
        let status: Element<'_, Msg> = if let Some(error) = &self.error {
            text(error).size(12).color(style::ACCENT).into()
        } else if ready {
            text(format!("{} 更新", data.time))
                .size(12)
                .style(secondary)
                .into()
        } else {
            Space::new().into()
        };
        let count = if self.query.trim().is_empty() {
            format!("{} 个进程", data.processes.len())
        } else {
            format!(
                "匹配 {} / {} 个进程",
                self.filtered.len(),
                data.processes.len()
            )
        };
        column![
            pair,
            controls,
            header,
            line(),
            self.rows(),
            line(),
            row![
                text(count).size(12).style(secondary),
                Space::new().width(Fill),
                status
            ]
            .align_y(Center),
        ]
        .spacing(7)
        .padding([0, 4])
        .width(Fill)
        .height(Fill)
        .into()
    }
}

fn row_range(first: usize, count: usize) -> (usize, usize) {
    let first = first.min(count.saturating_sub(1));
    (first.saturating_sub(9), (first + 20).min(count))
}

fn meter(label: &'static str, value: f32, ready: bool, detail: String) -> Element<'static, Msg> {
    let amount = if ready {
        format!("{value:.1}%")
    } else {
        "—".into()
    };
    let bar = progress_bar(0.0..=100., value)
        .length(Fill)
        .girth(5)
        .style(move |theme: &Theme| {
            let p = style::palette(theme);
            progress_bar::Style {
                background: p.border.into(),
                bar: if value >= 80. {
                    style::ACCENT
                } else {
                    theme.palette().primary
                }
                .into(),
                border: Border::default().rounded(3.),
            }
        });
    container(
        column![
            row![
                text(label).size(13),
                text(amount).font(BOLD).size(17),
                Space::new().width(Fill),
                text(detail).size(12).style(secondary)
            ]
            .spacing(8)
            .align_y(Center),
            bar
        ]
        .spacing(7),
    )
    .padding([9, 12])
    .style(card)
    .width(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simulated() -> Panel {
        let mut panel = Panel::default();
        let data = Sample {
            processes: vec![
                Entry::new("浏览器".into(), 23, 30., 200),
                Entry::new("Code.EXE".into(), 123, 50., 80),
                Entry::new("Code Helper".into(), 12, 50., 100),
            ],
            ..Default::default()
        };
        let _ = panel.update(Msg::Sampled(0, Ok(Arc::new(data))));
        panel
    }

    fn order(panel: &Panel) -> Vec<u32> {
        panel
            .filtered
            .iter()
            .map(|&i| panel.data.processes[i].pid)
            .collect()
    }

    #[test]
    fn filter_by_unicode_name_or_pid() {
        let mut panel = simulated();
        for (query, expected) in [
            (" code ", vec![12, 123]),
            ("浏览", vec![23]),
            ("23", vec![123, 23]),
            ("#23", vec![23]),
            ("#4", vec![]),
        ] {
            let _ = panel.update(Msg::Search(query.into()));
            assert_eq!(order(&panel), expected);
        }
    }

    #[test]
    fn descending_cpu_and_memory_use_pid_to_break_ties() {
        let mut panel = simulated();
        assert_eq!(order(&panel), [12, 123, 23]);
        let _ = panel.update(Msg::Sort(Sort::Memory));
        assert_eq!(order(&panel), [23, 12, 123]);
        let _ = panel.update(Msg::Sort(Sort::Memory));
        assert_eq!(order(&panel), [123, 12, 23]);
        let _ = panel.update(Msg::Sort(Sort::Pid));
        assert_eq!(order(&panel), [12, 23, 123]);
    }

    #[test]
    fn discarded_response_and_failed_refresh_keep_previous_values() {
        let mut panel = simulated();
        panel.ticket = 2;
        panel.busy = true;
        let _ = panel.update(Msg::Sampled(1, Ok(Arc::default())));
        assert!(panel.busy);
        assert_eq!(order(&panel), [12, 123, 23]);
        let _ = panel.update(Msg::Sampled(2, Err("模拟错误".into())));
        assert!(!panel.busy);
        assert!(panel.error.is_some());
        assert_eq!(order(&panel), [12, 123, 23]);
    }

    #[test]
    fn values_and_scroll_range_are_bounded() {
        assert_eq!(percent(f32::NAN), 0.);
        assert_eq!(percent(200.), 100.);
        assert_eq!(memory_label(1024 * 1024 * 1024), "1.00 GiB");
        assert_eq!(row_range(0, 0), (0, 0));
        assert_eq!(row_range(500, 1000), (491, 520));
        assert_eq!(row_range(800, 4), (0, 4));
    }
}
