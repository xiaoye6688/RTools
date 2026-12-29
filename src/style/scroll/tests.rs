use super::*;
use iced::{
    Point,
    advanced::clipboard,
    mouse::{Button::Left, Cursor, Event as Mouse, ScrollDelta},
    widget::Space,
};

const SIZE: Size = Size {
    width: 300.,
    height: 200.,
};
const HEIGHT: f32 = 1457. * 31.;

fn content(height: f32) -> Space {
    Space::new().width(Fill).height(height)
}

fn rows(height: f32) -> Element<'static, f32> {
    table("rows", content(height), |view| view.absolute_offset().y)
}

struct View {
    widget: Element<'static, f32>,
    renderer: Renderer,
    node: layout::Node,
    tree: Tree,
    messages: Vec<f32>,
}

impl View {
    fn new(mut widget: Element<'static, f32>) -> Self {
        let renderer = Renderer::new(crate::style::FONT, 14.into());
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, SIZE),
        );
        Self {
            widget,
            renderer,
            node,
            tree,
            messages: Vec::new(),
        }
    }

    fn send(&mut self, event: Event, point: Point) -> bool {
        let mut shell = Shell::new(&mut self.messages);
        self.widget.as_widget_mut().update(
            &mut self.tree,
            &event,
            Layout::new(&self.node),
            Cursor::Available(point),
            &self.renderer,
            &mut clipboard::Null,
            &mut shell,
            &Rectangle::with_size(SIZE),
        );
        shell.is_event_captured()
    }

    fn redraw(&mut self, point: Point) {
        self.send(
            Event::Window(window::Event::RedrawRequested(iced::time::Instant::now())),
            point,
        );
    }

    fn state(&self) -> &State {
        self.tree.state.downcast_ref::<State>()
    }
}

#[test]
fn reserve_space_only_for_overflow_unless_matching_a_table_header() {
    for height in [31., HEIGHT] {
        let normal = View::new(list(content(height)));
        let expected = if height > SIZE.height {
            SIZE.width - GUTTER
        } else {
            SIZE.width
        };
        assert_eq!(normal.node.children()[0].size().width, expected);
        let table = View::new(rows(height));
        let row = &table.node.children()[0].children()[0];
        assert_eq!(row.size().width, SIZE.width - TABLE_INSET.right);
        assert_eq!(
            table.state().rail(Layout::new(&table.node)).is_some(),
            height > SIZE.height
        );
    }
}

#[test]
fn dragging_beyond_the_rail_updates_the_virtual_list_and_releases() {
    let mut view = View::new(rows(HEIGHT));
    // Press in the transparent hit area to the left of the visible thumb.
    let start = Point::new(SIZE.width - GUTTER + 1., 6.);
    let end = Point::new(90., SIZE.height + 10.);
    assert!(view.send(Event::Mouse(Mouse::ButtonPressed(Left)), start));
    assert_eq!(view.state().offset, 0.);
    assert!(view.send(Event::Mouse(Mouse::CursorMoved { position: end }), end));
    assert!(view.send(Event::Mouse(Mouse::ButtonReleased(Left)), end));
    view.redraw(end);
    assert_eq!(view.messages.last(), Some(&(HEIGHT - SIZE.height)));
    assert!(view.state().grip.is_none());
    view.send(Event::Mouse(Mouse::CursorMoved { position: start }), start);
    assert_eq!(view.state().offset, HEIGHT - SIZE.height);
}

#[test]
fn clicking_the_rail_then_losing_focus_releases_the_grip_and_preserves_wheel_input() {
    let mut view = View::new(rows(HEIGHT));
    let middle = Point::new(SIZE.width - 6., SIZE.height / 2.);
    assert!(view.send(Event::Mouse(Mouse::ButtonPressed(Left)), middle));
    view.redraw(middle);
    let offset = (HEIGHT - SIZE.height) / 2.;
    assert_eq!(view.messages.last(), Some(&offset));
    view.send(Event::Window(window::Event::Unfocused), middle);
    assert!(view.state().grip.is_none());
    assert!(view.send(
        Event::Mouse(Mouse::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0., y: -32. },
        }),
        Point::new(60., 80.)
    ));
    // Viewport callbacks report the exact offset, drawing snaps to a pixel.
    assert_eq!(view.messages.last(), Some(&(offset + 32.)));
    assert_eq!(view.state().offset, (offset + 32.).round());
    let mut top = operation::scrollable::snap_to(
        Id::new("rows"),
        iced::widget::scrollable::RelativeOffset::START.into(),
    );
    view.widget.as_widget_mut().operate(
        &mut view.tree,
        Layout::new(&view.node),
        &view.renderer,
        &mut top,
    );
    view.redraw(middle);
    assert_eq!(view.state().offset, 0.);
    assert_eq!(view.messages.last(), Some(&0.));
}
