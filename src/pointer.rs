//! Keep the press and release positions distinct even when they arrive in
//! one redraw. Iced passes a frame-wide cursor to the widget tree, while the
//! event stream still contains each intermediate CursorMoved position.
use super::Msg;
use iced::{
    Element, Event, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    mouse,
};

pub fn ordered(content: Element<'static, Msg>) -> Element<'static, Msg> {
    Element::new(PinRow(content))
}

struct PinRow(Element<'static, Msg>);
#[derive(Default)]
struct Position(Option<Point>);
impl Position {
    fn for_event(&mut self, event: &Event, current: mouse::Cursor) -> mouse::Cursor {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => self.0 = Some(*position),
            Event::Mouse(mouse::Event::CursorLeft | mouse::Event::CursorEntered)
            | Event::Window(iced::window::Event::Unfocused) => self.0 = None,
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_)) => {}
            _ => return current,
        }
        self.0.map(mouse::Cursor::Available).unwrap_or(current)
    }
}
impl Widget<Msg, Theme, Renderer> for PinRow {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Position>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Position::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.0)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.0))
    }
    fn size(&self) -> Size<Length> {
        self.0.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let ordered = tree
            .state
            .downcast_mut::<Position>()
            .for_event(event, cursor);
        self.0.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            ordered,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.0.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        )
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.0
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }
}

#[test]
fn drag_completed_in_one_redraw_uses_two_distinct_tiles() {
    use mouse::{Button::Left, Cursor::Available, Event::*};
    let a = Point::new(53., 216.);
    let b = Point::new(215., 216.);
    let mut last = Position::default();
    let mut send = |e| last.for_event(&Event::Mouse(e), Available(b)).position();
    send(CursorMoved { position: a });
    assert_eq!(send(ButtonPressed(Left)), Some(a));
    send(CursorMoved { position: b });
    assert_eq!(send(ButtonReleased(Left)), Some(b));
}
