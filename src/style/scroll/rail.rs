//! A thin thumb with a wider hit area. Drawing and dragging share the same geometry.
use crate::style::palette;
use iced::{
    Border, Color, Point, Rectangle, Renderer, Theme,
    advanced::{Renderer as _, renderer},
};

pub(super) const GUTTER: f32 = 14.;
const MIN_THUMB: f32 = 28.;

#[derive(Clone, Copy)]
pub(super) struct Rail {
    pub area: Rectangle,
    thumb: Rectangle,
    travel: f32,
    overflow: f32,
}

impl Rail {
    pub fn new(bounds: Rectangle, content_height: f32, offset: f32) -> Option<Self> {
        let overflow = content_height - bounds.height;
        if overflow <= 0. || bounds.height <= 0. || bounds.width < GUTTER {
            return None;
        }
        let area = Rectangle {
            x: bounds.x + bounds.width - GUTTER,
            width: GUTTER,
            ..bounds
        };
        // Leave room for motion even in a very short translation preview.
        let height =
            (area.height * area.height / content_height).max(MIN_THUMB.min(area.height * 0.75));
        let travel = area.height - height;
        if travel <= 0. {
            return None;
        }
        let thumb = Rectangle {
            y: area.y + travel * (offset / overflow).clamp(0., 1.),
            height,
            ..area
        };
        Some(Self {
            area,
            thumb,
            travel,
            overflow,
        })
    }

    /// Keep a press on the thumb stationary. A track click centers it under the cursor.
    pub fn press(&self, point: Point) -> (f32, Option<f32>) {
        if self.thumb.contains(point) {
            (point.y - self.thumb.y, None)
        } else {
            let grip = self.thumb.height / 2.;
            (grip, Some(self.offset(point.y, grip)))
        }
    }

    pub fn offset(&self, y: f32, grip: f32) -> f32 {
        ((y - self.area.y - grip) / self.travel).clamp(0., 1.) * self.overflow
    }

    pub fn draw(self, renderer: &mut Renderer, theme: &Theme, hover: bool, dragging: bool) {
        let colors = palette(theme);
        let active = hover || dragging;
        if active {
            pill(
                renderer,
                self.area,
                10.,
                Color {
                    a: 0.06,
                    ..colors.fg
                },
            );
        }
        let opacity = if dragging {
            0.78
        } else if hover {
            0.58
        } else {
            0.35
        };
        pill(
            renderer,
            self.thumb,
            if active { 7. } else { 5. },
            Color {
                a: opacity,
                ..colors.fg
            },
        );
    }
}

fn pill(renderer: &mut Renderer, area: Rectangle, width: f32, color: Color) {
    let bounds = Rectangle {
        x: area.center_x() - width / 2.,
        width,
        ..area
    };
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border::default().rounded(width / 2.),
            ..Default::default()
        },
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Rectangle = Rectangle {
        x: 20.,
        y: 215.,
        width: 720.,
        height: 270.,
    };
    const PROCESSES: f32 = 1457. * 31.;

    #[test]
    fn long_process_list_has_a_grabbable_thumb_at_both_ends() {
        let start = Rail::new(VIEW, PROCESSES, 0.).unwrap();
        assert_eq!(start.thumb.height, MIN_THUMB);
        assert_eq!(start.thumb.y, VIEW.y);
        assert_eq!(start.area.x, VIEW.x + VIEW.width - GUTTER);
        let last = PROCESSES - VIEW.height;
        let end = Rail::new(VIEW, PROCESSES, last).unwrap();
        assert_eq!(end.thumb.y + end.thumb.height, VIEW.y + VIEW.height);
        assert_eq!(start.offset(1000., 3.), last);
        assert_eq!(end.offset(0., 8.), 0.);
    }

    #[test]
    fn track_click_centers_and_grabbing_off_center_does_not_jump() {
        let start = Rail::new(VIEW, PROCESSES, 0.).unwrap();
        let (_, target) = start.press(start.area.center());
        let y = target.unwrap();
        assert_eq!(y, (PROCESSES - VIEW.height) / 2.);
        let middle = Rail::new(VIEW, PROCESSES, y).unwrap();
        let point = Point::new(middle.area.center_x(), middle.thumb.y + 4.);
        assert_eq!(middle.press(point), (4., None));
        assert_eq!(middle.offset(point.y, 4.), y);
        let below = Point::new(point.x, middle.thumb.y + middle.thumb.height);
        assert!(middle.press(below).1.unwrap() > y);
    }

    #[test]
    fn short_previews_still_scroll_and_content_that_fits_has_no_rail() {
        let preview = Rectangle {
            height: 24.,
            ..VIEW
        };
        let bar = Rail::new(preview, 300., 0.).unwrap();
        assert!(bar.thumb.height < preview.height);
        assert_eq!(bar.offset(500., 8.), 276.);
        assert!(Rail::new(VIEW, VIEW.height, 0.).is_none());
        assert!(Rail::new(VIEW, 31., 0.).is_none());
    }
}
