//! AppKit 使用逻辑点，屏幕原点在左下角。托盘和事件监听都由应用主线程持有。

use super::Event;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColor, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSFloatingWindowLevel, NSMenu, NSMenuItem, NSScreen,
    NSStatusBar, NSStatusBarButton, NSStatusItem, NSVariableStatusItemLength, NSWindow,
    NSWindowCollectionBehavior,
};
use objc2_core_graphics::CGPreflightListenEventAccess;
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSDistributedNotificationCenter, NSNotification,
    NSNotificationSuspensionBehavior, NSObject, NSPoint, NSRect, NSSize, NSString, ns_string,
};
use std::{
    cell::{Cell, RefCell},
    fs::{File, OpenOptions, TryLockError},
    os::unix::fs::OpenOptionsExt,
    ptr::NonNull,
    sync::mpsc::{self, Receiver, Sender},
};

thread_local! {
    static DESKTOP: RefCell<Option<Desktop>> = const { RefCell::new(None) };
    static TAPS: Cell<OptionTaps> = Cell::default();
}

// 保留预览版的单实例锁和唤醒通知，两版不能同时写入同一份用户数据。
fn wake_name() -> &'static NSString {
    ns_string!("io.github.xiaoye6688.ztools-rust.show")
}

// Finder 再次打开菜单栏应用时会发送 kAEReopenApplication，不一定启动第二个进程。
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");

struct MenuState {
    tx: Sender<Event>,
    menu: Retained<NSMenu>,
}

define_class!(
    // SAFETY: NSObject 没有额外的子类约束，菜单和通知仅在主线程注册。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuState]
    struct RToolsMenuTarget;

    impl RToolsMenuTarget {
        #[unsafe(method(rtoolsClick:))]
        fn click(&self, button: &NSStatusBarButton) {
            let app = NSApplication::sharedApplication(MainThreadMarker::from(self));
            if let Some(event) = app.currentEvent() {
                if event.r#type() == NSEventType::RightMouseUp
                    || event.modifierFlags().contains(NSEventModifierFlags::Control)
                {
                    // 菜单定位在按钮下沿，兼容不同坐标原点的视图。
                    let y = if button.isFlipped() { button.bounds().size.height } else { 0.0 };
                    button.highlight(true);
                    self.ivars().menu.popUpMenuPositioningItem_atLocation_inView(
                        None, NSPoint::new(0.0, y), Some(button),
                    );
                    button.highlight(false);
                    return;
                }
                if event.r#type() == NSEventType::LeftMouseUp && event.clickCount() > 1 {
                    let _ = self.ivars().tx.send(Event::Main);
                    return;
                }
            }
            let _ = self.ivars().tx.send(Event::Toggle);
        }

        #[unsafe(method(rtoolsChoose:))]
        fn choose(&self, item: &NSMenuItem) {
            let command = match item.tag() {
                1 => Event::Show,
                2 => Event::Settings,
                3 => Event::Quit,
                4 => Event::Main,
                _ => return,
            };
            let _ = self.ivars().tx.send(command);
        }

        #[unsafe(method(rtoolsWake:))]
        fn wake(&self, _notification: &NSNotification) {
            let _ = self.ivars().tx.send(Event::Main);
        }

        #[unsafe(method(rtoolsReopen:withReplyEvent:))]
        fn reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let _ = self.ivars().tx.send(Event::Main);
        }
    }
);

/// 只传递“唤起”信号。即使外部进程主动发通知，也无法指定命令或传入路径。
fn claim_instance() -> Result<File, String> {
    let dir = std::env::home_dir()
        .ok_or("无法获取用户主目录")?
        .join("Library/Caches/io.github.xiaoye6688.ztools-rust");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("launcher.lock"))
        .map_err(|e| e.to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            // SAFETY: 无附加信息，仅发送约定的通知名。
            unsafe {
                NSDistributedNotificationCenter::defaultCenter()
                    .postNotificationName_object(wake_name(), None);
            }
            Err("already-running".into())
        }
        Err(TryLockError::Error(e)) => Err(e.to_string()),
    }
}

fn install_menu(mtm: MainThreadMarker, target: &RToolsMenuTarget) -> Retained<NSStatusItem> {
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        button.setTitle(ns_string!("R"));
        button.setToolTip(Some(ns_string!("RTools · 右键打开菜单")));
        // SAFETY: 此按钮触发 rtoolsClick:，target 在状态栏图标移除前一直有效。
        unsafe {
            button.setTarget(Some(target));
            button.setAction(Some(sel!(rtoolsClick:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }
    let menu = &target.ivars().menu;
    for (tag, label) in [
        (4, "打开主窗口"),
        (1, "快捷搜索"),
        (2, "设置…"),
        (3, "退出 RTools"),
    ] {
        if tag == 3 {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(label));
        item.setTag(tag);
        // SAFETY: 选择器接收 NSMenuItem，Desktop 在菜单仍可用时持有其 target。
        unsafe {
            item.setTarget(Some(target));
            item.setAction(Some(sel!(rtoolsChoose:)));
        }
        menu.addItem(&item);
    }
    status
}

/// 普通组合键通过 Carbon 注册，无需读取其他程序的键盘内容。
fn register_shortcut() -> Result<GlobalHotKeyManager, String> {
    let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    let hotkey = HotKey::new(Some(Modifiers::ALT), Code::Space);
    manager.register(hotkey).map_err(|e| e.to_string())?;
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.id() == hotkey.id() && event.state() == HotKeyState::Pressed {
            TAPS.set(OptionTaps::default());
            // global-hotkey 只允许安装一次进程级回调，按下时再取当前实例，
            // 避免 stop 后仍持有旧通道，或再次初始化时把事件发给旧窗口。
            DESKTOP.with(|state| {
                if let Ok(desktop) = state.try_borrow()
                    && let Some(desktop) = desktop.as_ref()
                {
                    let _ = desktop.target.ivars().tx.send(Event::Toggle);
                }
            });
        }
    }));
    Ok(manager)
}

#[derive(Default, Clone, Copy)]
struct OptionTaps {
    pressed: Option<f64>,
    released: Option<f64>,
}

impl OptionTaps {
    fn tap(&mut self, down: bool, timestamp: f64) -> bool {
        if down {
            self.pressed = Some(timestamp);
            return false;
        }
        let previous = self.released.take();
        if self
            .pressed
            .take()
            .is_none_or(|t| !(0.0..=0.35).contains(&(timestamp - t)))
        {
            return false;
        }
        if previous.is_some_and(|t| (0.0..=0.40).contains(&(timestamp - t))) {
            return true;
        }
        self.released = Some(timestamp);
        false
    }
}

fn observe_option(event: &NSEvent, tx: &Sender<Event>) {
    use NSEventModifierFlags as Flags;
    // 只识别左右 Option 的按下和抬起。按了其他键、组合键或点鼠标都取消本次手势。
    if event.r#type() != NSEventType::FlagsChanged
        || !matches!(event.keyCode(), 58 | 61)
        || event
            .modifierFlags()
            .intersects(Flags::Shift | Flags::Control | Flags::Command | Flags::Function)
    {
        TAPS.set(OptionTaps::default());
        return;
    }
    let mut taps = TAPS.get();
    if taps.tap(
        event.modifierFlags().contains(Flags::Option),
        event.timestamp(),
    ) {
        let _ = tx.send(Event::Toggle);
    }
    TAPS.set(taps);
}

#[derive(Default)]
struct OptionMonitors(Vec<Retained<AnyObject>>);

impl OptionMonitors {
    fn install(tx: &Sender<Event>) -> Result<Self, String> {
        // 仅预检，不主动申请输入监控权限；未授权时保留 Option+Space 和菜单栏。
        if !objc2::available!(macos = 10.15) || !CGPreflightListenEventAccess() {
            return Err("双击 Option 需要输入监控权限，可使用 Option+空格或菜单栏打开".into());
        }
        let mask = NSEventMask::FlagsChanged
            | NSEventMask::KeyDown
            | NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::OtherMouseDown;
        let mut monitors = Self::default();
        let external_tx = tx.clone();
        let external = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            // SAFETY: AppKit 在回调期间保证事件对象有效，不保存该引用。
            observe_option(unsafe { ptr.as_ref() }, &external_tx);
        });
        let global = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &external)
            .ok_or("无法监听其他应用中的 Option 手势")?;
        monitors.0.push(global);
        let local_tx = tx.clone();
        let local = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            // SAFETY: 同上，原事件原样交还 AppKit，避免吞掉系统或输入法事件。
            observe_option(unsafe { ptr.as_ref() }, &local_tx);
            ptr.as_ptr()
        });
        // SAFETY: 本地监听回调只返回传入的事件指针。
        let local = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) }
            .ok_or("无法监听本窗口中的 Option 手势")?;
        monitors.0.push(local);
        Ok(monitors)
    }
}

impl Drop for OptionMonitors {
    fn drop(&mut self) {
        for monitor in self.0.drain(..) {
            // SAFETY: 每个 token 均来自上面对应的 add*Monitor 调用，并且只移除一次。
            unsafe { NSEvent::removeMonitor(&monitor) }
        }
    }
}

struct Desktop {
    status: Retained<NSStatusItem>,
    target: Retained<RToolsMenuTarget>,
    monitors: Option<OptionMonitors>,
    shortcut: Option<GlobalHotKeyManager>,
    _instance: File,
}

impl Drop for Desktop {
    fn drop(&mut self) {
        NSAppleEventManager::sharedAppleEventManager()
            .removeEventHandlerForEventClass_andEventID(CORE_EVENT_CLASS, REOPEN_APPLICATION);
        // SAFETY: 注册时使用的同一对象和通知名，移除后再释放对象。
        unsafe {
            NSDistributedNotificationCenter::defaultCenter().removeObserver_name_object(
                &self.target,
                Some(wake_name()),
                None,
            );
        }
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}

pub fn start(_title: &str, double_alt: bool) -> Result<Receiver<Event>, String> {
    MainThreadMarker::new().ok_or("请在主线程初始化菜单栏")?;
    let instance = autoreleasepool(|_| claim_instance())?;
    let (tx, rx) = mpsc::channel();
    // 让 winit 先初始化应用和事件循环，再配置菜单栏及应用激活策略。
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let allocated = RToolsMenuTarget::alloc(mtm).set_ivars(MenuState {
            tx,
            menu: NSMenu::new(mtm),
        });
        // SAFETY: 该类直接继承 NSObject，使用其标准 init 完成初始化。
        let target: Retained<RToolsMenuTarget> = unsafe { msg_send![super(allocated), init] };
        // SAFETY: 回调的两个参数均为 Apple 事件描述符，target 在注销回调前由 Desktop 持有。
        // 只处理重新打开事件，保留 winit 对 NSApplicationDelegate 的管理。
        unsafe {
            NSAppleEventManager::sharedAppleEventManager()
                .setEventHandler_andSelector_forEventClass_andEventID(
                    &target,
                    sel!(rtoolsReopen:withReplyEvent:),
                    CORE_EVENT_CLASS,
                    REOPEN_APPLICATION,
                );
        }
        // SAFETY: selector 只接收通知，target 由 Desktop 持有直到解除注册。
        unsafe {
            NSDistributedNotificationCenter::defaultCenter()
                .addObserver_selector_name_object_suspensionBehavior(
                    &target,
                    sel!(rtoolsWake:),
                    Some(wake_name()),
                    None,
                    NSNotificationSuspensionBehavior::DeliverImmediately,
                );
        }
        let status = install_menu(mtm, &target);
        let shortcut = register_shortcut()
            .inspect_err(|e| eprintln!("注册 Option+空格失败：{e}"))
            .ok();
        DESKTOP.replace(Some(Desktop {
            status,
            target,
            monitors: None,
            shortcut,
            _instance: instance,
        }));
        if double_alt && let Err(e) = set_double_alt(true) {
            eprintln!("{e}");
        }
    });
    Ok(rx)
}

pub fn set_double_alt(enabled: bool) -> Result<(), String> {
    DESKTOP.with_borrow_mut(|state| {
        let desktop = state.as_mut().ok_or("菜单栏尚未初始化")?;
        if enabled && desktop.monitors.is_none() {
            desktop.monitors = Some(OptionMonitors::install(&desktop.target.ivars().tx)?);
        } else if !enabled {
            if desktop.shortcut.is_none() {
                desktop.shortcut = Some(register_shortcut()?);
            }
            desktop.monitors = None;
        }
        TAPS.set(OptionTaps::default());
        Ok(())
    })
}

/// 在主线程释放菜单栏、手势监听、热键和实例锁。
pub fn stop() {
    autoreleasepool(|_| drop(DESKTOP.take()));
    TAPS.set(OptionTaps::default());
}

fn screen_at_mouse(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
    let p = NSEvent::mouseLocation();
    NSScreen::screens(mtm)
        .iter()
        .find(|screen| {
            let f = screen.frame();
            (f.origin.x..f.origin.x + f.size.width).contains(&p.x)
                && (f.origin.y..f.origin.y + f.size.height).contains(&p.y)
        })
        .or_else(|| NSScreen::mainScreen(mtm))
}

fn with_launcher(
    title: &str,
    use_window: impl FnOnce(MainThreadMarker, &NSApplication, &NSWindow),
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let title = NSString::from_str(title);
    if let Some(window) = app.windows().iter().find(|w| w.title() == title) {
        use_window(mtm, &app, &window);
    }
}

fn frame(work: NSRect, old: Option<NSRect>, width: u32, height: u32) -> NSRect {
    // visibleFrame 已扣除菜单栏和 Dock，多个屏幕的坐标可以为负。尺寸均为点，不重复乘缩放。
    let w = f64::from(width.max(1)).min(work.size.width);
    let h = f64::from(height.max(1)).min(work.size.height);
    let (center, top) = match old {
        Some(r) => (r.origin.x + r.size.width / 2.0, r.origin.y + r.size.height),
        None => (
            work.origin.x + work.size.width / 2.0,
            work.origin.y + work.size.height * 0.75,
        ),
    };
    let x = (center - w / 2.0)
        .round()
        .clamp(work.origin.x, work.origin.x + (work.size.width - w));
    let y = (top - h)
        .round()
        .clamp(work.origin.y, work.origin.y + (work.size.height - h));
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// 主窗口在 Dock 和应用切换器中可见，关闭后恢复菜单栏模式。
pub fn set_main_open(open: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    if open {
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        }
        activate(&app);
    } else {
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

fn activate(app: &NSApplication) {
    if app.isHidden() {
        app.unhideWithoutActivation();
    }
    if objc2::available!(macos = 14.0) {
        app.activate();
    } else {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

pub fn show(title: &str, width: u32, height: u32) {
    with_launcher(title, |mtm, app, window| {
        if window.isMiniaturized() {
            window.deminiaturize(None);
        }
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient,
        );
        if let Some(screen) = screen_at_mouse(mtm) {
            window.setFrame_display(frame(screen.visibleFrame(), None, width, height), true);
        }
        // softbuffer 在 macOS 上会忽略像素的透明通道。让系统按内容图层的
        // 圆角裁剪它的所有子图层，窗口高度变化后仍随边界自动更新。
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        if let Some(view) = window.contentView() {
            view.setWantsLayer(true);
            if let Some(layer) = view.layer() {
                layer.setCornerRadius(f64::from(super::LAUNCHER_RADIUS));
                layer.setMasksToBounds(true);
            }
        }
        window.invalidateShadow();
        activate(app);
        window.makeKeyAndOrderFront(None);
    });
}

pub fn resize(title: &str, width: u32, height: u32) {
    with_launcher(title, |mtm, _, window| {
        if let Some(screen) = window.screen().or_else(|| screen_at_mouse(mtm)) {
            let old = window.frame();
            let next = frame(screen.visibleFrame(), Some(old), width, height);
            if old != next {
                window.setFrame_display(next, true);
                window.invalidateShadow();
            }
        }
    });
}

pub fn hide(title: &str) {
    with_launcher(title, |_, app, window| {
        let was_key = window.isKeyWindow();
        window.orderOut(None);
        if was_key
            && app.isActive()
            && app.activationPolicy() == NSApplicationActivationPolicy::Accessory
        {
            app.hide(None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_to_screen_and_existing_top() {
        let work = NSRect::new(NSPoint::new(-1440., 40.), NSSize::new(1440., 880.));
        let first = frame(work, None, 760, 350);
        assert_eq!(first.origin, NSPoint::new(-1100., 350.));
        let expanded = frame(work, Some(first), 760, 520);
        assert_eq!(expanded.origin, NSPoint::new(-1100., 180.));
        assert_eq!(frame(work, Some(expanded), 1600, 1024), work);
    }

    #[test]
    fn requires_two_short_complete_taps() {
        let mut tap = OptionTaps::default();
        assert!(!tap.tap(true, 1.0));
        assert!(!tap.tap(false, 1.1));
        assert!(!tap.tap(true, 1.2));
        assert!(tap.tap(false, 1.3));
        assert!(!tap.tap(false, 1.4));
        assert!(!tap.tap(true, 1.5));
        assert!(!tap.tap(false, 2.1));
    }
}
