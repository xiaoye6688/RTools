//! 进程列表的外观与虚拟滚动自检。

use super::{Launcher, Msg, Page, Step, after};
use crate::monitor::{self, Panel};
use iced::Task;

impl Launcher {
    pub(super) fn smoke_monitor(&mut self, page: &str) -> Task<Msg> {
        let action = match page {
            "monitor" => {
                // open_tool 会采集本机进程，此处直接显示固定样例。
                self.monitor = Panel::smoke_sample();
                self.navigate(Page::Tool("monitor"))
            }
            "monitor-dark" => {
                self.state.settings.theme = "dark".into();
                Task::none()
            }
            "monitor-context" => self.update(Msg::Monitor(monitor::Msg::MenuAt(
                10_002,
                1,
                iced::Point::new(226., 290.),
            ))),
            "monitor-confirm" => {
                assert!(self.monitor.popup_open());
                self.update(Msg::Monitor(monitor::Msg::AskEnd))
            }
            "monitor-middle" => {
                assert!(self.monitor.popup_open());
                let _ = self.handle(Msg::Key(
                    iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    iced::keyboard::Modifiers::empty(),
                ));
                assert!(!self.monitor.popup_open() && self.page == Page::Tool("monitor"));
                return Task::batch([
                    self.monitor.scroll_sample().map(Msg::Monitor),
                    after(100, Msg::Smoke(Step::WaitMonitor(30))),
                ]);
            }
            "monitor-filtered" => self.update(Msg::Monitor(monitor::Msg::Search("#10002".into()))),
            _ => unreachable!(),
        };
        Task::batch([action, after(360, Msg::Smoke(Step::Capture))])
    }

    pub(super) fn wait_monitor(&self, remaining: u8) -> Task<Msg> {
        if self.monitor.sample_scrolled() {
            return after(150, Msg::Smoke(Step::Capture));
        }
        assert!(remaining > 0, "进程列表未滚动至样例中段");
        after(100, Msg::Smoke(Step::WaitMonitor(remaining - 1)))
    }
}
