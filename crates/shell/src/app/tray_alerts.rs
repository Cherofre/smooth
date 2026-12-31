//! Local WeCom reminders and tray attention feedback.
use super::{App, Tick};
use crate::views::topic;
use crate::wecom::Source;
use crate::{state::To, win};
use smooth_platform::tray;
use smooth_platform::wins;
use std::time::{Duration, Instant};

impl App {
    pub(super) fn clear_wecom(&mut self) {
        self.st.notes.retain(|n| !crate::wecom::local(n));
        if self.st.toast.as_ref().is_some_and(|t| crate::wecom::local(&t.note)) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }

    pub(super) fn wecom_front(&self, front: isize) -> bool {
        if front == 0 {
            return false;
        }
        if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == front) {
            return crate::wecom::client(&w.exe);
        }
        let h = smooth_platform::util::hwnd(front);
        wins::class(h) == "WeWorkWindow" && smooth_platform::util::process_path(wins::pid(h)).is_some_and(|exe| crate::wecom::client(&exe))
    }

    pub(super) fn wecom_alert(&mut self, exe: String, source: Source) {
        // A shell activation message can still be queued when the first flash arrives.
        let front = wins::root_owner(wins::foreground());
        let chat = self.wecom_front(front);
        self.wecom.focus(chat, Instant::now());
        if chat {
            return;
        }
        if !self.wecom.begins(source, Instant::now()) {
            return;
        }
        let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or_else(|| exe.clone(), |a| a.id.clone());
        if self.st.cfg.alerts.muted.iter().chain(&self.st.cfg.alerts.no_flash).any(|m| m.eq_ignore_ascii_case(&id) || m.eq_ignore_ascii_case(&exe) || crate::wecom::client(m)) {
            return;
        }
        let n = crate::wecom::note(id);
        if self.st.cfg.home.notifications {
            self.st.notes.retain(|n| !crate::wecom::local(n));
            self.st.notes.insert(0, n.clone());
            self.dirty |= topic::NOTES;
        }
        // The local hint always has identical text. Its burst filter replaces text deduplication.
        self.show_toast(n);
    }

    pub(super) fn ignore_flash(&self, exe: &str) -> bool {
        let ignored = &self.st.cfg.alerts.no_flash;
        if ignored.is_empty() {
            return false;
        }
        let id = self.st.app_of(exe.to_owned());
        ignored.iter().any(|k| k.eq_ignore_ascii_case(&id) || k.eq_ignore_ascii_case(exe))
    }

    /// A taskbar attention request can arrive without an animated tray icon.
    pub(super) fn flash_tray(&mut self, exe: &str, pid: u32) {
        if self.motion.reduced || pid == 0 || !tray::messenger(exe) {
            return;
        }
        let until = Instant::now() + Duration::from_secs(5);
        for i in self.st.tray.iter().filter(|i| i.available() && i.exe.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(exe)) && tray::owner_pid(i) == pid) {
            self.st.tray_alerts.insert(i.identity(), until);
            self.dirty |= topic::TRAY;
        }
    }
}

/// A preview may borrow the foreground while its command runs.
pub(super) struct Handoff {
    input: isize,
    preview: tray::ChatPreview,
}

// Start each source again after a quiet gap. A long animation on one
// channel must not suppress the first new signal on the other.
const QUIET: Duration = Duration::from_millis(1250);

struct Tail {
    pid: u32,
    icon: tray::IconId,
    app: String,
    taskbar: Instant,
    tray: Instant,
    blank: bool,
}

#[derive(Default)]
pub(super) struct Acknowledged(Vec<Tail>);

impl Acknowledged {
    fn mark(&mut self, pid: u32, i: &tray::Icon, app: String, now: Instant) {
        self.0.retain(|t| t.icon != i.identity() && t.taskbar.max(t.tray) > now);
        self.0.push(Tail { pid, icon: i.identity(), app, taskbar: now + QUIET, tray: now + QUIET, blank: false });
    }

    pub(super) fn notification(&mut self, app: &str) {
        self.0.retain(|t| !t.app.eq_ignore_ascii_case(app));
    }

    pub(super) fn recent_pid(&mut self, pid: u32, now: Instant) -> bool {
        let Some(tail) = self.0.iter_mut().find(|t| t.pid == pid && now < t.taskbar) else { return false };
        tail.taskbar = now + QUIET;
        true
    }

    pub(super) fn recent_icon(&mut self, i: &tray::Icon, now: Instant) -> bool {
        let Some(tail) = self.0.iter_mut().find(|t| t.icon == i.identity()) else { return false };
        // Icons arrives as a complete snapshot. An unrelated icon changing
        // while this one is blank is not another pulse.
        let was_blank = std::mem::replace(&mut tail.blank, i.dim);
        if !i.dim || now >= tail.tray {
            return false;
        }
        if !was_blank {
            tail.tray = now + QUIET;
        }
        true
    }
}

#[derive(Debug, PartialEq)]
enum AfterPreview {
    Wait,
    Stay,
    Restore,
    Close,
}

fn after_preview(front: isize, input: isize, popup: isize, previous: isize, visible: bool, same_app: bool) -> AfterPreview {
    if visible && (front == popup || front == input) {
        return AfterPreview::Wait;
    }
    if front == input {
        return AfterPreview::Stay;
    }
    // A real chat or another program was opened. Do not take focus back from it.
    if !visible && (front == 0 || front == popup || front == previous && !same_app) {
        AfterPreview::Restore
    } else {
        AfterPreview::Close
    }
}

impl App {
    pub(super) fn clear_preview(&mut self) {
        self.tray_preview = None;
        self.cancel(Tick::TrayPreview);
        self.tray_hover.forget_preview();
    }

    fn tray_input(&self) -> Option<isize> {
        if self.run.hands_off || self.soft || !self.tray_in_panel() || self.shown.menu.is_some() || self.tray_menu.is_some() {
            return None;
        }
        Some(self.screen(self.shown.panel.as_ref()?.monitor)?.input)
    }

    pub(super) fn begin_preview(&mut self, input: isize, next: isize, at: (i32, i32)) -> bool {
        if self.tray_input() != Some(input) {
            return false;
        }
        // HIDE can arrive before the focus change, especially with Electron.
        if self.tray_preview.as_ref().is_some_and(|p| p.input == input && (p.preview.window == next || !p.preview.visible())) {
            self.after(Tick::TrayPreview, 80);
            return true;
        }
        let Some(preview) = self.tray_hover.take_chat_preview(next, at) else { return false };
        self.handoff(input, preview);
        true
    }

    fn handoff(&mut self, input: isize, preview: tray::ChatPreview) {
        self.tray_preview = Some(Handoff { input, preview });
        self.cancel(Tick::TrayClick);
        self.tray_click = None;
        self.later(Tick::TrayPreview, 100);
    }

    pub(super) fn preview_hidden(&mut self, window: isize, at: (i32, i32)) {
        if self.tray_preview.as_ref().is_some_and(|h| h.preview.window == window) {
            self.after(Tick::TrayPreview, 60);
            return;
        }
        // Non-activating previews never send us WM_ACTIVATE. Use the pointer
        // at HIDE, not its position a tenth of a second later.
        let Some(p) = self.tray_hover.take_hidden_preview(window) else { return };
        if !p.contains(at) || tray::owner_pid(&p.icon) != p.pid {
            return;
        }
        if let Some(input) = self.tray_input() {
            self.handoff(input, p);
        } else {
            self.acknowledge_icon(p.pid, &p.icon);
        }
    }

    pub(super) fn check_preview(&mut self) {
        let Some(handoff) = self.tray_preview.take() else { return };
        let (input, p) = (handoff.input, &handoff.preview);
        if self.tray_input() != Some(input) {
            return;
        }
        let front = wins::foreground();
        let action = after_preview(front, input, p.window, self.before, p.visible(), tray::window_pid(front) == p.pid);
        match action {
            AfterPreview::Wait => self.tray_preview = Some(handoff),
            AfterPreview::Close => self.close(false),
            AfterPreview::Stay | AfterPreview::Restore => {
                self.tray_hover.forget_preview();
                if tray::owner_pid(&p.icon) == p.pid {
                    self.acknowledge_icon(p.pid, &p.icon);
                }
                if action == AfterPreview::Restore && wins::foreground() == front {
                    win::focus(input);
                }
            }
        }
    }

    /// Smooth's own "ignore flashes" command is per app. A command inside a
    /// native preview instead has a specific owner and goes straight to acknowledge_icon.
    pub(crate) fn acknowledge_app(&mut self, id: &str) {
        let icons: Vec<_> = self.st.tray.iter().filter(|i| self.app_behind(i) == id).cloned().collect();
        for i in icons {
            let pid = tray::owner_pid(&i);
            if pid != 0 {
                self.acknowledge_icon(pid, &i);
            }
        }
        self.st.blinking.remove(id);
        self.st.attention.retain(|h| self.st.owner.get(h).is_none_or(|owner| owner != id));
        self.dirty |= topic::APPS;
    }

    fn acknowledge_icon(&mut self, pid: u32, icon: &tray::Icon) {
        let now = Instant::now();
        let id = self.app_behind(icon);
        self.acknowledged.mark(pid, icon, id.clone(), now);
        self.st.tray_alerts.remove(&icon.identity());
        self.blinks.clear(&icon.identity());
        for i in self.st.tray.iter_mut().filter(|i| i.identity() == icon.identity()) {
            i.dim = false;
        }
        self.st.blinking.retain(|_, i| i.identity() != icon.identity());
        self.st.attention.retain(|h| tray::window_pid(*h) != pid);
        if self.st.toast.as_ref().is_some_and(|t| t.to == To::Flash && t.note.aumid == id) {
            self.st.toast = None;
        }
        if icon.exe.as_deref().is_some_and(crate::wecom::client) {
            self.clear_wecom();
        }
        self.dirty |= topic::TRAY | topic::APPS | topic::NOTES;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_panel_only_after_the_preview_command() {
        let action = |front, visible, same_app| after_preview(front, 1, 2, 3, visible, same_app);
        assert_eq!(action(2, true, true), AfterPreview::Wait);
        assert_eq!(action(1, true, false), AfterPreview::Wait);
        assert_eq!(action(1, false, false), AfterPreview::Stay);
        assert_eq!(action(0, false, false), AfterPreview::Restore);
        assert_eq!(action(2, false, true), AfterPreview::Restore);
        assert_eq!(action(3, false, false), AfterPreview::Restore);
        assert_eq!(action(3, false, true), AfterPreview::Close);
        assert_eq!(action(4, false, false), AfterPreview::Close);
        assert_eq!(action(4, false, true), AfterPreview::Close);
    }
    #[test]
    fn ignore_only_the_tail_of_this_icons_alert() {
        let mut a = Acknowledged::default();
        let now = Instant::now();
        let mut i = tray::Icon::default();
        i.hwnd = 1;
        i.dim = true;
        a.mark(8, &i, "QQ".into(), now);
        let at = |ms| now + Duration::from_millis(ms);
        assert!(!a.recent_pid(9, now));
        let mut other = i.clone();
        other.uid = 1;
        assert!(!a.recent_icon(&other, now));
        for ms in [0, 900, 1800, 2700, 3600, 4500] {
            assert!(a.recent_icon(&i, at(ms)));
            i.dim = false;
            assert!(!a.recent_icon(&i, at(ms + 200)));
            i.dim = true;
        }
        assert!(!a.recent_pid(8, at(4800)));
        assert!(!a.recent_icon(&i, at(6000)));
        a.mark(8, &i, "QQ".into(), at(7000));
        assert!(a.recent_pid(8, at(7800)));
        assert!(a.recent_pid(8, at(8700)));
        a.notification("QQ");
        assert!(!a.recent_pid(8, at(8701)));
    }
}
