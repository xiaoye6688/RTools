//! 超级面板的独立快捷键和可选鼠标手势。状态仅由托盘消息线程访问。
use super::{DESKTOP, Event, PanelTrigger};
use rtools_i18n::{tr, trf};
use std::{cell::Cell, io, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const PANEL_KEY: i32 = 2;
const MODIFIERS: u32 = MOD_ALT | MOD_SHIFT;
const HOLD_MS: u32 = 450;
const DRAG_THRESHOLD: f64 = 6.0;

#[derive(Clone, Copy)]
pub(super) struct Watch {
    pub window: usize,
    pub id: u64,
}

fn outside(rect: RECT, point: POINT) -> bool {
    point.x < rect.left || point.x >= rect.right || point.y < rect.top || point.y >= rect.bottom
}

fn pressed_button(msg: u32) -> bool {
    matches!(
        msg,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    )
}

pub(super) struct Bindings {
    registered: Cell<bool>,
    hook: Cell<HHOOK>,
    trigger: Cell<PanelTrigger>,
    pressed: Cell<Option<Press>>,
    hold_timer: Cell<usize>,
    watch: Cell<Option<Watch>>,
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
            hold_timer: Cell::new(0),
            watch: Cell::new(None),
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
            return Err(tr("无法注册 Alt+Shift+空格，可通过托盘菜单打开超级面板"));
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
        if disabled() || (trigger == PanelTrigger::Off && self.watch.get().is_none()) {
            self.stop_mouse();
            return Ok(());
        }
        self.ensure_mouse()?;
        self.cancel_press();
        self.trigger.set(trigger);
        Ok(())
    }

    fn ensure_mouse(&self) -> Result<(), String> {
        if self.hook.get().is_null() {
            // SAFETY: 回调和主模块在消息循环期间一直有效，所有回调都由该线程接收。
            let hook = unsafe {
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(ptr::null()), 0)
            };
            if hook.is_null() {
                let error = io::Error::last_os_error();
                return Err(trf!("无法监听超级面板鼠标手势，{}", error));
            }
            self.hook.set(hook);
        }
        Ok(())
    }

    pub(super) fn watch(&self, watch: Option<Watch>) {
        self.cancel_press();
        if watch.is_some() {
            if !disabled() && self.ensure_mouse().is_ok() {
                self.watch.set(watch);
            }
        } else {
            self.watch.set(None);
            if self.trigger.get() == PanelTrigger::Off {
                self.stop_mouse();
            }
        }
    }

    fn outside_press(&self, msg: u32, point: POINT) -> Option<u64> {
        if !pressed_button(msg) {
            return None;
        }
        let watch = self.watch.get()?;
        let hwnd = watch.window as HWND;
        let mut rect = RECT::default();
        // SAFETY: 只查询本进程浮窗当前的屏幕坐标。句柄销毁或窗口隐藏时忽略本次事件。
        let visible = unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut rect) != 0 };
        (visible && outside(rect, point)).then_some(watch.id)
    }

    fn stop_mouse(&self) {
        self.watch.set(None);
        self.trigger.set(PanelTrigger::Off);
        self.cancel_press();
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

    fn stop_timer(&self) {
        let id = self.hold_timer.take();
        if id != 0 {
            // SAFETY: 无窗口定时器由当前托盘线程创建，使用系统返回的 ID 注销。
            unsafe { KillTimer(ptr::null_mut(), id) };
        }
    }

    fn cancel_press(&self) {
        self.pressed.set(None);
        self.stop_timer();
    }

    fn schedule_hold(&self, delay: u32) {
        self.stop_timer();
        // SAFETY: 回调在同一消息线程分派，不捕获借用。切换手势或退出时撤销。
        // 如果分配失败，保留按键状态，由松开事件检查本次是否已达到阈值。
        let id = unsafe { SetTimer(ptr::null_mut(), 0, delay, Some(hold_timer)) };
        self.hold_timer.set(id);
    }

    fn on_mouse(&self, msg: u32, event: &MSLLHOOKSTRUCT) -> bool {
        let fire = self.observe(msg, event);
        if self.trigger.get() == PanelTrigger::RightHold {
            if self.pressed.get().is_none() {
                self.stop_timer();
            } else if msg == WM_RBUTTONDOWN {
                self.schedule_hold(HOLD_MS);
            }
        }
        fire
    }

    fn on_timer(&self, id: usize, now: u32) -> bool {
        // KillTimer 不会清除已经在消息队列中的旧通知，ID 也可能被系统复用。
        if id == 0 || self.hold_timer.get() != id {
            return false;
        }
        let Some(start) = self.pressed.get() else {
            self.stop_timer();
            return false;
        };
        let elapsed = now.wrapping_sub(start.time);
        if elapsed > i32::MAX as u32 {
            // 上次手势的时间戳早于当前按下，保留当前计时器。
            return false;
        }
        if elapsed < HOLD_MS {
            self.schedule_hold(HOLD_MS - elapsed);
            return false;
        }
        // 消费当前按下记录，之后的松开不能再次触发或收起面板。
        self.cancel_press();
        true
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

unsafe extern "system" fn hold_timer(_: HWND, _: u32, id: usize, now: u32) {
    DESKTOP.with(|cell| {
        if let Some(d) = cell.get()
            && d.panel.on_timer(id, now)
        {
            d.trigger_panel();
        }
    });
}

fn dispatch_mouse(d: &super::Desktop, message: u32, input: &MSLLHOOKSTRUCT) {
    if let Some(id) = d.panel.outside_press(message, input.pt) {
        // 外部按下只触发收起，不能在中键松开时马上又弹出。
        d.panel.cancel_press();
        d.emit(Event::OutsidePanel(id));
    } else if d.panel.on_mouse(message, input) {
        d.trigger_panel();
    }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l != 0 {
        // SAFETY: HC_ACTION 时 l 指向当前回调期间有效的 MSLLHOOKSTRUCT，不保存此引用。
        let input = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
        DESKTOP.with(|cell| {
            if let Some(d) = cell.get() {
                dispatch_mouse(d, w as u32, input);
            }
        });
    }
    // SAFETY: 始终原样传递，包括触发超级面板的手势，保留其他应用的正常鼠标操作。
    unsafe { CallNextHookEx(ptr::null_mut(), code, w, l) }
}

#[cfg(test)]
mod tests;
