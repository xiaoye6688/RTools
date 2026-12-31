use super::*;
use iced::keyboard::{self, Location, Modifiers, key::Physical};
use iced::mouse::{Button, Cursor, Event as Mouse};

fn sample() -> Editor {
    let pixels: Vec<u8> = (0..16).flat_map(|v| [v, 50, 100, 255]).collect();
    // 使用单个虚拟显示器，不让 Editor::new 查询真实桌面和鼠标位置。
    Editor {
        id: window::Id::unique(),
        display: 0,
        frame: Handle::from_rgba(4, 4, pixels),
        monitor: Rectangle::with_size(Size::new(1., 1.)),
        selection: Selection::default(),
        error: None,
        busy: false,
        focused: false,
    }
}

fn pointer_events(editor: &Editor, size: Size, cursor: Point, events: &[Mouse]) -> Vec<Msg> {
    use iced::{
        Renderer,
        advanced::{Layout, Shell, clipboard, layout, widget::Tree},
    };
    let renderer = Renderer::new(crate::style::FONT, 14.into());
    let mut view = editor.view();
    let mut tree = Tree::new(&view);
    let layout =
        view.as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    // 一帧里的事件共享最终光标位置，控件必须保留每次移动的原始坐标。
    let mut messages = Vec::new();
    for event in events {
        view.as_widget_mut().update(
            &mut tree,
            &iced::Event::Mouse(*event),
            Layout::new(&layout),
            Cursor::Available(cursor),
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
    }
    messages
}

#[test]
fn drag_emits_original_points_without_exporting_on_release() {
    let size = Size::new(800., 600.);
    let start = Point::new(670., 440.);
    let end = Point::new(120., 150.);
    let messages = pointer_events(
        &sample(),
        size,
        end,
        &[
            Mouse::CursorMoved { position: start },
            Mouse::ButtonPressed(Button::Left),
            Mouse::CursorMoved { position: end },
            Mouse::ButtonReleased(Button::Left),
        ],
    );
    assert!(matches!(
        messages.as_slice(),
        [Msg::Screen(Event::Press(a, viewport)), Msg::Screen(Event::Drag(b)), Msg::Screen(Event::Release(c))]
            if (*a, *viewport, *b, *c) == (start, size, end, end)
    ));
}

#[test]
fn right_click_cancels_and_suppresses_trailing_drag_events() {
    let point = Point::new(100., 150.);
    let messages = pointer_events(
        &sample(),
        Size::new(800., 600.),
        point,
        &[
            Mouse::CursorMoved { position: point },
            Mouse::ButtonPressed(Button::Left),
            Mouse::ButtonPressed(Button::Right),
            Mouse::ButtonReleased(Button::Right),
            Mouse::CursorMoved {
                position: Point::new(180., 160.),
            },
            Mouse::ButtonReleased(Button::Left),
        ],
    );
    assert!(matches!(
        messages.as_slice(),
        [Msg::Screen(Event::Press(..)), Msg::Screen(Event::Cancel)]
    ));
}

#[test]
fn wide_and_compact_toolbar_copy_does_not_start_a_drag_underneath() {
    for width in [800., 480.] {
        let size = Size::new(width, 400.);
        let mut editor = sample();
        editor.selection.full(size);
        // 全屏选区把工具栏放在选框内。只检查产生的消息，不执行复制任务。
        let position = Point::new(width - 90., size.height - 34.);
        let messages = pointer_events(
            &editor,
            size,
            position,
            &[
                Mouse::CursorMoved { position },
                Mouse::ButtonPressed(Button::Left),
                Mouse::ButtonReleased(Button::Left),
            ],
        );
        assert!(
            matches!(
                messages.as_slice(),
                [Msg::Screen(Event::Run(Command::Copy))]
            ),
            "工具栏未单独接收复制点击，窗口宽度 {width}"
        );
    }
}

#[test]
fn export_uses_clean_pixels_and_rejects_out_of_bounds() {
    let mut e = sample();
    e.selection.press(Point::new(1., 1.), Size::new(4., 4.));
    e.selection.update(Point::new(3., 3.), true);
    let region = e.pixels().unwrap();
    let png = export::crop(&e.frame, region).unwrap();
    let data = image::load_from_memory(&png).unwrap().into_rgba8();
    assert_eq!(data.dimensions(), (2, 2));
    assert_eq!(
        export::crop_pixels(&e.frame, region).unwrap(),
        data.as_raw().as_slice()
    );
    assert_eq!(
        data.pixels().map(|p| p[0]).collect::<Vec<_>>(),
        vec![5, 6, 9, 10]
    );
    assert!(
        export::crop(
            &e.frame,
            Rectangle {
                x: u32::MAX,
                ..region
            }
        )
        .is_err()
    );
}

#[test]
fn oversized_selection_stays_editable_until_resized_for_the_tool() {
    for command in [Command::Ocr, Command::Convert, Command::Qr] {
        let mut editor = sample();
        // 只需帧的实际像素尺寸。使用空缓冲，不分配 8K 图，也不执行后台任务。
        editor.frame = Handle::from_rgba(7680, 4320, Vec::<u8>::new());
        let size = Size::new(800., 600.);
        editor.selection.full(size);
        let original = editor.pixels().unwrap();
        assert_eq!(editor.export(command).units(), 0);
        assert_eq!(editor.pixels(), Some(original));
        assert!(editor.error.is_some() && !editor.busy);

        editor.selection.press(Point::new(799., 599.), size);
        editor.selection.update(Point::new(400., 300.), true);
        let _ = editor.export(command);
        assert!(editor.error.is_none() && editor.busy);
    }
}

#[test]
fn enter_uses_copy_only_after_a_finished_selection() {
    let mut e = sample();
    let key = |repeat| {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: Physical::Code(keyboard::key::Code::Enter),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: None,
            repeat,
        })
    };
    assert!(matches!(
        e.window_event(key(false)),
        Some(Event::Run(Command::Copy))
    ));
    assert!(e.window_event(key(true)).is_none());
    let _ = e.export(Command::Copy);
    assert!(!e.busy);
    e.selection.press(Point::new(0., 0.), Size::new(4., 4.));
    e.selection.update(Point::new(2., 2.), false);
    let _ = e.export(Command::Copy);
    assert!(!e.busy);
    e.selection.update(Point::new(2., 2.), true);
    // 不轮询 Task，不读写真实剪贴板。
    let _ = e.export(Command::Copy);
    assert!(e.busy);
    assert!(e.export(Command::Copy).units() == 0);
}
