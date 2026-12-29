//! 超级面板的独立快捷键和可选鼠标手势。状态仅由托盘消息线程访问。
use super::{DESKTOP, Event, PanelTrigger};
use std::{cell::Cell, io, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const PANEL_KEY: i32 = 2;
const MODIFIERS: u32 = MOD_ALT | MOD_SHIFT;
const HOLD_MS: u32 = 450;
const DRAG_THRESHOLD: f64 = 6.0;

pub(super) struct Bindings {
    registered: Cell<bool>,
    hook: Cell<HHOOK>,
    trigger: Cell<PanelTrigger>,
    pressed: Cell<Option<Press>>,
}

fn disabled() -> bool {
    std::env::var_os("RTOOLS_NO_HOTKEYS").as_deref() == Some("1".as_ref())
}

impl Bindings {
    pub(super) fn new() -> Self {
        Self {
            registered: Cell::new(false),
            hook: Cell::new(ptr::null_mut()),
            trigger: Cell::new(PanelTrigger::Off),
            pressed: Cell::new(None),
        }
    }

    pub(super) fn register(&self, hwnd: HWND) -> Result<(), &'static str> {
        if disabled() {
            return Ok(());
        }
        // SAFETY: hwnd 属于当前托盘线程，热键使用独立 ID，在 WM_DESTROY 时注销。
        let ok =
            unsafe { RegisterHotKey(hwnd, PANEL_KEY, MODIFIERS | MOD_NOREPEAT, VK_SPACE.into()) };
        if ok == 0 {
            return Err("无法注册 Alt+Shift+空格，可通过托盘菜单打开超级面板");
        }
        self.registered.set(true);
        Ok(())
    }

    pub(super) fn matches(&self, id: WPARAM, keys: LPARAM) -> bool {
        self.registered.get()
            && id == PANEL_KEY as usize
            && keys as u32 >> 16 == u32::from(VK_SPACE)
            && (keys as u32 & 0xffff & !MOD_NOREPEAT) == MODIFIERS
    }

    pub(super) fn configure(&self, trigger: PanelTrigger) -> Result<(), String> {
        if disabled() || trigger == PanelTrigger::Off {
            self.stop_mouse();
            return Ok(());
        }
        if self.hook.get().is_null() {
            // SAFETY: 回调和主模块在消息循环期间一直有效，所有回调都由该线程接收。
            let hook = unsafe {
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(ptr::null()), 0)
            };
            if hook.is_null() {
                return Err(format!(
                    "无法监听超级面板鼠标手势，{}",
                    io::Error::last_os_error()
                ));
            }
            self.hook.set(hook);
        }
        self.pressed.set(None);
        self.trigger.set(trigger);
        Ok(())
    }

    fn stop_mouse(&self) {
        self.trigger.set(PanelTrigger::Off);
        self.pressed.set(None);
        let hook = self.hook.replace(ptr::null_mut());
        if !hook.is_null() {
            // SAFETY: 只释放当前对象成功安装、尚未移除的监听句柄。
            unsafe { UnhookWindowsHookEx(hook) };
        }
    }

    pub(super) fn release(&self, hwnd: HWND) {
        self.stop_mouse();
        if self.registered.replace(false) {
            // SAFETY: hwnd 是注册面板热键的同一个托盘窗口。
            unsafe { UnregisterHotKey(hwnd, PANEL_KEY) };
        }
    }

    fn observe(&self, msg: u32, event: &MSLLHOOKSTRUCT) -> bool {
        if event.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0 {
            self.pressed.set(None);
            return false;
        }
        let (down, up) = match self.trigger.get() {
            PanelTrigger::Off => return false,
            PanelTrigger::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP),
            PanelTrigger::RightHold => (WM_RBUTTONDOWN, WM_RBUTTONUP),
        };
        let (x, y) = (event.pt.x, event.pt.y);
        if msg == down {
            self.pressed.set(Some(Press {
                x,
                y,
                time: event.time,
            }));
            return false;
        }
        let Some(start) = self.pressed.take() else {
            return false;
        };
        // 拖动后即使回到原处也不能唤起。滚轮、其他按键及异常释放一律取消。
        let dx = f64::from(start.x.abs_diff(x));
        let dy = f64::from(start.y.abs_diff(y));
        if dx.hypot(dy) > DRAG_THRESHOLD {
            return false;
        }
        if msg == WM_MOUSEMOVE {
            self.pressed.set(Some(start));
        }
        let elapsed = event.time.wrapping_sub(start.time);
        msg == up
            && match self.trigger.get() {
                PanelTrigger::Middle => elapsed < HOLD_MS,
                PanelTrigger::RightHold => elapsed >= HOLD_MS,
                PanelTrigger::Off => false,
            }
    }
}

#[derive(Clone, Copy)]
struct Press {
    x: i32,
    y: i32,
    time: u32,
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l != 0 {
        // SAFETY: HC_ACTION 时 l 指向当前回调期间有效的 MSLLHOOKSTRUCT，不保存此引用。
        let input = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
        DESKTOP.with(|cell| {
            if let Some(d) = cell.get()
                && d.panel.observe(w as u32, input)
            {
                d.emit(Event::SuperPanel);
            }
        });
    }
    // SAFETY: 始终原样传递，包括触发超级面板的手势，保留其他应用的正常鼠标操作。
    unsafe { CallNextHookEx(ptr::null_mut(), code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::POINT;

    fn input(time: u32, x: i32) -> MSLLHOOKSTRUCT {
        MSLLHOOKSTRUCT {
            pt: POINT { x, y: -100 },
            time,
            ..Default::default()
        }
    }

    #[test]
    fn registered_hotkey_works_independently_of_mouse_and_launcher() {
        let panel = Bindings::new();
        let keys = ((u32::from(VK_SPACE) << 16) | MODIFIERS) as LPARAM;
        assert!(!panel.matches(PANEL_KEY as usize, keys));
        panel.registered.set(true);
        assert!(panel.matches(PANEL_KEY as usize, keys));
        assert!(!panel.matches(super::super::HOTKEY_ID as usize, keys));
        assert!(!panel.matches(PANEL_KEY as usize, keys & !(MOD_SHIFT as LPARAM)));
        assert!(!panel.observe(WM_MBUTTONDOWN, &input(1, 0)));
        assert!(!panel.observe(WM_MBUTTONUP, &input(25, 0)));
    }

    #[test]
    fn hold_needs_release_and_survives_clock_wrap() {
        let panel = Bindings::new();
        panel.trigger.set(PanelTrigger::RightHold);
        assert!(!panel.observe(WM_RBUTTONDOWN, &input(0, 0)));
        assert!(!panel.observe(WM_RBUTTONUP, &input(HOLD_MS - 1, 0)));
        let start = u32::MAX - 25;
        assert!(!panel.observe(WM_RBUTTONDOWN, &input(start, -1)));
        assert!(!panel.observe(WM_MOUSEMOVE, &input(100, -2)));
        assert!(panel.observe(WM_RBUTTONUP, &input(start.wrapping_add(HOLD_MS), 1)));
        assert!(!panel.observe(WM_RBUTTONUP, &input(600, 0)));
    }

    #[test]
    fn middle_click_ignores_drags_chords_wheels_and_injected_input() {
        let panel = Bindings::new();
        panel.trigger.set(PanelTrigger::Middle);
        for msg in [WM_MOUSEWHEEL, WM_LBUTTONDOWN, WM_RBUTTONDOWN] {
            assert!(!panel.observe(WM_MBUTTONDOWN, &input(0, 0)));
            assert!(!panel.observe(msg, &input(25, 0)));
            assert!(!panel.observe(WM_MBUTTONUP, &input(50, 0)));
        }
        let mut diagonal = input(25, 5);
        diagonal.pt.y += 5;
        assert!(!panel.observe(WM_MBUTTONDOWN, &input(0, 0)));
        assert!(!panel.observe(WM_MOUSEMOVE, &diagonal));
        assert!(!panel.observe(WM_MBUTTONUP, &input(50, 0)));
        assert!(!panel.observe(WM_MBUTTONDOWN, &input(0, 0)));
        assert!(!panel.observe(WM_MBUTTONUP, &input(HOLD_MS + 1, 0)));
        let mut injected = input(0, 0);
        injected.flags = LLMHF_INJECTED;
        assert!(!panel.observe(WM_MBUTTONDOWN, &injected));
        assert!(!panel.observe(WM_MBUTTONUP, &input(5, 0)));
        assert!(!panel.observe(WM_MBUTTONDOWN, &input(0, -10)));
        assert!(panel.observe(WM_MBUTTONUP, &input(50, -10)));
    }
}
