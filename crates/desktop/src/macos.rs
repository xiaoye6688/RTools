//! AppKit 使用逻辑点，屏幕原点在左下角。托盘和事件监听都由应用主线程持有。

mod option_key;
mod panel_mouse;
mod shortcuts;
mod window;
use option_key::OptionMonitors;
use panel_mouse::PanelMonitor;
use shortcuts::Shortcuts;
pub use window::{
    capture_display, hide, resize, resize_panel, set_main_open, set_window_opacity, show,
    show_capture, show_panel,
};

use super::{Event, Hotkeys, LaunchMode, PanelTrigger};
use dispatch2::DispatchQueue;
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
use rtools_i18n::tr;
use std::{
    cell::{Cell, RefCell},
    fs::{File, OpenOptions, TryLockError},
    os::unix::fs::OpenOptionsExt,
    sync::mpsc::{self, Receiver, Sender},
};

thread_local! {
    static DESKTOP: RefCell<Option<Desktop>> = const { RefCell::new(None) };
    // start 返回后，winit 事件循环可能尚未执行下方的主线程初始化任务。
    static PENDING_TRIGGER: Cell<Option<PanelTrigger>> = const { Cell::new(None) };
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
            let mtm = MainThreadMarker::from(self);
            let app = NSApplication::sharedApplication(mtm);
            if let Some(event) = app.currentEvent() {
                if event.r#type() == NSEventType::RightMouseUp
                    || event.modifierFlags().contains(NSEventModifierFlags::Control)
                {
                    // 菜单定位在按钮下沿，兼容不同坐标原点的视图。
                    let y = if button.isFlipped() { button.bounds().size.height } else { 0.0 };
                    button.highlight(true);
                    popup_menu(mtm, self).popUpMenuPositioningItem_atLocation_inView(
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
                5 => Event::SuperPanel,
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
fn claim_instance(mode: LaunchMode) -> Result<File, String> {
    let dir = std::env::home_dir()
        .ok_or_else(|| tr("无法获取用户主目录"))?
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
        Err(TryLockError::WouldBlock) if mode == LaunchMode::Background => {
            Err("already-running".into())
        }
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
        update_tooltip(&button);
        // SAFETY: 此按钮触发 rtoolsClick:，target 在状态栏图标移除前一直有效。
        unsafe {
            button.setTarget(Some(target));
            button.setAction(Some(sel!(rtoolsClick:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }
    status
}

fn update_tooltip(button: &NSStatusBarButton) {
    button.setToolTip(Some(&NSString::from_str(tr("RTools · 右键打开菜单"))));
}

/// 切换语言后在主线程更新已有的菜单栏提示。若尚未初始化，安装菜单时会读取新语言。
pub fn refresh_language() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if let Some(button) = DESKTOP.with_borrow(|state| state.as_ref()?.status.button(mtm)) {
        update_tooltip(&button);
    }
}

// 菜单仅在弹出期间存活，下次右键时按最新语言创建。
fn popup_menu(mtm: MainThreadMarker, target: &RToolsMenuTarget) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    for (tag, label) in [
        (4, tr("打开主窗口")),
        (1, tr("快捷搜索")),
        (5, tr("超级面板")),
        (2, tr("设置…")),
        (3, tr("退出 RTools")),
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
    menu
}

fn hotkeys_disabled() -> bool {
    std::env::var_os("RTOOLS_NO_HOTKEYS").as_deref() == Some("1".as_ref())
}

struct Desktop {
    status: Retained<NSStatusItem>,
    target: Retained<RToolsMenuTarget>,
    monitors: Option<OptionMonitors>,
    panel_monitor: Option<PanelMonitor>,
    shortcuts: Shortcuts,
    configured: Hotkeys,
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

/// 在主线程注册菜单栏和快捷键。已有实例时返回 already-running，登录启动保持静默。
pub fn start(_title: &str, hotkeys: Hotkeys, mode: LaunchMode) -> Result<Receiver<Event>, String> {
    MainThreadMarker::new().ok_or_else(|| tr("请在主线程初始化菜单栏"))?;
    let instance = autoreleasepool(|_| claim_instance(mode))?;
    let (tx, rx) = mpsc::channel();
    PENDING_TRIGGER.set(Some(PanelTrigger::Off));
    // 让 winit 先初始化应用和事件循环，再配置菜单栏及应用激活策略。
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(trigger) = PENDING_TRIGGER.take() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let allocated = RToolsMenuTarget::alloc(mtm).set_ivars(MenuState { tx });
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
        let tx = &target.ivars().tx;
        let shortcuts = Shortcuts::install(tx, hotkeys);
        // 权限不足时仍保留已注册的组合键和菜单栏入口。
        let monitors = if hotkeys.double_alt && !hotkeys_disabled() {
            OptionMonitors::install(tx)
                .map_err(|reason| {
                    let _ = tx.send(Event::PanelError(reason));
                })
                .ok()
        } else {
            None
        };
        let status = install_menu(mtm, &target);
        let panel_monitor = PanelMonitor::install(trigger, tx).unwrap_or_else(|_| {
            let _ = tx.send(Event::PanelError(tr(
                "无法启用超级面板鼠标手势，请检查系统权限或从菜单栏打开。",
            )));
            None
        });
        DESKTOP.replace(Some(Desktop {
            status,
            target,
            monitors,
            panel_monitor,
            shortcuts,
            configured: hotkeys,
            _instance: instance,
        }));
    });
    Ok(rx)
}

/// 在主线程热切换搜索、超级面板快捷键和双击 Option。权限不足或冲突时保留旧设置。
pub fn set_hotkeys(hotkeys: Hotkeys) -> Result<(), String> {
    MainThreadMarker::new().ok_or_else(|| tr("请在主线程调整全局快捷键"))?;
    if hotkeys_disabled() {
        return Ok(());
    }
    DESKTOP.with_borrow_mut(|state| {
        let desktop = state.as_mut().ok_or_else(|| tr("菜单栏尚未初始化"))?;
        // 先预备 Option 监听，后续注册失败时局部变量会自动注销新监听。
        let pending = OptionMonitors::prepare(
            desktop.configured,
            hotkeys,
            desktop.monitors.is_some(),
            || OptionMonitors::install(&desktop.target.ivars().tx),
        )?;
        desktop.shortcuts.replace(desktop.configured, hotkeys)?;
        desktop.configured = hotkeys;
        if !hotkeys.double_alt || pending.is_some() {
            desktop.monitors = pending;
        }
        option_key::reset();
        Ok(())
    })
}

/// 在主线程选择超级面板鼠标手势。切换失败保留原手势，关闭手势不注销快捷键。
pub fn set_panel_trigger(trigger: PanelTrigger) -> Result<(), String> {
    MainThreadMarker::new().ok_or_else(|| tr("请在主线程调整超级面板手势"))?;
    if hotkeys_disabled() {
        return Ok(());
    }
    if PENDING_TRIGGER.get().is_some() {
        PENDING_TRIGGER.set(Some(trigger));
        return Ok(());
    }
    DESKTOP.with_borrow_mut(|state| {
        let desktop = state.as_mut().ok_or_else(|| tr("菜单栏尚未初始化"))?;
        desktop.panel_monitor = PanelMonitor::install(trigger, &desktop.target.ivars().tx)?;
        Ok(())
    })
}

/// 在主线程释放菜单栏、手势监听、热键和实例锁。
pub fn stop() {
    PENDING_TRIGGER.set(None);
    autoreleasepool(|_| drop(DESKTOP.take()));
    option_key::reset();
}
