//! Scrolling while a drag is held near a view's edge (`ui/edgescroll.h`, docs/ATRAMENT.md "Touch",
//! Edge scrolling): a selection dragged past what is shown, a row moved to a place off screen —
//! the view scrolls by itself, faster the deeper the pointer is in the zone along its edge, and
//! stops when the pointer leaves the zone or the drag ends. A zone of a fifth of the view (16 to
//! 56 px), from 2 px a frame at its inner side to at most 40.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::app::{App, Subscription};

/// One step every frame of this length while the pointer stays in an edge's zone.
pub const EDGE_SCROLL_INTERVAL: Duration = Duration::from_millis(16);

/// px per step for a pointer at `y` in a view from `top` to `bottom`: negative near the top,
/// positive near the bottom, 0 between the zones.
pub fn edge_scroll_speed(y: f32, top: f32, bottom: f32) -> f32 {
    let zone = ((bottom - top) / 5.0).clamp(16.0, 56.0);
    if y < top + zone {
        return -((top + zone - y) / 2.0 + 2.0).min(40.0);
    }
    if y > bottom - zone {
        return ((y - (bottom - zone)) / 2.0 + 2.0).min(40.0);
    }
    0.0
}

#[derive(Default)]
struct Inner {
    speed: f32,
    step: Option<Rc<dyn Fn(f32, &mut App)>>,
    timer: Option<Subscription>,
}

/// The steps of a drag held at an edge: `step(speed)` every `EDGE_SCROLL_INTERVAL` on the app's
/// timers while the speed is not 0. Clones share the scroller.
#[derive(Clone, Default)]
pub struct EdgeScroller(Rc<RefCell<Inner>>);

impl std::fmt::Debug for EdgeScroller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EdgeScroller({})", self.speed())
    }
}

impl EdgeScroller {
    pub fn new() -> EdgeScroller {
        EdgeScroller::default()
    }
    /// The pointer moved: the speed there (0 stops the steps; another speed keeps their pace).
    pub fn update(&self, cx: &mut App, speed: f32, step: impl Fn(f32, &mut App) + 'static) {
        self.0.borrow_mut().step = Some(Rc::new(step));
        if speed == 0.0 {
            self.stop();
            return;
        }
        let was_running = self.running();
        self.0.borrow_mut().speed = speed;
        if !was_running {
            self.arm(cx);
        }
    }
    pub fn stop(&self) {
        let mut s = self.0.borrow_mut();
        s.speed = 0.0;
        s.timer = None;
    }
    pub fn running(&self) -> bool {
        self.0.borrow().speed != 0.0
    }
    pub fn speed(&self) -> f32 {
        self.0.borrow().speed
    }
    fn arm(&self, cx: &mut App) {
        let me = self.clone();
        let timer = cx.set_timeout(EDGE_SCROLL_INTERVAL, move |app| {
            if !me.running() {
                return;
            }
            // (The step may stop the scroller, or move the pointer's speed.)
            let (step, speed) = {
                let s = me.0.borrow();
                (s.step.clone(), s.speed)
            };
            if let Some(step) = step {
                step(speed, app);
            }
            if me.running() {
                me.arm(app);
            }
        });
        self.0.borrow_mut().timer = Some(timer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_scroll_speed_along_the_edges() {
        // A view of 500 px: zones of 56 px; 2 px a frame at their inner side, 40 at most.
        assert_eq!(edge_scroll_speed(250.0, 0.0, 500.0), 0.0);
        assert_eq!(edge_scroll_speed(56.0, 0.0, 500.0), 0.0);
        assert_eq!(edge_scroll_speed(55.0, 0.0, 500.0), -2.5);
        assert_eq!(edge_scroll_speed(0.0, 0.0, 500.0), -30.0);
        assert_eq!(edge_scroll_speed(-100.0, 0.0, 500.0), -40.0);
        assert_eq!(edge_scroll_speed(445.0, 0.0, 500.0), 2.5);
        assert_eq!(edge_scroll_speed(600.0, 0.0, 500.0), 40.0);
        // A short view: zones of 16 px.
        assert_eq!(edge_scroll_speed(10.0, 0.0, 50.0), -5.0);
    }
}
