//! 双击 Option 唤起。按键状态和 AppKit 监听令牌都由主线程持有。

use crate::Event;
use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};
use objc2_core_graphics::CGPreflightListenEventAccess;
use rtools_i18n::tr;
use std::{cell::Cell, ptr::NonNull, sync::mpsc::Sender};

thread_local! {
    static TAPS: Cell<OptionTaps> = Cell::default();
}

pub(super) fn reset() {
    TAPS.set(OptionTaps::default());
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
        reset();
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
pub(super) struct OptionMonitors(Vec<Retained<AnyObject>>);

impl OptionMonitors {
    pub(super) fn install(tx: &Sender<Event>) -> Result<Self, String> {
        // 仅预检，不主动申请输入监控权限；未授权时保留 Option+Space 和菜单栏。
        if !objc2::available!(macos = 10.15) || !CGPreflightListenEventAccess() {
            return Err(tr("双击 Option 需要输入监控权限，可使用 Option+空格或菜单栏打开").into());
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
            .ok_or_else(|| tr("无法监听其他应用中的 Option 手势"))?;
        monitors.0.push(global);
        let local_tx = tx.clone();
        let local = RcBlock::new(move |ptr: NonNull<NSEvent>| {
            // SAFETY: 同上，原事件原样交还 AppKit，避免吞掉系统或输入法事件。
            observe_option(unsafe { ptr.as_ref() }, &local_tx);
            ptr.as_ptr()
        });
        // SAFETY: 本地监听回调只返回传入的事件指针。
        let local = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) }
            .ok_or_else(|| tr("无法监听本窗口中的 Option 手势"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
