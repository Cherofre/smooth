//! Desktop and game Start preferences are independent of bar visibility.
use super::{step_aside_game, App, Config, Run, Tick, What};
use crate::win;
use smooth_platform::{taskbar, util, wins};
use windows::Win32::UI::WindowsAndMessaging::SwitchToThisWindow;

impl App {
    pub(super) fn start_on_focus_change(&mut self, start: Option<isize>) {
        self.sync_game_menu();
        if !self.game_foreground {
            self.replace_start();
        } else if self.pending_start.is_some() {
            self.finish_game_start();
        } else if let Some(native) = start {
            self.start_from_game(native);
        } else if self.panel() == Some(&What::Start) && self.game_target.is_some_and(|(game, _)| self.before == game && wins::foreground() == game) {
            // A failed focus request does not produce WA_INACTIVE.
            self.close(false);
        }
        if self.game_foreground {
            self.after(Tick::Windows, 40);
        } else if self.st.cfg.games.win_key {
            self.after(Tick::Look, 0);
        }
    }

    pub(super) fn update_game_target(&mut self, front: isize, covered: bool, front_is_game: bool) -> bool {
        // Track the game even when the user keeps the bar visible.
        let front_is_shell_overlay = self.game_foreground && !front_is_game && wins::shell_overlay(front);
        let in_game = step_aside_game(true, self.game_foreground, covered, front_is_game, front_is_shell_overlay);
        if !in_game {
            self.game_target = None;
            self.pending_start = None;
        } else if front_is_game {
            if let Some(monitor) = wins::fullscreen(front) {
                self.game_target = Some((front, monitor));
            }
        }
        let keys_changed = std::mem::replace(&mut self.game_foreground, in_game) != in_game;
        self.sync_game_menu();
        keys_changed
    }

    fn sync_game_menu(&self) {
        let monitor = if native_game_menu(self.run, &self.st.cfg, self.game_foreground) && wins::native_start_focused() { Some(wins::monitor_of(wins::foreground())) } else { None };
        taskbar::game_menu(monitor);
    }

    /// A full-screen game may keep the keyboard hook from seeing the first Win press.
    /// When native Start takes focus, open Smooth once and let the focus change dismiss it.
    fn start_from_game(&mut self, native: isize) {
        let Some((game, monitor)) = self.game_target else { return };
        if !handoff_start(self.run, self.st.cfg.games.win_key, self.game_foreground, native, wins::foreground()) || !wins::exists(game) || self.screen(monitor).is_none() {
            return;
        }
        // Opening underneath Search leaves both menus visible. Wait for Windows
        // to finish dismissing its own flyout before showing anything.
        if wins::dismiss_game_start(native) {
            if self.theirs.close_from_game() {
                if self.panel() == Some(&What::Start) && self.before == game {
                    self.close(false);
                }
                return;
            }
            self.pending_start = Some((game, native));
            self.later(Tick::GameStart, 800);
        }
    }

    fn finish_game_start(&mut self) {
        let Some((game, native)) = self.pending_start else { return };
        let front = wins::foreground();
        if front == native || front == 0 {
            return;
        }
        self.pending_start = None;
        self.cancel(Tick::GameStart);
        let Some((target, monitor)) = self.game_target else { return };
        // A switch to another application cancels the request.
        if target != game || !handoff_start(self.run, self.st.cfg.games.win_key, self.game_foreground, game, front) || self.screen(monitor).is_none() {
            return;
        }
        self.open(What::Start, Some(monitor), None);
        self.before = game;
        let Some(s) = self.screen(monitor) else { return };
        if wins::foreground() == game {
            unsafe { SwitchToThisWindow(util::hwnd(s.input), true) };
            if wins::foreground() == s.input {
                win::release_cursor();
            }
        }
    }

    pub fn game_start_active(&self) -> bool {
        self.game_foreground
    }
    pub fn game_start_monitor(&self) -> Option<isize> {
        self.game_target.map(|(_, monitor)| monitor).filter(|_| self.game_foreground && self.st.cfg.games.win_key)
    }
}

/// Desktop Win shortcuts and the standalone Win key in a game are mutually exclusive.
pub(super) fn win_shortcuts(cfg: &Config, in_game: bool, trial: bool) -> (bool, bool) {
    (!trial && !in_game && cfg.general.win_key, !trial && in_game && cfg.games.win_key)
}

fn native_game_menu(run: Run, cfg: &Config, in_game: bool) -> bool {
    in_game && cfg.general.replace_taskbar && !cfg.games.win_key && !run.trial && !run.hands_off
}

fn handoff_start(run: Run, enabled: bool, in_game: bool, expected: isize, foreground: isize) -> bool {
    enabled && in_game && !run.trial && !run.hands_off && expected != 0 && expected == foreground
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_native_start_from_an_opted_in_game_hands_off() {
        let run = Run::default();
        assert!(handoff_start(run, true, true, 12, 12));
        assert!(!handoff_start(run, false, true, 12, 12));
        assert!(!handoff_start(run, true, false, 12, 12));
        assert!(!handoff_start(run, true, true, 12, 13));
        assert!(!handoff_start(run, true, true, 0, 0));
        assert!(!handoff_start(Run { trial: true, ..run }, true, true, 12, 12));
        assert!(!handoff_start(Run { hands_off: true, ..run }, true, true, 12, 12));
    }

    #[test]
    fn game_taskbar_follows_only_native_start() {
        let mut cfg = Config::default();
        let run = Run::default();
        cfg.general.replace_taskbar = true;
        cfg.games.win_key = false;
        assert!(native_game_menu(run, &cfg, true));
        assert!(!native_game_menu(run, &cfg, false));
        assert!(!native_game_menu(Run { trial: true, ..run }, &cfg, true));
        assert!(!native_game_menu(Run { hands_off: true, ..run }, &cfg, true));
        cfg.games.win_key = true;
        assert!(!native_game_menu(run, &cfg, true));
        cfg.games.win_key = false;
        cfg.general.replace_taskbar = false;
        assert!(!native_game_menu(run, &cfg, true));
    }
    #[test]
    fn desktop_and_game_start_are_independent() {
        let mut cfg = Config::default();
        for desktop in [true, false] {
            for games in [false, true] {
                cfg.general.win_key = desktop;
                cfg.games.win_key = games;
                for hide in [false, true] {
                    cfg.games.step_aside = hide;
                    assert_eq!(win_shortcuts(&cfg, false, false), (desktop, false));
                    assert_eq!(win_shortcuts(&cfg, true, false), (false, games));
                    assert_eq!(win_shortcuts(&cfg, true, true), (false, false));
                    assert_eq!(win_shortcuts(&cfg, false, true), (false, false));
                }
            }
        }
    }
}
