//! 关于窗口与 WebDAV 预览共用主窗口。自检只注入样例，不连接服务器。
use super::{Launcher, Msg, Section};
use crate::launcher::file_search::Event as Files;
use crate::launcher::{about, storage, webdav::Event};
use iced::{Task, keyboard};

impl Launcher {
    pub(super) fn smoke_settings(&mut self, page: &str) -> Task<Msg> {
        match page {
            "settings" => self.smoke_open_settings(),
            "storage" => self.update(Msg::Storage(storage::Event::Show)),
            "file-sources" => {
                assert!(self.storage.visible);
                let _ = self.update(storage::back());
                assert!(!self.storage.visible);
                assert!(self.index.is_none());
                let _ = self.handle(Msg::FileSearch(Files::Local));
                #[cfg(windows)]
                let _ = self.handle(Msg::FileSearch(Files::Everything));
                let _ = self.handle(Msg::FileSearch(Files::System));
                assert!(self.state.settings.file_search);
                assert!(self.index.is_none() && !self.external_search().enabled());
                self.handle(Msg::FileSearch(Files::Expand))
            }
            "about" => {
                let _ = self.handle(Msg::FileSearch(Files::Expand));
                let _ = self.handle(Msg::FileSearch(Files::Local));
                self.state.settings.search_sources = Default::default();
                let reset = iced::widget::operation::scroll_to(
                    "main-settings",
                    iced::widget::scrollable::AbsoluteOffset { x: 0., y: 0. },
                );

                let task = self.update(about::open());
                assert!(self.about.visible() && self.section == Section::Settings);
                Task::batch([reset, task])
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
