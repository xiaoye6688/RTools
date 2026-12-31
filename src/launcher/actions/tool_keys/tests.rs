use super::*;
use iced::{
    Point,
    advanced::clipboard,
    keyboard::{
        Location,
        key::{Code, Physical},
    },
    mouse::{Button, Cursor},
    widget::text_editor,
};

#[derive(Default)]
struct Writes(Vec<String>);

impl Clipboard for Writes {
    fn read(&self, _: clipboard::Kind) -> Option<String> {
        None
    }

    fn write(&mut self, _: clipboard::Kind, text: String) {
        self.0.push(text);
    }
}

// 真正的编辑器收到合成事件，剪贴板只在内存中记录。
#[test]
fn result_shortcut_never_writes_the_selected_source() {
    let mut content = text_editor::Content::with_text("source");
    content.perform(text_editor::Action::SelectAll);
    let editor = text_editor(&content).on_action(|_| Msg::Back);
    let mut view = Launcher::tool_content(editor.into());
    let renderer = Renderer::new(crate::style::FONT, 14.into());
    let mut tree = Tree::new(&view);
    let size = Size::new(300., 130.);
    let node =
        view.as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let mut writes = Writes::default();
    let mut send = |event, writes: &mut Writes| {
        view.as_widget_mut().update(
            &mut tree,
            &event,
            Layout::new(&node),
            Cursor::Available(Point::new(10., 10.)),
            &renderer,
            writes,
            &mut Shell::new(&mut Vec::new()),
            &Rectangle::with_size(size),
        );
    };
    send(
        Event::Mouse(mouse::Event::ButtonPressed(Button::Left)),
        &mut writes,
    );
    send(
        Event::Mouse(mouse::Event::ButtonReleased(Button::Left)),
        &mut writes,
    );
    let copy = |modifiers| {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Character("c".into()),
            modified_key: Key::Character("C".into()),
            physical_key: Physical::Code(Code::KeyC),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    };
    send(copy(Modifiers::COMMAND | Modifiers::SHIFT), &mut writes);
    assert!(writes.0.is_empty());
    send(copy(Modifiers::COMMAND), &mut writes);
    assert_eq!(writes.0, ["source"]);
}
