//! Dragging uses signed desktop pixels to pick a display, then that display's own scale.
use super::App;
use crate::layout::{dragged, player_size};
use crate::overlay::Overlay;
use crate::state::State;
use smooth_core::config::FloatingPosition;
use smooth_core::Rect;

pub struct Placement {
    pub pos: FloatingPosition,
    pub scale: u16,
}

#[derive(Clone, Copy)]
pub enum Grip {
    Move(f32, f32),
    Resize { monitor: isize, rect: Rect, start: (f32, f32), left: bool },
}

pub(super) fn corner(r: Rect, x: f32, y: f32) -> i8 {
    let zone = (r.h * 0.31).clamp(15.0, 26.0);
    if r.bottom() - y > zone {
        0
    } else if r.right() - x <= zone {
        1
    } else if x - r.x <= zone {
        -1
    } else {
        0
    }
}

impl Grip {
    pub(super) fn at(r: Rect, x: f32, y: f32, monitor: isize) -> Self {
        match corner(r, x, y) {
            0 => Self::Move((x - r.x) / r.w, (y - r.y) / r.h),
            side => Self::Resize { monitor, rect: r, start: (x, y), left: side < 0 },
        }
    }

    fn targets(self, m: &smooth_platform::util::Monitor, x: i32, y: i32) -> bool {
        match self {
            Self::Resize { monitor, .. } => m.id == monitor,
            Self::Move(..) => (m.x..m.x + m.w).contains(&x) && (m.y..m.y + m.h).contains(&y),
        }
    }

    fn place(self, screen: &Overlay, st: &State, sx: i32, sy: i32) -> Placement {
        let key = st.displays.iter().find(|d| d.monitor == screen.m.id).map_or(&screen.m.name, |d| &d.key);
        self.at_point(st, screen.ctx, key, screen.desktop_point(sx, sy))
    }

    fn at_point(self, st: &State, ctx: crate::ui::Ctx, key: &str, (x, y): (f32, f32)) -> Placement {
        let scale = match self {
            Self::Move(..) => st.cfg.home.music_scale,
            Self::Resize { rect, start, left, .. } => {
                let dx = if left { start.0 - x } else { x - start.0 };
                let dy = y - start.1;
                // Project onto the diagonal so that the player keeps its aspect ratio.
                let width = rect.w + (dx * rect.w + dy * rect.h) * rect.w / (rect.w * rect.w + rect.h * rect.h);
                (width * 100.0 / crate::views::home::PLAYER_SIZE.0).round().clamp(75.0, 160.0) as u16
            }
        };
        let size = player_size(ctx, st, scale);
        let (left, top) = match self {
            Self::Move(u, v) => (x - u * size.0, y - v * size.1),
            Self::Resize { rect, left, .. } => (if left { rect.right() - size.0 } else { rect.x }, rect.y),
        };
        Placement { pos: dragged(ctx, st, size, key, left, top), scale }
    }
}

impl App {
    pub(super) fn music_drop(&self, grip: Grip, sx: i32, sy: i32) -> Option<Placement> {
        let screen = self.screens.iter().find(|s| grip.targets(&s.m, sx, sy))?;
        if self.game || !self.st.floating_music() {
            return None;
        }
        Some(grip.place(screen, &self.st, sx, sy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout::floating, ui::Ctx};
    use smooth_core::rect;
    use smooth_platform::util::{Monitor, SystemLook};

    #[test]
    fn move_across_offset_displays_and_resize_on_either_side() {
        let left = Monitor { id: 2, name: "left".into(), x: -1920, y: 365, w: 1920, h: 1080, scale: 1.0, primary: false };
        let main = Monitor { id: 1, name: "main".into(), x: 0, y: 0, w: 2560, h: 1440, scale: 1.5, primary: true };
        let st = State::new(Default::default(), SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let r = rect(180.0, 60.0, 364.0, 64.0);
        let grip = Grip::at(r, r.cx(), r.cy(), main.id);
        assert!(grip.targets(&left, -1, 365));
        assert!(!grip.targets(&left, -1, 364));
        assert!(!grip.targets(&left, 0, 400));
        assert!(grip.targets(&main, 0, 400));
        for m in [&left, &main] {
            let ctx = Ctx { apps: 0, monitor: m.id, w: m.w as f32 / m.scale, h: m.h as f32 / m.scale };
            let at = (700.0 / m.scale, 400.0 / m.scale);
            let pos = grip.at_point(&st, ctx, &m.name, at);
            assert_eq!(pos.pos.monitor, m.name);
            let p = floating(ctx, &st, player_size(ctx, &st, pos.scale), Some(&pos.pos));
            assert!((p.cx() - at.0).abs() < 1.0 && (p.cy() - at.1).abs() < 1.0);
            for (sign, x) in [(-1.0, p.x + 12.0), (1.0, p.right() - 12.0)] {
                let y = p.bottom() - 10.0;
                let drag = Grip::at(p, x, y, m.id);
                assert!(drag.targets(m, -600, 700) && drag.targets(m, 200, 500));
                let next = drag.at_point(&st, ctx, &m.name, (x + sign * 91.0, y + 16.0));
                assert_eq!(next.scale, 125);
                let grown = floating(ctx, &st, player_size(ctx, &st, next.scale), Some(&next.pos));
                assert_eq!(grown.y, p.y);
                assert_eq!(if sign > 0.0 { grown.x - p.x } else { grown.right() - p.right() }, 0.0);
            }
        }
    }
}
