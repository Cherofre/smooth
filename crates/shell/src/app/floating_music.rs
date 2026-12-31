//! Detached player position, including the live drag preview.
use super::{App, Rect, Slot, Tick};
use crate::floating::Docked;
use crate::input::Grab;
use crate::views::topic;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};

impl App {
    fn floating_music(&self) -> Option<(isize, Rect)> {
        // A pinned player has its own lifetime, even while a game hides the Dock.
        if !self.st.floating_music() {
            return None;
        }
        let home = &self.st.cfg.home;
        let (position, scale) = match &self.grab {
            crate::input::Grab::Music { target: None, preview: Some(p), .. } => (Some(&p.pos), p.scale),
            _ => (home.music_position.as_ref(), home.music_scale),
        };
        let screen = position
            .and_then(|p| {
                let id = self.st.displays.iter().find(|d| d.key == p.monitor).map(|d| d.monitor);
                self.screens.iter().find(|s| Some(s.m.id) == id || s.m.name == p.monitor)
            })
            .or_else(|| self.screens.first())?;
        let size = crate::layout::player_size(screen.ctx, &self.st, scale);
        Some((screen.m.id, crate::layout::floating(screen.ctx, &self.st, size, position)))
    }

    pub(super) fn update_floating_music(&mut self) -> Option<(isize, Rect)> {
        let music = self.floating_music().map(|(id, rect)| {
            let options = self.st.cfg.floating.music;
            let Some(n) = self.screens.iter().position(|s| s.m.id == id) else { return (id, rect) };
            let s = &self.screens[n];
            let dock = if options.auto_hide { Docked::at(rect, s.ctx.w, s.ctx.h, (!s.music_only).then_some(s.edge)) } else { None };
            let watching = dock.is_some() || options.click_through;
            let point = if watching {
                let (x, y) = self.pointer();
                s.desktop_point(x, y)
            } else {
                (-1., -1.)
            };
            let busy = matches!(self.grab, Grab::Music { target: None, .. } | Grab::Press { slot: Slot::Music, .. });
            let widget = &mut self.st.music_widget;
            let previous = widget.ctrl;
            // Finish a drag even if Ctrl is released before the mouse button.
            widget.ctrl = options.click_through && ((busy && previous) || unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 });
            let shown = widget.place(rect, dock, point, busy, Instant::now());
            let ctrl_changed = previous != widget.ctrl;
            let enabled = widget.interactive(options);
            if ctrl_changed {
                self.dirty |= topic::POSITION;
                // Pressing Ctrl over stationary glass does not always post a mouse move.
                if enabled && rect.contains(point.0, point.1) && !busy {
                    self.point(n, Some(point));
                }
            }
            if !enabled && matches!(self.hover, Some((_, Slot::Music, _))) {
                self.point(n, None);
            }
            if watching && !self.run.hands_off {
                self.after(Tick::Floating, if options.click_through { 40 } else { 65 });
            }
            (id, shown)
        });
        if music.is_none() {
            self.st.music_widget = Default::default();
        }
        if self.shown.music != music {
            self.shown.music = music;
            self.dirty |= topic::POSITION;
        }
        music
    }
}
