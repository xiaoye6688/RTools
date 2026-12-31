//! Carbon 只注册当前需要的组合键。切换两个动作时复用仍有效的注册，避免重新抢占。

use super::{DESKTOP, Event, Hotkeys, hotkeys_disabled, option_key};
use crate::KeyChord;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use objc2::DefinedClass;
use rtools_i18n::tr;
use std::sync::mpsc::Sender;

fn conflict() -> &'static str {
    tr("快捷键已被占用，请在设置中更换组合键")
}

fn native_key(chord: KeyChord) -> Result<HotKey, &'static str> {
    if !chord.valid() {
        return Err(conflict());
    }
    // 共用配置中的 Meta 在 macOS 上是 Command。其余名称与 global-hotkey 一致。
    chord
        .to_string()
        .replace("Meta+", "Cmd+")
        .parse()
        .map_err(|_| conflict())
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Bindings {
    search: Option<HotKey>,
    panel: Option<HotKey>,
}

impl Bindings {
    fn requested(hotkeys: Hotkeys) -> Result<Self, &'static str> {
        if hotkeys.search == Some(hotkeys.panel)
            || (hotkeys.search.is_none() && !hotkeys.double_alt)
        {
            return Err(conflict());
        }
        Ok(Self {
            search: hotkeys.search.map(native_key).transpose()?,
            panel: Some(native_key(hotkeys.panel)?),
        })
    }

    fn for_change(self, previous: Hotkeys, next: Hotkeys) -> Result<Self, &'static str> {
        let mut desired = Self::requested(next)?;
        if previous != next {
            // 旧配置可能有两项都冲突。允许先修一项，再修另一项。
            if self.panel.is_none() && previous.panel == next.panel {
                desired.panel = None;
            }
            // 关闭双击 Option 时，必须确保搜索组合键可用。
            if self.search.is_none()
                && previous.search == next.search
                && (!previous.double_alt || next.double_alt)
            {
                desired.search = None;
            }
        }
        Ok(desired)
    }

    fn command(self, id: u32, state: HotKeyState) -> Option<Event> {
        if state != HotKeyState::Pressed {
            return None;
        }
        if self.panel.is_some_and(|key| key.id() == id) {
            Some(Event::SuperPanel)
        } else if self.search.is_some_and(|key| key.id() == id) {
            Some(Event::Toggle)
        } else {
            None
        }
    }

    fn additions(self, old: Self) -> impl Iterator<Item = HotKey> {
        [self.search, self.panel]
            .into_iter()
            .flatten()
            .filter(move |key| old.search != Some(*key) && old.panel != Some(*key))
    }

    fn replace(
        &mut self,
        next: Self,
        mut register: impl FnMut(HotKey) -> bool,
        mut unregister: impl FnMut(HotKey),
    ) -> Result<(), &'static str> {
        let mut added = Vec::new();
        for key in next.additions(*self) {
            if !register(key) {
                // 可能是第二项冲突。只撤销本次取得的注册，旧映射和旧快捷键仍然有效。
                added.into_iter().for_each(unregister);
                return Err(conflict());
            }
            added.push(key);
        }
        for key in self.additions(next) {
            unregister(key);
        }
        *self = next;
        Ok(())
    }
}

fn dispatch(event: GlobalHotKeyEvent) {
    // 进程级回调只安装一次，按当前实例实际注册的动作分发，忽略已解绑的延迟事件。
    DESKTOP.with(|state| {
        if let Ok(desktop) = state.try_borrow()
            && let Some(desktop) = desktop.as_ref()
            && let Some(action) = desktop.shortcuts.active.command(event.id(), event.state())
        {
            option_key::reset();
            let _ = desktop.target.ivars().tx.send(action);
        }
    });
}

#[derive(Default)]
pub(super) struct Shortcuts {
    manager: Option<GlobalHotKeyManager>,
    active: Bindings,
}

impl Shortcuts {
    pub(super) fn install(tx: &Sender<Event>, hotkeys: Hotkeys) -> Self {
        let mut shortcuts = Self::default();
        if hotkeys_disabled() {
            return shortcuts;
        }
        GlobalHotKeyEvent::set_event_handler(Some(dispatch));
        if let Err(reason) = shortcuts.register_available(hotkeys) {
            let _ = tx.send(Event::PanelError(reason));
        }
        shortcuts
    }

    // 启动时没有旧配置可退回。若一项已被其他应用占用，另一项仍应可用。
    fn register_available(&mut self, hotkeys: Hotkeys) -> Result<(), &'static str> {
        let requested = Bindings::requested(hotkeys)?;
        let manager = GlobalHotKeyManager::new().map_err(|_| conflict())?;
        self.active.search = requested
            .search
            .filter(|key| manager.register(*key).is_ok());
        self.active.panel = requested.panel.filter(|key| manager.register(*key).is_ok());
        self.manager = Some(manager);
        if self.active != requested {
            return Err(conflict());
        }
        Ok(())
    }

    pub(super) fn replace(&mut self, previous: Hotkeys, hotkeys: Hotkeys) -> Result<(), String> {
        let next = self.active.for_change(previous, hotkeys)?;
        let manager = match &self.manager {
            Some(manager) => manager,
            None => self
                .manager
                .insert(GlobalHotKeyManager::new().map_err(|_| conflict())?),
        };
        self.active.replace(
            next,
            |key| manager.register(key).is_ok(),
            |key| {
                // 注销失败的系统事件也不会命中新的动作表。
                let _ = manager.unregister(key);
            },
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
