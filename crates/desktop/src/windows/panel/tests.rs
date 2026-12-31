use super::*;

#[test]
fn only_presses_outside_the_current_bounds_dismiss_the_panel() {
    let rect = RECT {
        left: -640,
        top: 10,
        right: -120,
        bottom: 320,
    };
    assert!(!outside(rect, POINT { x: -640, y: 10 }));
    assert!(!outside(rect, POINT { x: -121, y: 319 }));
    for (x, y) in [(-641, 60), (-120, 80), (-200, 9), (-200, 320)] {
        assert!(outside(rect, POINT { x, y }));
    }
    for down in [
        WM_LBUTTONDOWN,
        WM_RBUTTONDOWN,
        WM_MBUTTONDOWN,
        WM_XBUTTONDOWN,
    ] {
        assert!(pressed_button(down));
    }
    for other in [
        WM_MOUSEMOVE,
        WM_MOUSEWHEEL,
        WM_RBUTTONUP,
        WM_LBUTTONUP,
        WM_MBUTTONUP,
    ] {
        assert!(!pressed_button(other));
    }
}

fn input(time: u32, x: i32) -> MSLLHOOKSTRUCT {
    MSLLHOOKSTRUCT {
        pt: POINT { x, y: -100 },
        time,
        ..Default::default()
    }
}

#[test]
fn disabling_mouse_rejects_clicks_and_cancels_pending_middle_hold() {
    let panel = Bindings::new();
    assert!(!panel.observe(WM_MBUTTONDOWN, &input(1, 0)));
    assert!(!panel.observe(WM_MBUTTONUP, &input(25, 0)));
    panel.trigger.set(PanelTrigger::MiddleHold);
    assert!(!panel.on_mouse(WM_MBUTTONDOWN, &input(100, 0)));
    let id = panel.hold_timer.get();
    assert_ne!(id, 0);
    panel.configure(PanelTrigger::Off).unwrap();
    assert!(!panel.on_timer(id, 100 + HOLD_MS));
    assert!(!panel.on_mouse(WM_MBUTTONUP, &input(600, 0)));
}

#[test]
fn release_can_complete_a_delayed_hold_and_survives_clock_wrap() {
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

#[test]
fn hold_fires_once_while_pressed_and_ignores_stale_notifications() {
    held_button(PanelTrigger::RightHold, WM_RBUTTONDOWN, WM_RBUTTONUP);
    held_button(PanelTrigger::MiddleHold, WM_MBUTTONDOWN, WM_MBUTTONUP);
}

fn held_button(trigger: PanelTrigger, down: u32, up: u32) {
    let panel = Bindings::new();
    panel.trigger.set(trigger);
    let start = u32::MAX - 100;
    assert!(!panel.on_mouse(down, &input(start, 30)));
    let id = panel.hold_timer.get();
    assert_ne!(id, 0);
    assert!(!panel.on_mouse(WM_MOUSEMOVE, &input(20, 31)));
    assert!(!panel.on_timer(id.wrapping_add(1), 350));
    assert!(!panel.on_timer(id, start - 1));
    assert_eq!(panel.hold_timer.get(), id);
    let deadline = start.wrapping_add(HOLD_MS);
    assert!(!panel.on_timer(id, deadline - 1));
    let id = panel.hold_timer.get();
    assert_ne!(id, 0);
    assert!(panel.on_timer(id, deadline));
    assert_eq!(panel.hold_timer.get(), 0);
    assert!(!panel.on_timer(id, deadline + HOLD_MS));
    assert!(!panel.on_mouse(up, &input(deadline + 1, 31)));
}

#[test]
fn interrupted_hold_cancels_timer_before_next_press() {
    interrupted_button(PanelTrigger::RightHold, WM_RBUTTONDOWN, WM_RBUTTONUP);
    interrupted_button(PanelTrigger::MiddleHold, WM_MBUTTONDOWN, WM_MBUTTONUP);
}

fn interrupted_button(trigger: PanelTrigger, down: u32, up: u32) {
    let panel = Bindings::new();
    panel.trigger.set(trigger);
    let mut injected = input(10, 0);
    injected.flags = LLMHF_INJECTED;
    for (message, event) in [
        (up, input(HOLD_MS - 1, 0)),
        (WM_MOUSEMOVE, input(10, 7)),
        (WM_MOUSEWHEEL, input(10, 0)),
        (WM_MOUSEHWHEEL, input(10, 0)),
        (WM_LBUTTONDOWN, input(10, 0)),
        (WM_MOUSEMOVE, injected),
    ] {
        assert!(!panel.on_mouse(down, &input(0, 0)));
        let id = panel.hold_timer.get();
        assert_ne!(id, 0);
        assert!(!panel.on_mouse(message, &event));
        assert_eq!(panel.hold_timer.get(), 0);
        assert!(!panel.on_timer(id, HOLD_MS));
        assert!(!panel.on_mouse(up, &input(HOLD_MS, 0)));
    }
    assert!(!panel.on_mouse(down, &input(0, 0)));
    let id = panel.hold_timer.get();
    panel.stop_mouse();
    assert_eq!(panel.hold_timer.get(), 0);
    assert!(!panel.on_timer(id, HOLD_MS));
}

fn test_desktop() -> (super::super::Desktop, std::sync::mpsc::Receiver<Event>) {
    use super::super::{Desktop, tray::Tray};
    use std::sync::mpsc;

    let (events, receiver) = mpsc::channel();
    // 不占用正式实例的互斥量、热键或托盘图标。保持手势关闭，只在面板可见时监听。
    let desktop = Desktop {
        events,
        commands: mpsc::channel().1,
        shortcut: Cell::default(),
        taps: Cell::default(),
        panel: Bindings::new(),
        tray: Tray::new("RTools"),
    };
    (desktop, receiver)
}

#[test]
fn dispatch_respects_live_window_bounds_and_session() {
    use windows_sys::core::w;

    let (desktop, events) = test_desktop();
    let mut rect = RECT::default();
    // SAFETY: 在屏幕外创建不激活的测试窗口。只调用本地事件分发，不发送系统输入。
    let window = unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            ptr::null(),
            WS_POPUP | WS_VISIBLE,
            -30000,
            -30000,
            120,
            80,
            ptr::null_mut(),
            ptr::null_mut(),
            GetModuleHandleW(ptr::null()),
            ptr::null(),
        );
        assert!(!hwnd.is_null() && GetWindowRect(hwnd, &mut rect) != 0);
        hwnd
    };
    desktop.panel.watch.set(Some(Watch {
        window: window as usize,
        id: 42,
    }));
    let mut click = input(1, rect.left + 1);
    click.pt.y = rect.top + 1;
    dispatch_mouse(&desktop, WM_LBUTTONDOWN, &click);
    assert!(events.try_recv().is_err());
    click.pt.x = rect.right;
    dispatch_mouse(&desktop, WM_LBUTTONDOWN, &click);
    assert_eq!(events.try_recv(), Ok(Event::OutsidePanel(42)));
    desktop.panel.trigger.set(PanelTrigger::Middle);
    dispatch_mouse(&desktop, WM_MBUTTONDOWN, &click);
    dispatch_mouse(&desktop, WM_MBUTTONUP, &click);
    assert_eq!(events.try_recv(), Ok(Event::OutsidePanel(42)));
    // SAFETY: 在创建线程隐藏并销毁，验证隐藏期间晚到的点击不产生通知。
    unsafe {
        ShowWindow(window, SW_HIDE);
        dispatch_mouse(&desktop, WM_LBUTTONDOWN, &click);
        DestroyWindow(window);
    }
    assert!(events.try_recv().is_err());
    desktop.emit(Event::SuperPanel);
    assert_eq!(events.try_recv(), Ok(Event::SuperPanel));
}

#[test]
#[ignore = "需要交互式 Windows 会话，依次点击测试窗左侧方框内和右侧空白处"]
fn native_panel_outside_click() {
    use windows_sys::core::w;

    let (desktop, receiver) = test_desktop();
    // SAFETY: 系统窗口类和字符串常量始终有效，窗口和子控件由本线程创建并销毁。
    let (host, panel) = unsafe {
        let module = GetModuleHandleW(ptr::null());
        let host = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("STATIC"),
            w!("RTools 面板点击自检"),
            WS_OVERLAPPEDWINDOW,
            80,
            80,
            420,
            200,
            ptr::null_mut(),
            ptr::null_mut(),
            module,
            ptr::null(),
        );
        assert!(!host.is_null());
        let panel = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("1. Inside"),
            WS_CHILD | WS_VISIBLE | WS_BORDER,
            12,
            32,
            180,
            80,
            host,
            ptr::null_mut(),
            module,
            ptr::null(),
        );
        assert!(!panel.is_null());
        ShowWindow(host, SW_SHOW);
        (host, panel)
    };
    DESKTOP.with(|cell| {
        let bindings = &cell.get_or_init(|| desktop).panel;
        bindings.watch(Some(Watch {
            window: panel as usize,
            id: 7,
        }));
        assert!(!bindings.hook.get().is_null());
        let result = observe_clicks(host, panel, receiver);
        bindings.watch(None);
        // SAFETY: 停止监听后统一销毁测试窗及其子控件。
        unsafe { DestroyWindow(host) };
        assert!(bindings.hook.get().is_null());
        assert_eq!(result, Ok(()));
    });
}

fn observe_clicks(
    host: HWND,
    panel: HWND,
    events: std::sync::mpsc::Receiver<Event>,
) -> Result<(), &'static str> {
    use std::time::{Duration, Instant};

    let mut inside = false;
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut msg = MSG::default();
    let mut rect = RECT::default();
    while Instant::now() < deadline {
        // SAFETY: 只处理此测试线程的消息。目标窗口也收到按下才算通过，避免钩子吞掉点击。
        unsafe {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_LBUTTONDOWN && (msg.hwnd == host || msg.hwnd == panel) {
                    if GetWindowRect(panel, &mut rect) == 0 {
                        return Err("测试面板不可用");
                    }
                    if !outside(rect, msg.pt) {
                        if events.try_recv().is_ok() {
                            return Err("点击面板内部时错误收起");
                        }
                        inside = true;
                    } else if inside {
                        return match events.try_recv() {
                            Ok(Event::OutsidePanel(7)) if events.try_recv().is_err() => Ok(()),
                            _ => Err("未收到唯一的当前面板关闭事件"),
                        };
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    Err("等待测试点击超时")
}
