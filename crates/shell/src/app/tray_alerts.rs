//! Local WeCom reminders and tray attention feedback.
use super::App;
use crate::views::topic;
use std::time::{Duration, Instant};

impl App {
    pub(super) fn clear_wecom(&mut self) {
        self.st.notes.retain(|n| !crate::wecom::local(n));
        if self.st.toast.as_ref().is_some_and(|t| crate::wecom::local(&t.note)) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }

    pub(super) fn wecom_alert(&mut self, exe: String) {
        if !self.wecom.signal(Instant::now()) || self.st.wins.iter().any(|w| w.hwnd == self.st.active && !w.minimized && crate::wecom::client(&w.exe)) {
            return;
        }
        let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or_else(|| exe.clone(), |a| a.id.clone());
        if self.st.cfg.alerts.muted.iter().any(|m| m.eq_ignore_ascii_case(&id) || m.eq_ignore_ascii_case(&exe) || crate::wecom::client(m)) {
            return;
        }
        let n = crate::wecom::note(id);
        if self.st.cfg.home.notifications {
            self.st.notes.retain(|n| !crate::wecom::local(n));
            self.st.notes.insert(0, n.clone());
            self.dirty |= topic::NOTES;
        }
        self.toast(n);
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
