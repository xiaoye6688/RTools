//! 只改变隔离配置中的模拟登录项，覆盖手动开关与从系统设置返回的路径。
use super::{Launcher, Msg, Section, desktop};
use crate::launcher::auto_start::Event;
use iced::{Task, window};
use rtools_utilities::AutoStartStatus as Status;

impl Launcher {
    pub(super) fn smoke_open_settings(&mut self) -> Task<Msg> {
        self.select_sample_language();
        let main = self.main_window.expect("主窗口已打开");
        assert!(!self.visible && main != self.window);
        let _ = self.update(Msg::Window(
            main,
            iced::Event::Window(window::Event::Unfocused),
        ));
        assert!(self.menu.is_none());
        assert_eq!(self.main_window, Some(main));
        self.update(Msg::Native(desktop::Event::Settings))
    }

    pub(super) fn smoke_auto_start(&mut self, page: &str) -> Task<Msg> {
        assert!(self.smoke.is_some() && self.section == Section::Settings);
        let main = self.main_window.expect("设置窗口已打开");
        let focus = Msg::Window(main, iced::Event::Window(window::Event::Focused));
        match page {
            "startup-on" => {
                assert_eq!(self.auto_start.status, Some(Ok(Status::Disabled)));
                let work = self.update(Msg::AutoStart(Event::Set(true)));
                assert!(rtools_store::load().settings.launch_at_login);
                work
            }
            "startup-blocked" => {
                self.auto_start.status = Some(Ok(Status::RequiresApproval));
                let work = self.update(focus);
                assert!(!self.state.settings.launch_at_login);
                assert!(rtools_store::load().settings.launch_at_login);
                work
            }
            "startup-error" => {
                self.auto_start.status =
                    Some(Err("同名启动项已指向其他程序，请先在系统设置中检查".into()));
                self.update(focus)
            }
            "startup-off" => {
                self.auto_start.status = Some(Ok(Status::RequiresApproval));
                let _ = self.update(focus);
                let work = self.update(Msg::AutoStart(Event::Set(false)));
                assert_eq!(self.auto_start.status, Some(Ok(Status::Disabled)));
                assert!(!rtools_store::load().settings.launch_at_login);
                work
            }
            _ => unreachable!("unknown startup sample"),
        }
    }
}
