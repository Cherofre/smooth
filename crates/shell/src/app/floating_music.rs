//! Detached player position, including the live drag preview.
use super::{App, Rect};
use crate::views::topic;

impl App {
    fn floating_music(&self) -> Option<(isize, Rect)> {
        if !self.st.floating_music() || self.game {
            return None;
        }
        let home = &self.st.cfg.home;
        let (position, scale) = match &self.grab {
            crate::input::Grab::Music { preview: Some(p), .. } => (Some(&p.pos), p.scale),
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
        let music = self.floating_music();
        if self.shown.music != music {
            self.shown.music = music;
            self.dirty |= topic::POSITION;
        }
        music
    }
}
