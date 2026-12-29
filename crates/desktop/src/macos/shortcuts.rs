//! 通过 Carbon 注册两组独立快捷键。两个注册结果分别处理，任一被占用时保留另一个。

use super::{DESKTOP, Event, hotkeys_disabled, option_key};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use objc2::DefinedClass;
use rtools_i18n::{tr, trf};
use std::sync::mpsc::Sender;

fn search_key() -> HotKey {
    HotKey::new(Some(Modifiers::ALT), Code::Space)
}

fn panel_key() -> HotKey {
    HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::Space)
}

fn command(id: u32, state: HotKeyState) -> Option<Event> {
    if state != HotKeyState::Pressed {
        return None;
    }
    if id == panel_key().id() {
        Some(Event::SuperPanel)
    } else if id == search_key().id() {
        Some(Event::Toggle)
    } else {
        None
    }
}

fn dispatch(event: GlobalHotKeyEvent) {
    let Some(action) = command(event.id(), event.state()) else {
        return;
    };
    option_key::reset();
    // 进程级回调只安装一次。每次使用当前实例的通道，避免退出后仍持有旧发送端。
    DESKTOP.with(|state| {
        if let Ok(desktop) = state.try_borrow()
            && let Some(desktop) = desktop.as_ref()
        {
            let _ = desktop.target.ivars().tx.send(action);
        }
    });
}

#[derive(Default)]
pub(super) struct Shortcuts {
    manager: Option<GlobalHotKeyManager>,
    search_registered: bool,
}

impl Shortcuts {
    pub(super) fn install(tx: &Sender<Event>) -> Self {
        let mut shortcuts = Self::default();
        if hotkeys_disabled() {
            return shortcuts;
        }
        GlobalHotKeyEvent::set_event_handler(Some(dispatch));
        if let Err(e) = shortcuts.register_search() {
            eprintln!("{}", trf!("注册 Option+空格失败：{}", e));
        }
        if shortcuts.register(panel_key()).is_err() {
            let _ = tx.send(Event::PanelError(tr(
                "未能注册 Option+Shift+空格，请检查快捷键冲突或从菜单栏打开超级面板。",
            )));
        }
        shortcuts
    }

    pub(super) fn register_search(&mut self) -> Result<(), String> {
        if !self.search_registered {
            self.register(search_key())?;
            self.search_registered = true;
        }
        Ok(())
    }

    fn register(&mut self, key: HotKey) -> Result<(), String> {
        let manager = match &self.manager {
            Some(manager) => manager,
            None => self
                .manager
                .insert(GlobalHotKeyManager::new().map_err(|e| e.to_string())?),
        };
        manager.register(key).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_and_launcher_have_independent_press_events() {
        let panel = panel_key().id();
        let search = search_key().id();
        assert_eq!(
            command(panel, HotKeyState::Pressed),
            Some(Event::SuperPanel)
        );
        assert_eq!(command(search, HotKeyState::Pressed), Some(Event::Toggle));
        assert_eq!(command(panel, HotKeyState::Released), None);
        assert_eq!(command(search, HotKeyState::Released), None);
        assert_eq!(command(0, HotKeyState::Pressed), None);
    }
}
