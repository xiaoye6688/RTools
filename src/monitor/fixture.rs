//! 隔离自检只使用固定样例，不读取系统进程。

use super::{Entry, Msg, Panel, ROW_HEIGHT, Sample, Sort, TABLE};
use iced::Task;
use iced::widget::{operation, scrollable::AbsoluteOffset};
use std::sync::Arc;

const COUNT: usize = 1_457;
const MIDDLE: usize = COUNT / 2;
const MIB: u64 = 1024 * 1024;

impl Panel {
    pub(crate) fn smoke_sample() -> Self {
        let mut panel = Self {
            automatic: false,
            sort: Sort::Memory,
            data: Arc::new(Sample {
                cpu: 44.2,
                used: 24_689 * MIB,
                total: 32 * 1024 * MIB,
                processes: (0..COUNT).rev().map(process).collect(),
                time: "16:35:43".into(),
            }),
            ..Self::default()
        };
        panel.rebuild();
        panel
    }

    pub(crate) fn scroll_sample(&self) -> Task<Msg> {
        let y = MIDDLE as f32 * ROW_HEIGHT;
        operation::scroll_to(TABLE, AbsoluteOffset { x: 0., y })
    }

    pub(crate) fn sample_scrolled(&self) -> bool {
        // 等待真实的 on_scroll 回调，允许不同缩放下首行有一行偏差。
        self.first.abs_diff(MIDDLE) <= 1
    }
}

fn process(index: usize) -> Entry {
    let name = match index {
        0 => "示例浏览器".into(),
        1 => "Browser Helper (Renderer) — Document Preview and Background Rendering Service".into(),
        2 => "代码编辑器".into(),
        3 => "窗口管理器".into(),
        4 => "媒体播放器".into(),
        5 => "文件管理器".into(),
        6 => "同步助手".into(),
        7 => "图像预览".into(),
        8 => "邮件".into(),
        _ => format!("后台服务 {:04}", index + 1),
    };
    let memory = match index {
        // 覆盖切换到 GiB 前最宽的四位数 MiB 标签。
        1 => 1_024 * MIB - MIB / 10,
        2 => 8_853 * MIB / 10,
        _ => 1_536 * MIB / (index as u64 + 1),
    };
    let cpu = 12. / (index + 1) as f32;
    Entry::new(name, 10_000 + index as u32, 1, cpu, memory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::memory_label;

    #[test]
    fn sample_keeps_sorted_rows_and_never_starts_a_timer_refresh() {
        let mut panel = Panel::smoke_sample();
        let _ = panel.update(Msg::Tick);
        assert!(!panel.automatic && !panel.busy);
        assert_eq!(panel.filtered.len(), COUNT);
        let label = |row: usize| memory_label(panel.data.processes[panel.filtered[row]].memory);
        assert_eq!(label(0), "1.50 GiB");
        assert_eq!(label(1), "1023.9 MiB");
        assert!(!panel.sample_scrolled());
        let _ = panel.update(Msg::FirstRow(MIDDLE));
        assert!(panel.sample_scrolled());
        let _ = panel.update(Msg::Search("#10002".into()));
        assert_eq!(panel.first, 0);
        assert_eq!(panel.filtered.len(), 1);
        assert_eq!(panel.data.processes[panel.filtered[0]].pid, 10002);
    }
}
