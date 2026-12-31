//! 窗口定位、激活策略与外观。坐标使用 AppKit 逻辑点。

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColor, NSEvent, NSFloatingWindowLevel,
    NSPopUpMenuWindowLevel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use rtools_i18n::tr;

fn contains(frame: NSRect, p: NSPoint) -> bool {
    (frame.origin.x..frame.origin.x + frame.size.width).contains(&p.x)
        && (frame.origin.y..frame.origin.y + frame.size.height).contains(&p.y)
}

fn screen_at(mtm: MainThreadMarker, p: NSPoint) -> Option<Retained<NSScreen>> {
    NSScreen::screens(mtm)
        .iter()
        .find(|screen| contains(screen.frame(), p))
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

fn contains_view(view: &NSView, handle: usize) -> bool {
    // 只比较地址，遍历期间视图由 AppKit 和 Retained 保活，不解引用调用方的整数。
    std::ptr::from_ref(view) as usize == handle
        || view
            .subviews()
            .iter()
            .any(|child| contains_view(&child, handle))
}

/// 在主线程按当前 NSView 句柄同步调整所属窗口不透明度（30%～100%）。
/// 其他线程、无效句柄或视图已离开应用窗口时返回 false。不改变窗口背景和裁剪。
pub fn set_window_opacity(handle: usize, percent: u8) -> bool {
    if handle == 0 {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(mtm);
    for window in app.windows().iter() {
        if let Some(view) = window.contentView()
            && contains_view(&view, handle)
        {
            window.setAlphaValue(f64::from(percent.clamp(30, 100)) / 100.);
            return true;
        }
    }
    false
}

enum Anchor {
    Search,
    Pointer(NSPoint),
    Resize(NSRect),
}

fn frame(work: NSRect, anchor: Anchor, width: u32, height: u32) -> NSRect {
    // visibleFrame 已扣除菜单栏和 Dock，多个屏幕的坐标可以为负。尺寸均为点，不重复乘缩放。
    let w = f64::from(width.max(1)).min(work.size.width);
    let h = f64::from(height.max(1)).min(work.size.height);
    let (left, bottom) = match anchor {
        Anchor::Resize(r) => (
            r.origin.x + r.size.width / 2.0 - w / 2.0,
            r.origin.y + r.size.height - h,
        ),
        Anchor::Search => (
            work.origin.x + work.size.width / 2.0 - w / 2.0,
            work.origin.y + work.size.height * 0.75 - h,
        ),
        Anchor::Pointer(p) => {
            // AppKit 的 y 轴向上。优先右下，空间不足时沿对应轴翻转。
            const GAP: f64 = 12.0;
            let left = if p.x + GAP + w <= work.origin.x + work.size.width {
                p.x + GAP
            } else {
                p.x - GAP - w
            };
            let bottom = if p.y - GAP - h >= work.origin.y {
                p.y - GAP - h
            } else {
                p.y + GAP
            };
            (left, bottom)
        }
    };
    let x = left
        .round()
        .clamp(work.origin.x, work.origin.x + (work.size.width - w));
    let y = bottom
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
    present(title, width, height, |_| Anchor::Search);
}

/// 主线程在指针附近显示超级面板，复用快捷窗的激活、圆角和置顶行为。
pub fn show_panel(title: &str, width: u32, height: u32) {
    present(title, width, height, Anchor::Pointer);
}

/// 主线程按指针选定屏幕，返回 screencapture -D 使用的从 1 开始的序号。
/// 指针位置不可用时回退到第一块屏幕。
pub fn capture_display() -> usize {
    let Some(mtm) = MainThreadMarker::new() else {
        return 1;
    };
    let pointer = NSEvent::mouseLocation();
    NSScreen::screens(mtm)
        .iter()
        .position(|screen| contains(screen.frame(), pointer))
        .map_or(1, |index| index + 1)
}

/// 主线程在取图时选定的屏幕上显示专用截图窗，覆盖菜单栏和 Dock。
/// 屏幕移除、窗口不存在或未在主线程调用时返回错误。
pub fn show_capture(title: &str, display: usize) -> Result<(), String> {
    let mut shown = false;
    with_launcher(title, |mtm, app, window| {
        let screens = NSScreen::screens(mtm);
        let Some(screen) = screens.iter().nth(display.saturating_sub(1)) else {
            return;
        };
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient,
        );
        window.setLevel(NSPopUpMenuWindowLevel);
        window.setHasShadow(false);
        window.setMovable(false);
        window.setAcceptsMouseMovedEvents(true);
        // frame 是逻辑点，不能用原图的物理像素给 Retina 窗口再次放大。
        window.setFrame_display(screen.frame(), true);
        activate(app);
        window.makeKeyAndOrderFront(None);
        shown = window.isVisible();
    });
    shown
        .then_some(())
        .ok_or_else(|| tr("无法打开屏幕选择器").into())
}

fn present(title: &str, width: u32, height: u32, anchor: impl FnOnce(NSPoint) -> Anchor) {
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
        let pointer = NSEvent::mouseLocation();
        if let Some(screen) = screen_at(mtm, pointer) {
            let rect = frame(screen.visibleFrame(), anchor(pointer), width, height);
            window.setFrame_display(rect, true);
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
        if let Some(screen) = window
            .screen()
            .or_else(|| screen_at(mtm, NSEvent::mouseLocation()))
        {
            let old = window.frame();
            let next = frame(screen.visibleFrame(), Anchor::Resize(old), width, height);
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
    fn opacity_rejects_missing_views_without_opening_windows() {
        assert!(!set_window_opacity(0, 60));
    }

    #[test]
    fn adjoining_displays_have_one_owner_for_the_shared_border() {
        let left = NSRect::new(NSPoint::new(-1440., -400.), NSSize::new(1440., 900.));
        let primary = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1200., 800.));
        let edge = NSPoint::new(0., 15.);
        assert!(!contains(left, edge));
        assert!(contains(primary, edge));
        assert!(contains(left, NSPoint::new(-1440., -400.)));
        assert!(!contains(left, NSPoint::new(-1440., 500.)));
    }

    #[test]
    fn anchored_to_screen_and_existing_top() {
        let work = NSRect::new(NSPoint::new(-1440., 40.), NSSize::new(1440., 880.));
        let first = frame(work, Anchor::Search, 760, 350);
        assert_eq!(first.origin, NSPoint::new(-1100., 350.));
        let expanded = frame(work, Anchor::Resize(first), 760, 520);
        assert_eq!(expanded.origin, NSPoint::new(-1100., 180.));
        assert_eq!(frame(work, Anchor::Resize(expanded), 1600, 1024), work);
    }

    #[test]
    fn panel_flips_at_edges_of_an_external_screen() {
        let work = NSRect::new(NSPoint::new(-1440., -900.), NSSize::new(1440., 860.));
        for (x, left) in [(-1400., -1388.), (-10., -422.)] {
            for (y, bottom) in [(-50., -362.), (-890., -878.)] {
                let panel = frame(work, Anchor::Pointer(NSPoint::new(x, y)), 400, 300);
                assert_eq!(panel.origin, NSPoint::new(left, bottom));
                assert_eq!(panel.size, NSSize::new(400., 300.));
            }
        }
    }

    #[test]
    fn panel_stays_in_visible_frame_on_small_displays() {
        let work = NSRect::new(NSPoint::new(35., 40.), NSSize::new(360., 240.));
        let panel = frame(work, Anchor::Pointer(NSPoint::new(200., 140.)), 260, 170);
        assert_eq!(panel.origin, NSPoint::new(35., 110.));
        assert_eq!(
            frame(work, Anchor::Pointer(NSPoint::new(0., 0.)), 500, 500),
            work
        );
    }
}
