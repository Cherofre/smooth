//! Shared behaviour for detached widgets. Coordinates are local to one monitor.
use smooth_core::config::{Edge, FloatingOptions};
use smooth_core::Rect;
use smooth_motion::Motion;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Docked {
    edge: Edge,
    width: f32,
    height: f32,
}

impl Docked {
    /// The bar owns its edge. At corners prefer the nearer free side.
    pub fn at(r: Rect, width: f32, height: f32, bar: Option<Edge>) -> Option<Self> {
        let sides = [(Edge::Left, r.x), (Edge::Right, width - r.right()), (Edge::Top, r.y), (Edge::Bottom, height - r.bottom())];
        // The largest configured distance must still be reachable for auto-hide.
        let limit = crate::layout::button_inset(smooth_core::config::Bar::DISTANCE_MAX);
        let (edge, _) = sides.into_iter().filter(|(e, d)| Some(*e) != bar && *d <= limit).min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(Self { edge, width, height })
    }

    fn tucked(self, mut r: Rect) -> Rect {
        // Leave a thin, non-interactive hint at the edge.
        match self.edge {
            Edge::Top => r.y = 3.0 - r.h,
            Edge::Bottom => r.y = self.height - 3.0,
            Edge::Left => r.x = 3.0 - r.w,
            Edge::Right => r.x = self.width - 3.0,
        }
        r
    }

    fn near(self, r: Rect, (x, y): (f32, f32), hidden: bool) -> bool {
        if x < 0.0 || y < 0.0 || x >= self.width || y >= self.height {
            return false;
        }
        let (along, lo, hi, depth, end) = match self.edge {
            Edge::Top => (x, r.x, r.right(), y, r.bottom()),
            Edge::Bottom => (x, r.x, r.right(), self.height - y, self.height - r.y),
            Edge::Left => (y, r.y, r.bottom(), x, r.right()),
            Edge::Right => (y, r.y, r.bottom(), self.width - x, self.width - r.x),
        };
        // Keep it open while the pointer crosses the gap between glass and edge.
        along >= lo - 4.0 && along <= hi + 4.0 && depth <= if hidden { 6.0 } else { end + 6.0 }
    }
}

/// Only runtime data. The saved position always describes the expanded widget.
#[derive(Default)]
pub struct Placed {
    pub monitor: isize,
    pub rest: Rect,
    pub rect: Rect,
    pub widget: Widget,
    pub bright: bool,
}

#[derive(Default)]
pub struct Widget {
    away: Option<Instant>,
    pub hidden: bool,
    pub ctrl: bool,
}
impl Widget {
    pub fn interactive(&self, options: FloatingOptions) -> bool {
        !self.hidden && (!options.click_through || self.ctrl)
    }
    pub fn place(&mut self, rect: Rect, dock: Option<Docked>, pointer: (f32, f32), busy: bool, now: Instant) -> Rect {
        let Some(edge) = dock else {
            self.away = None;
            self.hidden = false;
            return rect;
        };
        if busy || edge.near(rect, pointer, self.hidden) {
            self.away = None;
            self.hidden = false;
        } else if now.duration_since(*self.away.get_or_insert(now)) >= Duration::from_millis(650) {
            self.hidden = true;
        }
        if self.hidden {
            edge.tucked(rect)
        } else {
            rect
        }
    }
}

/// Store presentation state per surface so repainting never restarts an animation.
#[derive(Default)]
pub struct Presentation {
    opacity: Option<u8>,
    hidden: bool,
}
impl Presentation {
    pub fn slide(&self, widget: &Widget, still: bool, motion: Motion) -> Option<smooth_motion::Spring> {
        if widget.hidden {
            motion.sink()
        } else if self.hidden || still {
            motion.emerge(1.0)
        } else {
            None
        }
    }
    pub fn apply(&mut self, glass: &smooth_compose::Glass, options: FloatingOptions, widget: &Widget, hovered: bool, motion: Motion) -> windows::core::Result<()> {
        let opacity = if hovered && !widget.hidden { 100 } else { options.idle_opacity };
        if self.opacity != Some(opacity) {
            let time = if self.opacity.is_none() {
                Duration::ZERO
            } else if opacity == 100 {
                motion.content_in()
            } else {
                motion.content_out()
            };
            smooth_compose::glass::fade(&glass.root, None, opacity as f32 / 100.0, time, Duration::ZERO)?;
            self.opacity = Some(opacity);
        }
        self.hidden = widget.hidden;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;
    #[test]
    fn four_edges_hide_only_at_rest_and_reveal_inside_the_correct_monitor() {
        let now = Instant::now();
        let later = now + Duration::from_secs(1);
        let mut w = Widget::default();
        for (x, y, px, py, edge) in [(16., 130., 0., 145., Edge::Left), (684., 130., 999., 145., Edge::Right), (200., 16., 250., 1., Edge::Top), (200., 524., 250., 599., Edge::Bottom)] {
            let r = rect(x, y, 300., 60.);
            assert!(Docked::at(r, 1000., 600., Some(edge)).is_none());
            let dock = Docked::at(r, 1000., 600., None);
            assert_eq!(w.place(r, dock, (500., 300.), true, now), r);
            assert_eq!(w.place(r, dock, (500., 300.), false, now), r);
            assert_ne!(w.place(r, dock, (-1., 145.), false, later), r);
            assert!(!w.interactive(Default::default()));
            assert_eq!(w.place(r, dock, (px, py), false, later), r);
            assert!(!w.hidden);
        }
        assert!(Docked::at(rect(200., 130., 300., 60.), 1000., 600., None).is_none());
    }
    #[test]
    fn ctrl_is_temporary_and_does_not_override_a_lock() {
        let mut w = Widget::default();
        let options = FloatingOptions { click_through: true, locked: true, ..Default::default() };
        assert!(!w.interactive(options));
        w.ctrl = true;
        assert!(w.interactive(options) && options.locked);
        w.ctrl = false;
        assert!(!w.interactive(options));
    }
}
