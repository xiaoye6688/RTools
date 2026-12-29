//! Keep the press and release positions distinct even when they arrive in
//! one redraw. Iced passes a frame-wide cursor to the widget tree, while the
//! event stream still contains each intermediate CursorMoved position.
use iced::{
    Element, Event, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    mouse,
};

/// Scrolled rows use content coordinates for hit testing and window coordinates for menus.
#[derive(Clone, Copy)]
pub(crate) enum Space {
    Window,
    Scrolled,
}

pub(crate) fn right_click<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    space: Space,
    on_press: impl Fn(Point) -> M + 'a,
) -> Element<'a, M> {
    Element::new(ItemArea(content.into(), space, on_press))
}

struct ItemArea<'a, M, F>(Element<'a, M>, Space, F);
#[derive(Default)]
struct Position(Option<Point>);
impl Position {
    fn for_event(&mut self, event: &Event, current: mouse::Cursor) -> mouse::Cursor {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => self.0 = Some(*position),
            Event::Mouse(mouse::Event::CursorLeft | mouse::Event::CursorEntered)
            | Event::Window(iced::window::Event::Unfocused | iced::window::Event::Resized(_)) => {
                self.0 = None
            }
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_)) => {}
            _ => return current,
        }
        self.0.map(mouse::Cursor::Available).unwrap_or(current)
    }
}
impl<M, F: Fn(Point) -> M> Widget<M, Theme, Renderer> for ItemArea<'_, M, F> {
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
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let ordered = tree
            .state
            .downcast_mut::<Position>()
            .for_event(event, cursor);
        // 列表可以滚动，命中测试用滚动区换算过的坐标，菜单定位仍用窗口坐标。
        let hit = match self.1 {
            Space::Scrolled => cursor,
            Space::Window => ordered,
        };
        // 仅在按下右键时发送坐标，不让每次移动鼠标都重建整张应用列表。
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
        ) && let Some(point) = ordered.position()
            && hit.is_over(layout.bounds())
            && hit.is_over(*viewport)
        {
            shell.publish((self.2)(point));
            shell.capture_event();
            return;
        }
        self.0.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            hit,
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

// 优先向右下展开，靠边时翻转，短窗口则将整个菜单限制在可见区域。
pub(crate) fn axis(cursor: f32, span: f32, available: f32) -> f32 {
    let end = (available - span - 8.).max(8.);
    let start = if cursor + 3. <= end {
        cursor + 3.
    } else {
        cursor - span - 3.
    };
    start.round().clamp(8., end)
}
