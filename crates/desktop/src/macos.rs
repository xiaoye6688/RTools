//! AppKit 使用逻辑点，屏幕原点在左下角。托盘和事件监听都由应用主线程持有。

mod option_key;
mod window;
use option_key::OptionMonitors;
pub use window::{hide, resize, set_main_open, show};

use super::Event;
use dispatch2::DispatchQueue;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEventMask, NSEventModifierFlags, NSEventType,
    NSMenu, NSMenuItem, NSStatusBar, NSStatusBarButton, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSDistributedNotificationCenter, NSNotification,
    NSNotificationSuspensionBehavior, NSObject, NSPoint, NSString, ns_string,
};
use std::{
    cell::RefCell,
    fs::{File, OpenOptions, TryLockError},
    os::unix::fs::OpenOptionsExt,
    sync::mpsc::{self, Receiver, Sender},
};

thread_local! {
    static DESKTOP: RefCell<Option<Desktop>> = const { RefCell::new(None) };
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
            option_key::reset();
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
        option_key::reset();
        Ok(())
    })
}

/// 在主线程释放菜单栏、手势监听、热键和实例锁。
pub fn stop() {
    autoreleasepool(|_| drop(DESKTOP.take()));
    option_key::reset();
}
