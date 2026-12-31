//! 超级面板的原生定位。以左上角为原点、向下为正，使用平台原生单位。
//! Windows 按目标显示器 DPI 缩放请求尺寸，AppKit 的逻辑点无需再次缩放。
use crate::{PANEL_HEADER_HEIGHT, PanelDirection};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub(super) enum Anchor {
    Pointer { x: f64, y: f64 },
    Resize(Rect, PanelDirection),
}

#[derive(Clone, Copy)]
struct Placement {
    initial: Rect,
    last: Rect,
    direction: PanelDirection,
}

// 应用只有一个超级面板，原生窗口操作都在其 UI 线程执行。
// 每次打开覆盖旧位置。扩展时临时贴边，缩回时仍可回到初始锚点。
thread_local! {
    static PLACEMENT: Cell<Option<Placement>> = const { Cell::new(None) };
}

impl Rect {
    fn constrain(self, mut rect: Rect) -> Rect {
        let limit =
            |pos: f64, start: f64, space: f64| pos.round().clamp(start, start + space.max(0.));
        rect.left = limit(rect.left, self.left, self.width - rect.width);
        rect.top = limit(rect.top, self.top, self.height - rect.height);
        rect
    }
}

pub(super) fn place_panel(
    work: Rect,
    anchor: Anchor,
    scale: f64,
    width: u32,
    height: u32,
) -> (Rect, PanelDirection) {
    use PanelDirection::{Down, Up};
    let size = |dip: u32, available: f64| {
        (f64::from(dip) * scale)
            .round()
            .max(1.)
            .min(available.max(1.))
    };
    let width = size(width, work.width);
    let height = size(height, work.height);
    let placement = match anchor {
        Anchor::Pointer { x, y } => {
            let inset = (f64::from(PANEL_HEADER_HEIGHT) * scale * 0.5)
                .round()
                .min(height * 0.5);
            let above = y - work.top + inset;
            let below = work.top + work.height - y + inset;
            // 优先向下。两侧都不足时选择空间较多的一侧，再整体移动至可见范围。
            let direction = if below < height && above > below {
                Up
            } else {
                Down
            };
            let top = match direction {
                Down => y - inset,
                Up => y + inset - height,
            };
            let initial = work.constrain(Rect {
                left: x - width * 0.5,
                top,
                width,
                height,
            });
            Placement {
                initial,
                last: initial,
                direction,
            }
        }
        Anchor::Resize(previous, direction) => {
            // 窗口已被拖动或由系统重新安置时，尊重实际位置，不再回到旧显示器。
            let initial = PLACEMENT
                .get()
                .filter(|p| p.direction == direction && p.last == previous)
                .map_or(previous, |p| p.initial);
            let top = match direction {
                Down => initial.top,
                Up => initial.top + initial.height - height,
            };
            let last = work.constrain(Rect {
                left: initial.left + (initial.width - width) * 0.5,
                top,
                width,
                height,
            });
            Placement {
                initial,
                last,
                direction,
            }
        }
    };
    PLACEMENT.set(Some(placement));
    (placement.last, placement.direction)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PanelDirection::{Down, Up};

    const WORK: Rect = Rect {
        left: -1300.,
        top: -200.,
        width: 1200.,
        height: 800.,
    };

    #[test]
    fn prefers_down_until_the_header_can_no_longer_stay_under_the_pointer() {
        let open = |y| place_panel(WORK, Anchor::Pointer { x: -675., y }, 1.25, 394, 240);
        let (frame, direction) = open(325.);
        assert_eq!(direction, Down);
        assert_eq!(
            frame,
            Rect {
                left: -922.,
                top: 300.,
                width: 493.,
                height: 300.
            }
        );
        let (frame, direction) = open(326.);
        assert_eq!(direction, Up);
        assert_eq!(frame.top + frame.height, 351.);
    }

    #[test]
    fn picks_the_larger_side_and_preserves_content_when_neither_side_fits() {
        for (y, expected, top) in [(199., Down, 0.), (200., Down, 0.), (201., Up, -200.)] {
            let (panel, direction) =
                place_panel(WORK, Anchor::Pointer { x: -800., y }, 1., 400, 600);
            assert_eq!(direction, expected);
            assert_eq!(panel.top, top);
            assert_eq!(panel.height, 600.);
        }
    }

    #[test]
    fn restoring_a_shorter_panel_recovers_the_original_header_on_both_sides() {
        for (y, expected) in [(100., Down), (440., Up)] {
            let (original, direction) =
                place_panel(WORK, Anchor::Pointer { x: -650., y }, 1., 400, 220);
            assert_eq!(direction, expected);
            let anchored = |r: Rect| {
                if direction == Down {
                    r.top
                } else {
                    r.top + r.height
                }
            };
            let resize = |last, w, h| place_panel(WORK, Anchor::Resize(last, direction), 1., w, h);
            let (medium, _) = resize(original, 500, 320);
            assert_eq!(anchored(medium), anchored(original));
            assert_eq!(medium.left, -900.);
            let (expanded, _) = resize(medium, 1800, 1000);
            assert_eq!(expanded, WORK);
            assert_eq!(resize(expanded, 400, 220), (original, direction));
            let dragged = Rect {
                left: -1100.,
                top: 60.,
                ..original
            };
            assert_eq!(resize(dragged, 400, 220), (dragged, direction));
        }
    }

    #[test]
    fn never_spills_past_the_work_area_or_loses_an_inside_pointer() {
        for scale in [1., 1.25, 1.5, 2.] {
            for x in [-1300., -900., -101.] {
                for y in [-200., 40., 195., 599.] {
                    let (frame, _) = place_panel(WORK, Anchor::Pointer { x, y }, scale, 700, 570);
                    let right = frame.left + frame.width;
                    let bottom = frame.top + frame.height;
                    assert!(frame.left >= WORK.left && right <= WORK.left + WORK.width);
                    assert!(frame.top >= WORK.top && bottom <= WORK.top + WORK.height);
                    assert!((frame.left..right).contains(&x) && (frame.top..bottom).contains(&y));
                }
            }
        }
    }
}
