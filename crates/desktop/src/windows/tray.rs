use super::{Desktop, Event, NOTIFY_ICON, wide};
use rtools_i18n::tr;
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const RETRY_TIMER: usize = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const OPEN: usize = 1;
const SETTINGS: usize = 2;
const EXIT: usize = 3;
const MAIN: usize = 4;
const SUPER_PANEL: usize = 5;
const ICON: &[u8] = include_bytes!("../../../../assets/icon.ico");

/// Extract the best tray frame from the embedded multi-resolution ICO.
/// CreateIconFromResourceEx expects one DWORD-aligned image, not the ICO header.
fn icon_frame(data: &[u8]) -> Option<&[u8]> {
    if data.get(0..4)? != [0, 0, 1, 0] {
        return None;
    }
    let entries = u16::from_le_bytes(data.get(4..6)?.try_into().ok()?) as usize;
    let frame = data[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(entries)
        .min_by_key(|entry| entry[0].abs_diff(32))?;
    let len = u32::from_le_bytes(frame[8..12].try_into().ok()?) as usize;
    let off = u32::from_le_bytes(frame[12..16].try_into().ok()?) as usize;
    data.get(off..off.checked_add(len)?)
        .filter(|bytes| !bytes.is_empty())
}

fn create_icon() -> HICON {
    let Some(frame) = icon_frame(ICON) else {
        return null_mut();
    };
    let mut words = vec![0u32; frame.len().div_ceil(4)];
    // SAFETY: the allocation is DWORD-aligned and has at least frame.len() bytes.
    unsafe {
        let bytes = words.as_mut_ptr().cast::<u8>();
        std::ptr::copy_nonoverlapping(frame.as_ptr(), bytes, frame.len());
        CreateIconFromResourceEx(bytes, frame.len() as u32, 1, 0x30000, 0, 0, LR_DEFAULTCOLOR)
    }
}

pub(super) struct Tray {
    icon: HICON,
    tip: [u16; 128],
    taskbar_created: u32,
    modern: Cell<bool>,
    retries: Cell<u8>,
}

impl Tray {
    pub(super) fn new(title: &str) -> Self {
        let mut tip = [0; 128];
        for (to, from) in tip[..127].iter_mut().zip(wide(title)) {
            *to = from;
        }
        Self {
            icon: create_icon(),
            tip,
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            modern: Cell::new(false),
            retries: Cell::new(0),
        }
    }

    fn data(&self, hwnd: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: NOTIFY_ICON,
            hIcon: if self.icon.is_null() {
                unsafe { LoadIconW(null_mut(), IDI_APPLICATION) }
            } else {
                self.icon
            },
            szTip: self.tip,
            ..Default::default()
        }
    }

    pub(super) fn should_install(&self, msg: u32, w: WPARAM) -> bool {
        if msg != 0 && msg == self.taskbar_created {
            self.retries.set(0);
            return true;
        }
        msg == WM_TIMER && w == RETRY_TIMER
    }

    pub(super) fn install(&self, hwnd: HWND) {
        let mut data = self.data(hwnd);
        // SAFETY: Shell_NotifyIcon copies the payload synchronously; we own
        // the icon until after it has been removed from the notification area.
        unsafe {
            KillTimer(hwnd, RETRY_TIMER);
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                // At sign-in Explorer may not yet have created its tray.
                if self.retries.get() < 10 {
                    self.retries.set(self.retries.get() + 1);
                    SetTimer(hwnd, RETRY_TIMER, 1_000, None);
                }
                return;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.modern
                .set(Shell_NotifyIconW(NIM_SETVERSION, &data) != 0);
        }
    }

    pub(super) fn remove(&self, hwnd: HWND) {
        unsafe {
            KillTimer(hwnd, RETRY_TIMER);
            Shell_NotifyIconW(NIM_DELETE, &self.data(hwnd));
        }
    }

    pub(super) fn on_click(&self, desktop: &Desktop, hwnd: HWND, l: LPARAM) {
        match (self.modern.get(), (l & 0xffff) as u32) {
            (true, NIN_SELECT | NIN_KEYSELECT) | (false, WM_LBUTTONUP) => desktop.emit(Event::Show),
            (true, WM_CONTEXTMENU) | (false, WM_RBUTTONUP) => {
                if let Some(event) = popup(hwnd) {
                    desktop.emit(event);
                } else {
                    unsafe { Shell_NotifyIconW(NIM_SETFOCUS, &self.data(hwnd)) };
                }
            }
            _ => {}
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if !self.icon.is_null() {
            unsafe { DestroyIcon(self.icon) };
        }
    }
}

fn popup(hwnd: HWND) -> Option<Event> {
    // SAFETY: menu commands are synchronous; the only owned resource here is
    // the temporary HMENU, destroyed immediately when tracking ends.
    unsafe {
        let mut point = POINT::default();
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (id, label) in [
            (MAIN, tr("打开主窗口")),
            (OPEN, tr("快捷搜索")),
            (SUPER_PANEL, tr("超级面板")),
            (SETTINGS, tr("设置")),
            (EXIT, tr("退出 RTools")),
        ] {
            if id == EXIT {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            // 每次打开时读取当前显示语言。AppendMenuW 在返回前复制 UTF-16 菜单文本。
            let title = wide(label);
            AppendMenuW(menu, MF_STRING, id, title.as_ptr());
        }
        let source = crate::SelectionSource::capture();
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match command as usize {
            MAIN => Some(Event::Main),
            OPEN => Some(Event::Show),
            SUPER_PANEL => {
                if let Some(source) = source {
                    source.restore_after_menu(hwnd);
                    Some(Event::PanelFrom(source))
                } else {
                    Some(Event::SuperPanel)
                }
            }
            SETTINGS => Some(Event::Settings),
            EXIT => Some(Event::Quit),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_icon_has_a_32_pixel_png_frame() {
        let frame = icon_frame(ICON).expect("embedded ICO");
        assert!(frame.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(frame[16..20], 32u32.to_be_bytes());
        assert!(icon_frame(&ICON[..25]).is_none());
        assert!(icon_frame(&[]).is_none());
    }
}
