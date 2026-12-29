//! 窗口定位、激活策略与外观。坐标使用 AppKit 逻辑点。

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColor, NSEvent, NSFloatingWindowLevel,
    NSScreen, NSWindow, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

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
                layer.setCornerRadius(f64::from(crate::LAUNCHER_RADIUS));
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
}
