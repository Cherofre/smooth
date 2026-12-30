//! Local WeCom reminders and tray attention feedback.
use super::App;
use crate::views::topic;
use crate::wecom::Source;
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

    /// A taskbar attention request can arrive without an animated tray icon.
    pub(super) fn flash_tray(&mut self, exe: &str) {
        if self.motion.reduced || !exe.rsplit(['\\', '/']).next().is_some_and(|s| ["WXWork.exe", "QQ.exe", "Weixin.exe", "WeChat.exe", "TIM.exe"].iter().any(|x| s.eq_ignore_ascii_case(x))) {
            return;
        }
        let until = Instant::now() + Duration::from_secs(5);
        for i in self.st.tray.iter().filter(|i| i.available() && i.exe.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(exe))) {
            self.st.tray_alerts.insert(i.pin_key.clone(), until);
            self.dirty |= topic::TRAY;
        }
    }
}
