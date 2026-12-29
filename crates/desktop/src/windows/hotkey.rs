use super::{DESKTOP, Desktop, Event, HOTKEY_ID};
use rtools_i18n::trf;
use std::{io, ptr::null};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy)]
pub(super) enum Shortcut {
    Disabled,
    CtrlSpace,
    DoubleAlt(HHOOK),
}

impl Desktop {
    pub(super) fn configure(&self, hwnd: HWND, double_alt: bool) -> Result<(), String> {
        if std::env::var_os("RTOOLS_NO_HOTKEYS").as_deref() == Some("1".as_ref()) {
            return Ok(());
        }
        let next = match (double_alt, self.shortcut.get()) {
            (true, Shortcut::DoubleAlt(_)) | (false, Shortcut::CtrlSpace) => return Ok(()),
            (true, _) => {
                // A modifier alone is not a RegisterHotKey chord. We observe
                // only tap timing and always pass input to the rest of the chain.
                let hook = unsafe {
                    SetWindowsHookExW(
                        WH_KEYBOARD_LL,
                        Some(alt_observer),
                        GetModuleHandleW(null()),
                        0,
                    )
                };
                if hook.is_null() {
                    let error = io::Error::last_os_error();
                    return Err(trf!("无法监听双击 Alt：{}", error));
                }
                Shortcut::DoubleAlt(hook)
            }
            (false, _) => {
                // SAFETY: hwnd belongs to this thread and is valid until WM_DESTROY.
                let ok = unsafe {
                    RegisterHotKey(hwnd, HOTKEY_ID, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.into())
                };
                if ok == 0 {
                    let error = io::Error::last_os_error();
                    return Err(trf!("无法注册 Ctrl+Space：{}", error));
                }
                Shortcut::CtrlSpace
            }
        };
        // Acquire before releasing: a conflicting binding leaves the old one active.
        self.shortcut.replace(next).release(hwnd);
        self.taps.set(DoubleAlt::default());
        Ok(())
    }
}

impl Shortcut {
    pub(super) fn release(self, hwnd: HWND) {
        // SAFETY: the caller takes this registration out of the active slot first.
        unsafe {
            match self {
                Shortcut::Disabled => {}
                Shortcut::CtrlSpace => {
                    UnregisterHotKey(hwnd, HOTKEY_ID);
                }
                Shortcut::DoubleAlt(hook) => {
                    UnhookWindowsHookEx(hook);
                }
            }
        }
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
            if let Some(d) = cell.get() {
                let mut taps = d.taps.get();
                let wake = taps.update(solo, event.flags & LLKHF_UP == 0, event.time);
                d.taps.set(taps);
                if wake {
                    d.emit(Event::Toggle);
                }
            }
        });
    }
    // SAFETY: always forward unmodified, even for a recognized double tap.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, w, l) }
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
