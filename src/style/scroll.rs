//! Shared vertical lists. Iced keeps scrolling, focus, touch panning, and overlays.
//! Its built-in thumb shrinks to 2 px for long lists, so we draw and drag our own.
mod rail;
#[cfg(test)]
mod tests;

use iced::{
    Element, Event, Fill, Length, Padding, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, overlay, renderer,
        widget::{Id, Operation, Tree, operation, tree},
    },
    mouse,
    widget::{
        container,
        scrollable::{AbsoluteOffset, Direction, Scrollable, Scrollbar, Viewport},
    },
    window,
};
use rail::{GUTTER, Rail};

/// Reserve space for the rail only when the content overflows.
pub(crate) fn list<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    wrap(
        Scrollable::new(content),
        Scrollbar::hidden().spacing(GUTTER),
    )
}

/// A list addressable by Iced's scroll and focus operations.
pub(crate) fn named<'a, M: 'a>(
    id: impl Into<Id>,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    wrap(
        Scrollable::new(content).id(id),
        Scrollbar::hidden().spacing(GUTTER),
    )
}

/// Use the same inset on header and rows, even when filtering removes the scrollbar.
pub(crate) const TABLE_INSET: Padding = Padding {
    right: GUTTER,
    ..Padding::ZERO
};

pub(crate) fn table<'a, M: 'a>(
    id: impl Into<Id>,
    content: impl Into<Element<'a, M>>,
    on_scroll: impl Fn(Viewport) -> M + 'a,
) -> Element<'a, M> {
    let rows = container(content).width(Fill).padding(TABLE_INSET);
    wrap(
        Scrollable::new(rows).id(id).on_scroll(on_scroll),
        Scrollbar::hidden(),
    )
}

fn wrap<'a, M: 'a>(inner: Scrollable<'a, M>, bar: Scrollbar) -> Element<'a, M> {
    Element::new(Frame(
        inner
            .direction(Direction::Vertical(bar))
            .width(Fill)
            .height(Fill)
            .into(),
    ))
}

struct Frame<'a, M>(Element<'a, M>);

#[derive(Default)]
struct State {
    offset: f32,
    content_height: f32,
    seek: Option<f32>,
    grip: Option<f32>,
    hovered: bool,
}

// Read the native offset after scrolling, resizing, or an external scroll_to.
// Never visit the rows themselves or change the position of nested lists.
impl Operation for State {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        content: Rectangle,
        translation: Vector,
        scroll: &mut dyn operation::Scrollable,
    ) {
        self.content_height = content.height;
        self.offset = translation.y;
        if let Some(y) = self.seek.take() {
            scroll.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(y),
            });
            // Match Iced’s pixel-aligned translation for the next event in this frame.
            self.offset = y.round();
        }
    }
}

impl State {
    fn rail(&self, layout: Layout<'_>) -> Option<Rail> {
        Rail::new(layout.bounds(), self.content_height, self.offset)
    }

    fn handle(&mut self, event: &Event, rail: Rail, cursor: mouse::Cursor) -> bool {
        use mouse::{Button::Left, Event as Mouse};
        match event {
            Event::Mouse(Mouse::ButtonPressed(Left)) if cursor.is_over(rail.area) => {
                let Some(point) = cursor.position() else {
                    return false;
                };
                let (grip, target) = rail.press(point);
                self.grip = Some(grip);
                self.seek = target;
                true
            }
            Event::Mouse(Mouse::CursorMoved { .. }) if self.grip.is_some() => {
                if let (Some(point), Some(grip)) = (cursor.land().position(), self.grip) {
                    self.seek = Some(rail.offset(point.y, grip));
                }
                true
            }
            Event::Mouse(Mouse::ButtonReleased(Left)) => self.grip.take().is_some(),
            Event::Window(window::Event::Unfocused) => {
                self.grip = None;
                false
            }
            _ => false,
        }
    }
}

impl<M> Frame<'_, M> {
    fn sync(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) {
        let state = tree.state.downcast_mut::<State>();
        self.0
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, state);
        if state.rail(layout).is_none() {
            state.grip = None;
            state.hovered = false;
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Frame<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.0)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.0));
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
        let node = self
            .0
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        self.sync(tree, Layout::new(&node), renderer);
        node
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.0
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
        self.sync(tree, layout, renderer);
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
        let state = tree.state.downcast_mut::<State>();
        let mut handled = false;
        if let Some(rail) = state.rail(layout) {
            let hover = cursor.is_over(rail.area)
                && cursor.is_over(*viewport)
                && !matches!(event, Event::Window(window::Event::Unfocused));
            if hover != state.hovered {
                state.hovered = hover;
                shell.request_redraw();
            }
            if (hover || state.grip.is_some()) && state.handle(event, rail, cursor) {
                shell.capture_event();
                shell.request_redraw();
                handled = true;
            }
        }
        if !handled {
            self.0.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        self.sync(tree, layout, renderer);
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
        );
        let state = tree.state.downcast_ref::<State>();
        if let Some(rail) = state.rail(layout)
            && let Some(visible) = rail.area.intersection(viewport)
        {
            renderer.with_layer(visible, |renderer| {
                rail.draw(renderer, theme, state.hovered, state.grip.is_some());
            });
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if state.grip.is_some() {
            return mouse::Interaction::Grabbing;
        }
        if state.hovered {
            return mouse::Interaction::Grab;
        }
        self.0
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.0.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
