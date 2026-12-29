//! Win32 tray, activation and instance routing. The notification window lives on
//! its own message loop so the launch shortcut works while Iced is hidden.

mod hotkey;
mod panel;
mod placement;
mod tray;

pub use placement::{hide, launcher_is_tool_window, resize, show, show_panel};

use super::{Event, PanelTrigger};
use hotkey::{DoubleAlt, Shortcut};
use rtools_i18n::{tr, trf};
use std::{
    cell::{Cell, OnceCell},
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

// 兼容旧预览版的单实例互斥锁和通知窗口，避免并发写入同一份数据。
const CLASS: *const u16 = w!("ZTools.Rust.Desktop.Broker");
const ACTIVATE: u32 = WM_APP + 1;
const NOTIFY_ICON: u32 = WM_APP + 2;
const COMMAND: u32 = WM_APP + 3;
const HOTKEY_ID: i32 = 1;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Desktop {
    events: mpsc::Sender<Event>,
    commands: mpsc::Receiver<Command>,
    shortcut: Cell<Shortcut>,
    taps: Cell<DoubleAlt>,
    panel: panel::Bindings,
    tray: tray::Tray,
}

thread_local! {
    // All callbacks run on the owning thread, including WH_KEYBOARD_LL.
    // A popup menu can nest the message loop, so never borrow mutable state
    // across a call to user32.
    static DESKTOP: OnceCell<Desktop> = const { OnceCell::new() };
}

enum Command {
    ChangeShortcut(bool, mpsc::Sender<Result<(), String>>),
    PanelTrigger(PanelTrigger, mpsc::Sender<Result<(), String>>),
    WatchPanel(Option<panel::Watch>),
    Stop(mpsc::Sender<()>),
}

struct Handle {
    hwnd: usize,
    commands: mpsc::Sender<Command>,
}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// Starts the desktop services once. A second launch asks the first process to
/// show its launcher and returns "already-running".
pub fn start(title: &str, double_alt: bool) -> Result<mpsc::Receiver<Event>, String> {
    let mutex = instance_lock()?;
    // The tray can create the process's first HWND before winit initializes.
    // An explicit application manifest (if present) takes precedence.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (events, receiver) = mpsc::channel();
    let (commands, requests) = mpsc::channel();
    let (ready, created) = mpsc::channel();
    let title = title.to_owned();
    thread::Builder::new()
        .name("rtools-desktop".into())
        .spawn(move || {
            let _instance_lock = mutex;
            let window = create_broker();
            if window.is_null() {
                let _ = ready.send(Err(io::Error::last_os_error().to_string()));
                return;
            }
            let tray = tray::Tray::new(&title);
            DESKTOP.with(|cell| {
                let desktop = cell.get_or_init(|| Desktop {
                    events,
                    commands: requests,
                    shortcut: Cell::new(Shortcut::Disabled),
                    taps: Cell::default(),
                    panel: panel::Bindings::new(),
                    tray,
                });
                desktop.tray.install(window);
                if let Err(reason) = desktop.panel.register(window) {
                    desktop.emit(Event::PanelError(reason));
                }
                if let Err(reason) = desktop.configure(window, double_alt) {
                    eprintln!("{}", trf!("启动快捷键不可用：{}", reason));
                    if !double_alt || desktop.configure(window, false).is_err() {
                        // Keep the tray and second-launch path working even if
                        // another program already owns the shortcut.
                        desktop.emit(Event::Show);
                    }
                }
            });
            let _ = ready.send(Ok(window as usize));
            let mut message = MSG::default();
            // SAFETY: the notification window and queue belong to this thread.
            unsafe {
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                if IsWindow(window) != 0 {
                    DestroyWindow(window);
                }
                UnregisterClassW(CLASS, GetModuleHandleW(null()));
            }
        })
        .map_err(|e| e.to_string())?;
    let hwnd = created.recv().map_err(|e| e.to_string())??;
    HANDLE
        .set(Handle { hwnd, commands })
        .map_err(|_| "already-running".to_string())?;
    Ok(receiver)
}

/// Change the shortcut on its owning message thread. If registration fails
/// the old shortcut remains active.
pub fn set_double_alt(enabled: bool) -> Result<(), String> {
    let (ack, result) = mpsc::channel();
    dispatch(Command::ChangeShortcut(enabled, ack))?;
    result
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| tr("切换快捷键未收到响应").to_owned())?
}

/// 在托盘线程切换超级面板的鼠标手势。监听安装失败时保留原设置和键盘快捷键。
pub fn set_panel_trigger(trigger: PanelTrigger) -> Result<(), String> {
    let (ack, result) = mpsc::channel();
    dispatch(Command::PanelTrigger(trigger, ack))?;
    result
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| tr("切换超级面板手势未收到响应").to_owned())?
}

/// 在超级面板显示期间捕获外部按下。传入 None 停止观察，选择关闭手势时也适用。
/// 仅由 UI 线程调用。桌面服务不可用时仍保留窗口自身的失焦处理。
pub fn watch_panel(title: &str, session: Option<u64>) {
    let watch = session.and_then(|id| {
        placement::launcher_window(title).map(|window| panel::Watch {
            window: window as usize,
            id,
        })
    });
    let _ = dispatch(Command::WatchPanel(watch));
}

/// Remove the notification icon and release the hotkey before exiting.
pub fn stop() {
    let (ack, done) = mpsc::channel();
    if dispatch(Command::Stop(ack)).is_ok() {
        let _ = done.recv_timeout(Duration::from_secs(1));
    }
}

fn dispatch(command: Command) -> Result<(), String> {
    let handle = HANDLE.get().ok_or_else(|| tr("桌面服务未启动"))?;
    handle.commands.send(command).map_err(|e| e.to_string())?;
    // The message carries no pointers or command arguments: only the local
    // channel can authorize a shortcut change or a shutdown.
    if unsafe { PostMessageW(handle.hwnd as HWND, COMMAND, 0, 0) } == 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    Ok(())
}

fn instance_lock() -> Result<OwnedHandle, String> {
    // SAFETY: a non-null mutex handle is closed by OwnedHandle. Its lifetime
    // spans the message loop, with the name scoped to the interactive session.
    unsafe {
        let mutex = CreateMutexW(null(), 0, w!("Local\\ZTools.Rust.Desktop.Instance"));
        if mutex.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let mutex = OwnedHandle::from_raw_handle(mutex);
        if !existing {
            return Ok(mutex);
        }
        // A concurrent first launch may still be creating the window.
        for _ in 0..40 {
            let hwnd = FindWindowW(CLASS, null());
            if !hwnd.is_null() {
                let mut owner = 0;
                GetWindowThreadProcessId(hwnd, &mut owner);
                if owner != 0 {
                    AllowSetForegroundWindow(owner);
                }
                if PostMessageW(hwnd, ACTIVATE, 0, 0) != 0 {
                    return Err("already-running".into());
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
    Err(tr("已有 RTools 进程，但其托盘窗口未就绪").into())
}

fn create_broker() -> HWND {
    // A hidden top-level window receives TaskbarCreated after Explorer restarts.
    // SAFETY: the window class name and callback have static lifetimes.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return null_mut();
        }
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            CLASS,
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        )
    }
}

impl Desktop {
    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn trigger_panel(&self) {
        // 只在快捷键或鼠标触发时确认来源。托盘菜单已在展开前完成这一步。
        self.emit(crate::SelectionSource::capture().map_or(Event::SuperPanel, Event::PanelFrom));
    }

    fn on_message(&self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> bool {
        match msg {
            ACTIVATE => self.emit(Event::Main),
            WM_CLOSE => self.emit(Event::Quit),
            WM_HOTKEY if w == HOTKEY_ID as usize => self.emit(Event::Toggle),
            WM_HOTKEY if self.panel.matches(w, l) => self.trigger_panel(),
            NOTIFY_ICON => self.tray.on_click(self, hwnd, l),
            COMMAND => {
                while let Ok(request) = self.commands.try_recv() {
                    match request {
                        Command::ChangeShortcut(enabled, reply) => {
                            let _ = reply.send(self.configure(hwnd, enabled));
                        }
                        Command::PanelTrigger(trigger, reply) => {
                            let _ = reply.send(self.panel.configure(trigger));
                        }
                        Command::WatchPanel(watch) => self.panel.watch(watch),
                        Command::Stop(reply) => {
                            // SAFETY: this synchronously runs WM_DESTROY on the owner thread.
                            unsafe { DestroyWindow(hwnd) };
                            let _ = reply.send(());
                            break;
                        }
                    }
                }
            }
            WM_DESTROY => {
                self.panel.release(hwnd);
                self.shortcut.replace(Shortcut::Disabled).release(hwnd);
                self.tray.remove(hwnd);
                unsafe { PostQuitMessage(0) };
            }
            _ if self.tray.should_install(msg, w) => self.tray.install(hwnd),
            _ => return false,
        }
        true
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if DESKTOP.with(|cell| cell.get().is_some_and(|d| d.on_message(hwnd, msg, w, l))) {
        return 0;
    }
    // SAFETY: all parameters are forwarded unchanged from the Win32 window proc.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
