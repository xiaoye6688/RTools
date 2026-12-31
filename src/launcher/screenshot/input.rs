//! 原始移动事件保留按下和松开的先后坐标，即便一次重绘内完成整个拖动。
use super::{Event as Action, Msg, Selection};
use iced::{
    Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    mouse,
};

pub(super) struct Surface<'a>(pub &'a Selection);

#[derive(Default)]
struct Pointer {
    last: Option<Point>,
    down: bool,
}

impl Widget<Msg, Theme, Renderer> for Surface<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Pointer>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Pointer::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        let Event::Mouse(event) = event else { return };
        let pointer = tree.state.downcast_mut::<Pointer>();
        let bounds = layout.bounds();
        let position = pointer.last.or_else(|| cursor.position_in(bounds));
        let action = match event {
            mouse::Event::CursorMoved { position } => {
                pointer.last = Some(*position);
                if !pointer.down {
                    return;
                }
                Action::Drag(*position)
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let Some(point) = position else { return };
                pointer.down = true;
                Action::Press(point, bounds.size())
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if pointer.down => {
                pointer.down = false;
                let Some(point) = position else { return };
                Action::Release(point)
            }
            mouse::Event::ButtonPressed(mouse::Button::Right) => {
                // 取消后，同一帧剩余的移动和左键松开不能再更新选区。
                pointer.down = false;
                Action::Cancel
            }
            _ => return,
        };
        shell.publish(Msg::Screen(action));
        shell.capture_event();
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        _: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        cursor
            .position()
            .map_or(mouse::Interaction::None, |p| self.0.cursor(p))
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}
