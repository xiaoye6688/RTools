use super::{Msg, context_menu::Target};
use crate::style::pointer::{Space, right_click};
use iced::Element;

pub fn target(source: Target, content: impl Into<Element<'static, Msg>>) -> Element<'static, Msg> {
    let space = match source {
        Target::Workspace(_) => Space::Scrolled,
        Target::Entry(_) => Space::Window,
    };
    right_click(content, space, move |point| Msg::MenuAt(source, point))
}
