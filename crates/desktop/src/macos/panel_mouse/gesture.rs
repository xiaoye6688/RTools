//! 每次按下有独立的生命周期，旧的延时回调不能借下一次按下触发。

use super::PanelTrigger;
use std::{
    sync::{Arc, Weak},
    time::Duration,
};

pub(super) const HOLD_DELAY: Duration = Duration::from_millis(450);
const DRAG_TOLERANCE: f64 = 6.0;
type Point = (f64, f64);

pub(super) enum Motion {
    Down(isize),
    Up(isize),
    Drag(isize),
    Cancel,
}

pub(super) enum Action {
    None,
    Click,
    Hold(Weak<Press>),
}

pub(super) struct Press {
    button: isize,
    start: f64,
    origin: Point,
}

impl Press {
    fn stationary(&self, point: Point) -> bool {
        (point.0 - self.origin.0).hypot(point.1 - self.origin.1) <= DRAG_TOLERANCE
    }

    pub(super) fn still_held(&self, buttons: usize, point: Point) -> bool {
        buttons == (1 << self.button) && self.stationary(point)
    }
}

pub(super) struct Gesture {
    trigger: PanelTrigger,
    pressed: Option<Arc<Press>>,
}

impl Gesture {
    pub(super) fn new(trigger: PanelTrigger) -> Self {
        Self {
            trigger,
            pressed: None,
        }
    }

    pub(super) fn observe(&mut self, motion: Motion, time: f64, point: Point) -> Action {
        let button = match self.trigger {
            PanelTrigger::Off => return Action::None,
            PanelTrigger::Middle | PanelTrigger::MiddleHold => 2,
            PanelTrigger::RightHold => 1,
        };
        let previous = self.pressed.take();
        match motion {
            Motion::Down(key) if key == button => {
                let press = Arc::new(Press {
                    button,
                    start: time,
                    origin: point,
                });
                let action = if self.trigger == PanelTrigger::Middle {
                    Action::None
                } else {
                    Action::Hold(Arc::downgrade(&press))
                };
                self.pressed = Some(press);
                action
            }
            Motion::Drag(key) if key == button => {
                self.pressed = previous.filter(|press| press.stationary(point));
                Action::None
            }
            Motion::Up(key)
                if key == button
                    && self.trigger == PanelTrigger::Middle
                    && previous.is_some_and(|press| {
                        (press.start..press.start + HOLD_DELAY.as_secs_f64()).contains(&time)
                            && press.stationary(point)
                    }) =>
            {
                Action::Click
            }
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Motion::*;

    const P: Point = (-90., 30.);

    fn arm(g: &mut Gesture, button: isize, time: f64) -> Weak<Press> {
        let Action::Hold(pending) = g.observe(Down(button), time, P) else {
            panic!("长按未开始")
        };
        pending
    }

    #[test]
    fn middle_click_ignores_other_buttons_stale_release_and_long_press() {
        let mut g = Gesture::new(PanelTrigger::Middle);
        assert!(matches!(g.observe(Down(3), 1., P), Action::None));
        assert!(matches!(g.observe(Up(3), 1.1, P), Action::None));
        assert!(matches!(g.observe(Down(2), 2., P), Action::None));
        assert!(matches!(g.observe(Up(2), 2.45, P), Action::None));
        g.observe(Down(2), 4., P);
        assert!(matches!(g.observe(Up(2), 4.2, P), Action::Click));
        assert!(matches!(g.observe(Up(2), 4.3, P), Action::None));
    }

    #[test]
    fn both_holds_fire_while_pressed_and_never_repeat_on_release() {
        assert_eq!(HOLD_DELAY.as_millis(), 450);
        for (trigger, button) in [(PanelTrigger::RightHold, 1), (PanelTrigger::MiddleHold, 2)] {
            let mut g = Gesture::new(trigger);
            let pending = arm(&mut g, button, 1.);
            g.observe(Drag(button), 1.1, (-89., 31.));
            let press = pending.upgrade().unwrap();
            assert!(press.still_held(1 << button, P));
            assert!(!press.still_held(0, P));
            assert!(!press.still_held(1 << button, (-83., 30.)));
            assert!(!press.still_held((1 << button) | 1, P));
            drop(press);
            assert!(matches!(g.observe(Up(button), 1.6, P), Action::None));
            assert!(pending.upgrade().is_none());
        }
    }

    #[test]
    fn release_scroll_drag_and_other_buttons_invalidate_pending_holds() {
        for motion in [Up(1), Cancel, Drag(1), Down(0), Down(2)] {
            let mut g = Gesture::new(PanelTrigger::RightHold);
            let pending = arm(&mut g, 1, 1.);
            g.observe(motion, 1.1, (-83., 30.));
            assert!(pending.upgrade().is_none());
            assert!(matches!(g.observe(Up(1), 1.5, P), Action::None));
        }
    }

    #[test]
    fn new_press_or_monitor_replacement_invalidates_old_timers() {
        let mut g = Gesture::new(PanelTrigger::MiddleHold);
        let previous = arm(&mut g, 2, 1.);
        let next = arm(&mut g, 2, 1.1);
        assert!(previous.upgrade().is_none());
        drop(g);
        assert!(next.upgrade().is_none());
    }
}
