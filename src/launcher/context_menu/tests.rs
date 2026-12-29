use super::*;
use crate::launcher::pointer;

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
