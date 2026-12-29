//! 只观察鼠标按钮。按下与松开必须是同一手势，拖动过远或混用其他按键会取消。

use super::{Event, PanelTrigger};
use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_foundation::NSPoint;
use rtools_i18n::tr;
use std::{cell::Cell, ptr::NonNull, rc::Rc, sync::mpsc::Sender};

const HOLD_DELAY: f64 = 0.45;
const DRAG_TOLERANCE: f64 = 6.0;

#[derive(Clone, Copy)]
struct Gesture {
    trigger: PanelTrigger,
    pressed: Option<(f64, NSPoint)>,
}

impl Gesture {
    fn observe(&mut self, kind: NSEventType, button: isize, time: f64, point: NSPoint) -> bool {
        use NSEventType as Kind;
        let (down, up) = match (self.trigger, button) {
            (PanelTrigger::Middle, 2) => (Kind::OtherMouseDown, Kind::OtherMouseUp),
            (PanelTrigger::RightHold, 1) => (Kind::RightMouseDown, Kind::RightMouseUp),
            _ => {
                self.pressed = None;
                return false;
            }
        };
        if kind == down {
            self.pressed = Some((time, point));
            return false;
        }
        let Some((start, origin)) = self.pressed else {
            return false;
        };
        if (point.x - origin.x).hypot(point.y - origin.y) > DRAG_TOLERANCE {
            self.pressed = None;
            return false;
        }
        if kind != up {
            return false;
        }
        self.pressed = None;
        let threshold = start + HOLD_DELAY;
        match self.trigger {
            PanelTrigger::Middle => (start..threshold).contains(&time),
            PanelTrigger::RightHold => time >= threshold,
            PanelTrigger::Off => false,
        }
    }
}

fn observe(event: &NSEvent, state: &Cell<Gesture>, tx: &Sender<Event>) {
    let mut gesture = state.get();
    let fire = gesture.observe(
        event.r#type(),
        event.buttonNumber(),
        event.timestamp(),
        NSEvent::mouseLocation(),
    );
    state.set(gesture);
    if fire {
        let _ = tx.send(Event::SuperPanel);
    }
}

pub(super) struct PanelMonitor(Vec<Retained<AnyObject>>);

impl PanelMonitor {
    pub(super) fn install(
        trigger: PanelTrigger,
        tx: &Sender<Event>,
    ) -> Result<Option<Self>, String> {
        if trigger == PanelTrigger::Off {
            return Ok(None);
        }
        let mask = NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::RightMouseUp
            | NSEventMask::RightMouseDragged
            | NSEventMask::OtherMouseDown
            | NSEventMask::OtherMouseUp
            | NSEventMask::OtherMouseDragged;
        // AppKit 在主线程分别投递其他应用和本地事件。两者共用尚未完成的手势。
        let state = Rc::new(Cell::new(Gesture {
            trigger,
            pressed: None,
        }));
        let mut monitors = Self(Vec::with_capacity(2));
        let global_state = state.clone();
        let global_tx = tx.clone();
        let global = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            // SAFETY: AppKit 在回调期间持有有效事件。只记录时间和坐标。
            observe(unsafe { ptr.as_ref() }, &global_state, &global_tx);
        });
        let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global)
            .ok_or_else(|| tr("无法监听其他应用中的鼠标手势"))?;
        monitors.0.push(token);
        let local_tx = tx.clone();
        let local = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            // SAFETY: 事件仅在回调期间借用，将原指针交还给 AppKit 继续处理。
            observe(unsafe { ptr.as_ref() }, &state, &local_tx);
            ptr.as_ptr()
        });
        // SAFETY: 本地回调原样返回事件指针。失败时 monitors 会注销全局监听。
        let token = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) }
            .ok_or_else(|| tr("无法监听本窗口中的鼠标手势"))?;
        monitors.0.push(token);
        Ok(Some(monitors))
    }
}

impl Drop for PanelMonitor {
    fn drop(&mut self) {
        for monitor in self.0.drain(..) {
            // SAFETY: 令牌来自对应的 add*Monitor 调用，且只在主线程移除一次。
            unsafe { NSEvent::removeMonitor(&monitor) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NSEventType as Kind;

    #[test]
    fn middle_click_ignores_other_buttons_stale_release_and_long_press() {
        let mut g = Gesture {
            trigger: PanelTrigger::Middle,
            pressed: None,
        };
        let p = NSPoint::new(-90., 30.);
        assert!(!g.observe(Kind::OtherMouseDown, 3, 1., p));
        assert!(!g.observe(Kind::OtherMouseUp, 3, 1.1, p));
        assert!(!g.observe(Kind::OtherMouseDown, 2, 2., p));
        assert!(!g.observe(Kind::OtherMouseUp, 2, 2.45, p));
        assert!(!g.observe(Kind::OtherMouseDown, 2, 4., p));
        assert!(g.observe(Kind::OtherMouseUp, 2, 4.2, p));
        assert!(!g.observe(Kind::OtherMouseUp, 2, 4.3, p));
    }

    #[test]
    fn right_click_requires_a_stationary_hold_and_release() {
        let mut g = Gesture {
            trigger: PanelTrigger::RightHold,
            pressed: None,
        };
        let p = NSPoint::new(20., 80.);
        assert!(!g.observe(Kind::RightMouseDown, 1, 1., p));
        assert!(!g.observe(Kind::RightMouseUp, 1, 1.44, p));
        assert!(!g.observe(Kind::RightMouseDown, 1, 2., p));
        assert!(!g.observe(Kind::RightMouseDragged, 1, 2.1, NSPoint::new(27., 80.)));
        assert!(!g.observe(Kind::RightMouseUp, 1, 2.5, p));
        assert!(!g.observe(Kind::RightMouseDown, 1, 3., p));
        assert!(!g.observe(Kind::LeftMouseDown, 0, 3.2, p));
        assert!(!g.observe(Kind::RightMouseUp, 1, 3.5, p));
        assert!(!g.observe(Kind::RightMouseDown, 1, 4., p));
        assert!(g.observe(Kind::RightMouseUp, 1, 4.45, NSPoint::new(21., 81.)));
        assert!(!g.observe(Kind::RightMouseUp, 1, 4.6, p));
    }
}
