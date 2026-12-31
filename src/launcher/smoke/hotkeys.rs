//! 只在隔离目录回放编辑器消息，验证重复组合冲突、保存与恢复，无需注册全局快捷键。
use super::{Launcher, Msg, Section};
use crate::launcher::hotkeys::{Event, Target};
use iced::{
    Task,
    keyboard::{
        self, Key, Location, Modifiers,
        key::{Code, Physical},
    },
};

impl Launcher {
    pub(super) fn smoke_hotkeys(&mut self, page: &str) -> Task<Msg> {
        assert!(self.smoke.is_some() && self.section == Section::Settings);
        match page {
            "hotkey-editor" => {
                let _ = self.update(crate::launcher::about::close());
                assert!(!self.about.visible());
                let _ = self.edit_hotkey(Event::Begin(Target::Search));
                let key = Key::Character("k".into());
                self.update(Msg::Window(
                    self.main_window.unwrap(),
                    iced::Event::Keyboard(keyboard::Event::KeyPressed {
                        key: key.clone(),
                        modified_key: key,
                        physical_key: Physical::Code(Code::KeyK),
                        modifiers: Modifiers::ALT | Modifiers::SHIFT,
                        location: Location::Standard,
                        text: None,
                        repeat: false,
                    }),
                ))
            }
            "hotkey-conflict" => {
                let _ = self.edit_hotkey(Event::Save);
                assert_eq!(rtools_store::load().settings.search_hotkey, "Alt+Shift+K");
                let _ = self.edit_hotkey(Event::Begin(Target::Panel));
                let _ = self.edit_hotkey(Event::Input("Alt+Shift+K".parse().unwrap()));
                let task = self.edit_hotkey(Event::Save);
                assert!(self.notice.is_some() && self.editing_key.is_some());
                assert!(self.state.settings.panel_hotkey.is_empty());
                task
            }
            "hotkey-custom" => {
                let _ = self.edit_hotkey(Event::Input("Ctrl+Shift+P".parse().unwrap()));
                let task = self.edit_hotkey(Event::Save);
                assert_eq!(rtools_store::load().settings.panel_hotkey, "Ctrl+Shift+P");
                assert!(self.editing_key.is_none() && self.notice.is_none());
                task
            }
            "hotkey-reset" => {
                let _ = self.edit_hotkey(Event::Reset(Target::Panel));
                let _ = self.edit_hotkey(Event::Reset(Target::Search));
                assert!(!self.state.settings.double_alt);
                let _ = self.edit_hotkey(Event::ToggleDouble);
                assert!(rtools_store::load().settings.double_alt);
                let task = self.edit_hotkey(Event::ToggleDouble);
                let saved = rtools_store::load().settings;
                assert!(!saved.double_alt && saved.search_hotkey.is_empty());
                assert_eq!(
                    crate::launcher::hotkeys::configured(&saved).search,
                    Some(rtools_desktop::KeyChord::SEARCH)
                );
                task
            }
            _ => unreachable!("未知的快捷键自检页面"),
        }
    }
}
