use super::*;
use iced::{
    Point, Rectangle, Renderer, Size, Theme,
    advanced::{Layout, graphics::Viewport, layout, renderer, widget::Tree},
    mouse::Cursor,
};
use resvg::tiny_skia::{Mask, Pixmap};

#[test]
fn hovering_one_link_does_not_darken_the_dialog_or_backdrop() {
    for theme in [Theme::Light, Theme::Dark] {
        for scale in [1., 1.25] {
            check_repaint(&theme, scale);
        }
    }
}

fn check_repaint(theme: &Theme, scale: f32) {
    let size = Size::new(1020., 680.);
    let scene = Rectangle::with_size(size);
    let width = (size.width * scale) as u32;
    let height = (size.height * scale) as u32;
    let viewport = Viewport::with_physical_size(Size::new(width, height), scale);
    let mut dialog = Dialog::default();
    let _ = dialog.handle(Event::Show, true);
    let mut view = dialog.overlay(container(Space::new()).width(Fill).height(Fill).into());
    let mut renderer = Renderer::new(style::FONT, 14.into());
    let mut tree = Tree::new(&view);
    let layout =
        view.as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    view.as_widget().draw(
        &tree,
        &mut renderer,
        theme,
        &renderer::Style::default(),
        Layout::new(&layout),
        Cursor::Unavailable,
        &scene,
    );

    let mut pixels = Pixmap::new(width, height).unwrap();
    let mut mask = Mask::new(width, height).unwrap();
    let mut draw = |pixels: &mut Pixmap, mask: &mut Mask, damage: Rectangle| {
        renderer.draw(
            &mut pixels.as_mut(),
            mask,
            &viewport,
            &[damage],
            Color::WHITE,
        );
    };
    draw(&mut pixels, &mut mask, scene);
    let before = pixels.clone();
    // 同一块像素缓冲区连续局部重绘，整帧截图看不到越过脏区的阴影。
    for y in [312., 352., 392., 312., 352., 392.] {
        draw(
            &mut pixels,
            &mut mask,
            Rectangle::new(Point::new(320., y), Size::new(380., 36.)),
        );
    }
    for y in 0..height {
        if (300. * scale..440. * scale).contains(&(y as f32)) {
            continue;
        }
        let row = y as usize * width as usize * 4;
        let range = row..row + width as usize * 4;
        assert!(
            before.data()[range.clone()] == pixels.data()[range],
            "y={y} scale={scale}"
        );
    }
}
