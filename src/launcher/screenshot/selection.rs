//! 选区用窗口逻辑坐标交互，导出时按实际画布尺寸换算到快照像素。
use iced::{Point, Rectangle, Size, mouse};

const GRIP: f32 = 7.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    New,
    Move,
    Resize(i8, i8),
}

#[derive(Clone, Copy)]
struct Drag {
    origin: Point,
    original: Rectangle,
    hit: Hit,
}

#[derive(Default)]
pub(super) struct Selection {
    pub rect: Option<Rectangle>,
    pub size: Size,
    drag: Option<Drag>,
}

fn hit(rect: Option<Rectangle>, p: Point) -> Hit {
    let Some(r) = rect else { return Hit::New };
    if !r.expand(GRIP).contains(p) {
        return Hit::New;
    }
    let edge = |x: f32, start: f32, width: f32| {
        let d = x - start;
        if d <= GRIP.min(width / 3.) {
            -1
        } else if width - d <= GRIP.min(width / 3.) {
            1
        } else {
            0
        }
    };
    match (edge(p.x, r.x, r.width), edge(p.y, r.y, r.height)) {
        (0, 0) => Hit::Move,
        (x, y) => Hit::Resize(x, y),
    }
}

fn axis(start: f32, length: f32, delta: f32, direction: i8, max: f32) -> (f32, f32) {
    let end = start + length;
    match direction {
        -1 => {
            let x = (start + delta).clamp(0., (end - 1.).max(0.));
            (x, end - x)
        }
        1 => (start, (length + delta).clamp(1., (max - start).max(1.))),
        _ => (start, length),
    }
}

impl Selection {
    pub fn cursor(&self, point: Point) -> mouse::Interaction {
        use mouse::Interaction::*;
        match self.drag.map_or_else(|| hit(self.rect, point), |d| d.hit) {
            Hit::New => Crosshair,
            Hit::Move => Move,
            Hit::Resize(0, _) => ResizingVertically,
            Hit::Resize(_, 0) => ResizingHorizontally,
            Hit::Resize(x, y) if x == y => ResizingDiagonallyDown,
            Hit::Resize(_, _) => ResizingDiagonallyUp,
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn full(&mut self, size: Size) {
        self.size = size;
        self.drag = None;
        self.rect = Some(Rectangle::new(Point::ORIGIN, size));
    }

    pub fn press(&mut self, point: Point, size: Size) {
        self.size = size;
        self.drag = Some(Drag {
            origin: point,
            original: self.rect.unwrap_or_default(),
            hit: hit(self.rect, point),
        });
        self.update(point, false);
    }

    pub fn update(&mut self, p: Point, released: bool) {
        let Some(drag) = self.drag else { return };
        let a = drag.origin;
        let r = drag.original;
        let w = self.size.width;
        let h = self.size.height;
        let (x, y) = (p.x.clamp(0., w), p.y.clamp(0., h));
        let rect = match drag.hit {
            Hit::New => Rectangle {
                x: x.min(a.x),
                y: y.min(a.y),
                width: (x - a.x).abs(),
                height: (y - a.y).abs(),
            },
            Hit::Move => Rectangle {
                x: (r.x + x - a.x).clamp(0., (w - r.width).max(0.)),
                y: (r.y + y - a.y).clamp(0., (h - r.height).max(0.)),
                ..r
            },
            Hit::Resize(dx, dy) => {
                let (x, width) = axis(r.x, r.width, x - a.x, dx, w);
                let (y, height) = axis(r.y, r.height, y - a.y, dy, h);
                Rectangle {
                    x,
                    y,
                    width,
                    height,
                }
            }
        };
        self.rect = (rect.width >= 1. && rect.height >= 1.).then_some(rect);
        if released {
            self.drag = None;
        }
    }

    pub fn pixels(&self, width: u32, height: u32) -> Option<Rectangle<u32>> {
        let r = self.rect?;
        if width == 0 || height == 0 || self.size.width <= 0. || self.size.height <= 0. {
            return None;
        }
        let scale = |x: f32, length: f32, viewport: f32, pixels: u32| {
            let ratio = pixels as f32 / viewport;
            let first = ((x * ratio).round() as u32).min(pixels - 1);
            let end = (((x + length) * ratio).round() as u32).clamp(first + 1, pixels);
            (first, end - first)
        };
        let (x, width) = scale(r.x, r.width, self.size.width, width);
        let (y, height) = scale(r.y, r.height, self.size.height, height);
        Some(Rectangle {
            x,
            y,
            width,
            height,
        })
    }
}

/// 优先紧贴选区右下角。下方放不下时翻到上方，全屏选区则放在选框内侧。
pub(super) fn toolbar(r: Rectangle, monitor: Rectangle, size: Size) -> Point {
    let gap = 10.;
    let min_x = monitor.x + gap;
    let min_y = monitor.y + gap;
    let max_x = (monitor.x + monitor.width - size.width - gap).max(min_x);
    let max_y = (monitor.y + monitor.height - size.height - gap).max(min_y);
    let below = r.y + r.height + gap;
    let above = r.y - size.height - gap;
    let y = if below <= max_y {
        below
    } else if above >= min_y {
        above
    } else {
        r.y + r.height - gap - size.height
    };
    Point::new(
        (r.x + r.width - size.width).clamp(min_x, max_x),
        y.clamp(min_y, max_y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_drag_move_resize_and_retina_crop() {
        let size = Size::new(800., 600.);
        let mut s = Selection::default();
        s.press(Point::new(300., 200.), size);
        s.update(Point::new(100., 60.), true);
        assert_eq!(
            s.pixels(1600, 1200),
            Some(Rectangle {
                x: 200,
                y: 120,
                width: 400,
                height: 280
            })
        );
        s.press(Point::new(160., 110.), size);
        s.update(Point::new(900., 800.), true);
        assert_eq!(s.rect.unwrap().position(), Point::new(600., 460.));
        s.press(Point::new(600., 460.), size);
        s.update(Point::new(540., 420.), true);
        assert_eq!(s.rect.unwrap().size(), Size::new(260., 180.));
        s.press(Point::new(30., 20.), size);
        s.update(Point::new(30., 20.), true);
        assert!(s.rect.is_none());
        s.full(size);
        assert_eq!(s.pixels(1000, 750).unwrap().width, 1000);
    }

    #[test]
    fn toolbar_flips_and_clamps_to_the_active_monitor() {
        let monitor = Rectangle::new(Point::new(800., 50.), Size::new(1000., 700.));
        let size = Size::new(540., 44.);
        let r = Rectangle::new(Point::new(830., 100.), Size::new(190., 80.));
        assert_eq!(toolbar(r, monitor, size), Point::new(810., 190.));
        assert_eq!(toolbar(Rectangle { y: 660., ..r }, monitor, size).y, 606.);
        assert_eq!(toolbar(monitor, monitor, size), Point::new(1250., 696.));
    }
}
