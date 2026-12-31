//! 组合键和双击 Alt 共用托盘线程，更新时先注册全部新键，再释放停用的键。
use super::{DESKTOP, Desktop, Event, Hotkeys, LaunchMode};
use crate::KeyChord;
use rtools_i18n::tr;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

mod registration;
use registration::Registrar;
pub(super) use registration::{Shortcut, Target};

pub(super) fn disabled() -> bool {
    std::env::var_os("RTOOLS_NO_HOTKEYS").as_deref() == Some("1".as_ref())
}

fn conflict() -> &'static str {
    tr("快捷键已被占用，请在设置中更换组合键")
}

impl Desktop {
    pub(super) fn install_hotkeys(&self, hwnd: HWND, keys: Hotkeys, mode: LaunchMode) {
        if disabled() {
            return;
        }
        let initial = Shortcut::install(keys, &mut Broker(hwnd));
        self.shortcut.set(initial);
        if !initial.complete(keys) {
            self.emit(Event::PanelError(conflict()));
            if !initial.has_search() && mode == LaunchMode::Interactive {
                self.emit(Event::Show);
            }
        }
    }

    pub(super) fn configure(&self, hwnd: HWND, keys: Hotkeys) -> Result<(), String> {
        if disabled() {
            return Ok(());
        }
        let next = self
            .shortcut
            .get()
            .replace(keys, &mut Broker(hwnd))
            .ok_or_else(|| conflict().to_owned())?;
        self.shortcut.set(next);
        self.taps.set(DoubleAlt::default());
        Ok(())
    }
}

fn modifiers(key: KeyChord) -> u32 {
    let mut mask = 0;
    for (enabled, flag) in [
        (key.ctrl, MOD_CONTROL),
        (key.shift, MOD_SHIFT),
        (key.alt, MOD_ALT),
        (key.meta, MOD_WIN),
    ] {
        if enabled {
            mask |= flag;
        }
    }
    mask
}

struct Broker(HWND);

impl Registrar for Broker {
    fn register(&mut self, id: i32, key: KeyChord) -> bool {
        // SAFETY: 托盘线程的窗口有效到 WM_DESTROY，ID 与该窗口已有注册不重复。
        unsafe { RegisterHotKey(self.0, id, modifiers(key) | MOD_NOREPEAT, key.key.into()) != 0 }
    }

    fn unregister(&mut self, id: i32) {
        // SAFETY: 只注销当前托盘线程在该窗口上成功注册且不再使用的键。
        unsafe { UnregisterHotKey(self.0, id) };
    }

    fn listen(&mut self) -> HHOOK {
        // SAFETY: 回调和模块在托盘线程存活期间有效，退出或取消双击时释放。
        unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(alt_observer),
                GetModuleHandleW(null()),
                0,
            )
        }
    }

    fn unhook(&mut self, hook: HHOOK) {
        // SAFETY: 仅释放本线程已经成功安装、尚未卸载的监听句柄。
        unsafe { UnhookWindowsHookEx(hook) };
    }
}

/// No key history is retained. A non-Alt key or a modifier chord breaks the
/// sequence. KBDLLHOOKSTRUCT::time is a wrapping millisecond counter.
#[derive(Default, Clone, Copy)]
pub(super) struct DoubleAlt {
    pressed: Option<u32>,
    previous_release: Option<u32>,
}

impl DoubleAlt {
    fn update(&mut self, solo_alt: bool, down: bool, now: u32) -> bool {
        if !solo_alt {
            *self = Self::default();
        } else if down {
            self.pressed.get_or_insert(now);
        } else if let Some(started) = self.pressed.take() {
            let last = self.previous_release.take();
            if now.wrapping_sub(started) <= 260 {
                if last.is_some_and(|time| now.wrapping_sub(time) <= 400) {
                    return true;
                }
                self.previous_release = Some(now);
            }
        }
        false
    }
}

unsafe extern "system" fn alt_observer(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l != 0 {
        // SAFETY: WH_KEYBOARD_LL passes this structure for HC_ACTION only.
        let event = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        let solo = matches!(event.vkCode as u16, VK_LMENU | VK_RMENU | VK_MENU)
            && event.flags & LLKHF_INJECTED == 0
            && ![VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN]
                .iter()
                .any(|&key| unsafe { GetAsyncKeyState(key.into()) } < 0);
        DESKTOP.with(|cell| {
            if let Some(d) = cell.get()
                && d.shortcut.get().observes_alt()
            {
                let mut taps = d.taps.get();
                let wake = taps.update(solo, event.flags & LLKHF_UP == 0, event.time);
                d.taps.set(taps);
                if wake {
                    // 低级钩子返回前系统尚未更新 Alt 状态。让托盘线程在回调
                    // 返回后再通知界面，防止窗口显示与原窗口处理松键争抢焦点。
                    let posted = super::HANDLE.get().is_some_and(|broker| {
                        // SAFETY: 只向本进程的托盘窗口投递无指针消息。
                        unsafe { PostMessageW(broker.hwnd as HWND, super::ALT_RELEASED, 0, 0) != 0 }
                    });
                    if !posted {
                        d.emit(Event::Toggle);
                    }
                }
            }
        });
    }
    // SAFETY: always forward unmodified, even for a recognized double tap.
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::DoubleAlt;

    fn tap(s: &mut DoubleAlt, now: u32) -> bool {
        assert!(!s.update(true, true, now));
        s.update(true, false, now.wrapping_add(50))
    }

    #[test]
    fn second_release_toggles_once_even_when_counter_wraps() {
        let mut s = DoubleAlt::default();
        assert!(!tap(&mut s, u32::MAX - 100));
        assert!(tap(&mut s, 10));
        assert!(!tap(&mut s, 120));
        assert!(tap(&mut s, 320));
    }

    #[test]
    fn shortcut_or_hold_cancels_pending_tap() {
        let mut s = DoubleAlt::default();
        assert!(!tap(&mut s, 0));
        assert!(!s.update(true, true, 90));
        assert!(!s.update(false, true, 110));
        assert!(!s.update(true, false, 130));
        assert!(!tap(&mut s, 180));
        assert!(!s.update(true, true, 250));
        assert!(!s.update(true, true, 500)); // repeated Down does not restart the hold
        assert!(!s.update(true, false, 540));
        assert!(!tap(&mut s, 600));
        assert!(!tap(&mut s, 1100));
    }
}
