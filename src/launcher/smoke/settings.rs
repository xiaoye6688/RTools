//! 关于窗口与 WebDAV 预览共用主窗口。自检只注入样例，不连接服务器。
use super::{Launcher, Msg, Section};
use crate::launcher::{about, webdav::Event};
use iced::{Task, keyboard};

impl Launcher {
    pub(super) fn smoke_settings(&mut self, page: &str) -> Task<Msg> {
        match page {
            "settings" => self.smoke_open_settings(),
            "about" => {
                let task = self.update(about::open());
                assert!(self.about.visible() && self.section == Section::Settings);
                task
            }
            "webdav" => {
                let main = self.main_window.expect("设置窗口已打开");
                let key = keyboard::Key::Named(keyboard::key::Named::Escape);
                let _ = self.update(Msg::Window(
                    main,
                    iced::Event::Keyboard(keyboard::Event::KeyPressed {
                        key: key.clone(),
                        modified_key: key,
                        physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
                        location: keyboard::Location::Standard,
                        modifiers: keyboard::Modifiers::empty(),
                        text: None,
                        repeat: false,
                    }),
                ));
                assert!(!self.about.visible());
                self.update(Msg::WebDav(Event::Expand(true)))
            }
            "webdav-preview" => self.update(Msg::WebDav(Event::PreviewSample)),
            "settings-import" => self.update(Msg::WebDav(Event::ImportSample)),
            _ => unreachable!("仅处理设置页样例"),
        }
    }
}
