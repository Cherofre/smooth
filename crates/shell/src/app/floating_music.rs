//! Detached player position, including the live drag preview.
use super::{App, Rect};
use crate::views::topic;

impl App {
    fn floating_music(&self) -> Option<(isize, Rect)> {
        if !self.st.floating_music() || self.game {
            return None;
        }
        let position = match &self.grab {
            crate::input::Grab::Music { preview: Some(p), .. } => Some(p),
            _ => self.st.cfg.home.music_position.as_ref(),
        };
        let screen = position.and_then(|p| self.screens.iter().find(|s| s.m.name == p.monitor)).or_else(|| self.screens.first())?;
        if self.covered.contains(&screen.m.id) {
            return None;
        }
        Some((screen.m.id, crate::layout::floating(screen.ctx, &self.st, crate::views::home::PLAYER_SIZE, position)))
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
