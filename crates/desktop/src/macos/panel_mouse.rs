//! AppKit 只观察事件，普通点击仍交给原应用。右键长按无法阻止原应用同时弹出菜单。

use super::{Event, PanelTrigger};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use rtools_i18n::tr;
use std::{cell::RefCell, ptr::NonNull, rc::Rc, sync::mpsc::Sender};

mod gesture;
use gesture::{Action, Gesture, HOLD_DELAY, Motion};

fn observe(event: &NSEvent, state: &RefCell<Gesture>, tx: &Sender<Event>) {
    use NSEventType as Kind;
    let motion = match event.r#type() {
        Kind::OtherMouseDown | Kind::RightMouseDown => Motion::Down(event.buttonNumber()),
        Kind::OtherMouseUp | Kind::RightMouseUp => Motion::Up(event.buttonNumber()),
        Kind::OtherMouseDragged | Kind::RightMouseDragged => Motion::Drag(event.buttonNumber()),
        // 包括滚轮和其他按键。滚轮事件没有可用的 buttonNumber。
        _ => Motion::Cancel,
    };
    let point = NSEvent::mouseLocation();
    match state
        .borrow_mut()
        .observe(motion, event.timestamp(), (point.x, point.y))
    {
        Action::None => {}
        Action::Click => {
            let _ = tx.send(Event::SuperPanel);
        }
        Action::Hold(pending) => {
            let tx = tx.clone();
            let Ok(deadline) = DispatchTime::try_from(HOLD_DELAY) else {
                return;
            };
            // 主队列上的定时任务只弱引用这一次按下。切换监听、移动或松开都会取消。
            let _ = DispatchQueue::main().after(deadline, move || {
                let Some(press) = pending.upgrade() else {
                    return;
                };
                let point = NSEvent::mouseLocation();
                if press.still_held(NSEvent::pressedMouseButtons(), (point.x, point.y)) {
                    let _ = tx.send(Event::SuperPanel);
                }
            });
        }
    }
}

pub(super) struct PanelMonitor {
    tokens: Vec<Retained<AnyObject>>,
    state: Rc<RefCell<Gesture>>,
}

impl PanelMonitor {
    pub(super) fn install(
        trigger: PanelTrigger,
        tx: &Sender<Event>,
    ) -> Result<Option<Self>, String> {
        if trigger == PanelTrigger::Off || super::hotkeys_disabled() {
            return Ok(None);
        }
        let mask = NSEventMask::LeftMouseDown
            | NSEventMask::LeftMouseUp
            | NSEventMask::RightMouseDown
            | NSEventMask::RightMouseUp
            | NSEventMask::RightMouseDragged
            | NSEventMask::OtherMouseDown
            | NSEventMask::OtherMouseUp
            | NSEventMask::OtherMouseDragged
            | NSEventMask::ScrollWheel;
        // AppKit 在主线程分别投递其他应用和本地事件。两者共用尚未完成的手势。
        let mut monitors = Self {
            tokens: Vec::with_capacity(2),
            state: Rc::new(RefCell::new(Gesture::new(trigger))),
        };
        let state = Rc::downgrade(&monitors.state);
        let global_tx = tx.clone();
        let global = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            if let Some(state) = state.upgrade() {
                // SAFETY: AppKit 在回调期间持有有效事件。只记录按键、时间和坐标。
                observe(unsafe { ptr.as_ref() }, &state, &global_tx);
            }
        });
        let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global)
            .ok_or_else(|| tr("无法监听其他应用中的鼠标手势"))?;
        monitors.tokens.push(token);
        let state = Rc::downgrade(&monitors.state);
        let local_tx = tx.clone();
        let local = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            if let Some(state) = state.upgrade() {
                // SAFETY: 事件仅在回调期间借用，将原指针交还给 AppKit 继续处理。
                observe(unsafe { ptr.as_ref() }, &state, &local_tx);
            }
            ptr.as_ptr()
        });
        // SAFETY: 本地回调原样返回事件指针。失败时 monitors 会注销全局监听。
        let token = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) }
            .ok_or_else(|| tr("无法监听本窗口中的鼠标手势"))?;
        monitors.tokens.push(token);
        Ok(Some(monitors))
    }
}

impl Drop for PanelMonitor {
    fn drop(&mut self) {
        for monitor in self.tokens.drain(..) {
            // SAFETY: 令牌来自对应的 add*Monitor 调用，且只在主线程移除一次。
            unsafe { NSEvent::removeMonitor(&monitor) }
        }
    }
}
