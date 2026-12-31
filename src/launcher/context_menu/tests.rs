use super::*;
use crate::launcher::pointer;

#[test]
fn repainting_one_tile_does_not_darken_the_rest_of_the_menu() {
    use iced::{
        Color, Rectangle, Renderer, Theme,
        advanced::{Layout, graphics::Viewport, layout, renderer, widget::Tree},
        mouse::Cursor,
    };
    use resvg::tiny_skia::{Mask, Pixmap};

    // 模拟 125% 缩放下，右键菜单覆盖最近使用的第三个图标，悬停仅刷新图标所在小块。
    let size = Size::new(760., 426.);
    let window = Rectangle::with_size(size);
    let tile = Rectangle::new(Point::new(176., 88.), Size::new(76., 80.));
    let viewport = Viewport::with_physical_size(Size::new(950, 533), 1.25);
    for theme in [Theme::Light, Theme::Dark] {
        let menu = Menu {
            position: Point::new(206., 94.),
            target: Target::Entry(2),
            item: tool_item("calendar"),
            actions: vec![Open, Pin, Reveal, CopyPath, Forget],
            highlight: None,
        };
        let mut renderer = Renderer::new(style::FONT, 14.into());
        let mut view = menu.view(size);
        let mut tree = Tree::new(&view);
        let layout = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &theme,
            &renderer::Style::default(),
            Layout::new(&layout),
            Cursor::Unavailable,
            &window,
        );
        let mut pixels = Pixmap::new(950, 533).unwrap();
        let mut mask = Mask::new(950, 533).unwrap();
        renderer.draw(
            &mut pixels.as_mut(),
            &mut mask,
            &viewport,
            &[window],
            Color::TRANSPARENT,
        );
        let before = pixels.clone();
        // 全帧自检会跳过局部重绘，只有复用同一块像素缓冲区才能发现阴影叠加。
        for _ in 0..3 {
            renderer.draw(
                &mut pixels.as_mut(),
                &mut mask,
                &viewport,
                &[tile],
                Color::TRANSPARENT,
            );
        }
        assert_eq!(pixels.pixel(455, 228), before.pixel(455, 228));
        assert_eq!(pixels.pixel(455, 228).unwrap().alpha(), 255);
        for y in 100..390 {
            for x in 320..550 {
                assert_eq!(pixels.pixel(x, y), before.pixel(x, y), "pixel ({x}, {y})");
            }
        }
    }
}

#[test]
fn flips_near_edges_and_stays_inside_compact_windows() {
    assert_eq!(axis(30., MENU_WIDTH, 760.), 33.);
    assert_eq!(axis(730., MENU_WIDTH, 760.), 519.);
    for h in [202., 250., 426., 514.] {
        for y in [0., 12., 124., h - 1.] {
            let top = axis(y, 180., h);
            assert!(top >= 8. && top + 180. <= h - 8.);
        }
    }
}

#[test]
fn context_clicks_cannot_trigger_the_underlying_button() {
    use iced::{
        Event, Rectangle, Renderer,
        advanced::{Layout, Shell, clipboard, layout, widget::Tree},
        mouse::{Button, Cursor, Event as Mouse},
    };
    // 将原生同类事件直接送入实际组件树，不操作系统鼠标和用户的应用。
    let position = Point::new(40., 40.);
    let target = Target::Entry(2);
    let menu = Menu {
        position,
        target,
        item: tool_item("calendar"),
        actions: vec![Open, Pin],
        highlight: None,
    };
    let renderer = Renderer::new(style::FONT, 14.into());
    let click = |popup, point, which| {
        let base = pointer::target(
            target,
            button("日历")
                .width(Fill)
                .height(Fill)
                .on_press(Msg::Submit),
        );
        let mut view = Menu::layer(popup, base);
        let mut tree = Tree::new(&view);
        let size = Size::new(480., 280.);
        let layout = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        let mut messages = Vec::new();
        for event in [
            Mouse::CursorMoved { position: point },
            Mouse::ButtonPressed(which),
            Mouse::ButtonReleased(which),
        ] {
            view.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&layout),
                Cursor::Available(point),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
        }
        messages
    };
    assert!(matches!(
        click(None, position, Button::Left).as_slice(),
        [Msg::Submit]
    ));
    assert!(
        matches!(click(None, position, Button::Right).as_slice(), [Msg::MenuAt(t, p)] if *t == target && *p == position)
    );
    let outside = Point::new(310., 110.);
    assert!(matches!(
        click(Some(&menu), outside, Button::Left).as_slice(),
        [Msg::CloseMenu]
    ));
    assert!(
        matches!(click(Some(&menu), outside, Button::Right).as_slice(), [Msg::MenuAt(_, p)] if *p == outside)
    );
    let commands = click(Some(&menu), Point::new(90., 104.), Button::Left);
    assert!(
        matches!(
            commands.as_slice(),
            [Msg::MenuHover(Pin), Msg::MenuPick(Pin)]
        ),
        "{commands:?}"
    );
}
