//! WXWork may use its own popup. Only use attention signals Windows already
//! sends to the shell. No access to chat windows, tooltip text or message data.
use smooth_platform::{image::Pixels, notify::Note, tray, util};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const ID: u32 = u32::MAX;
const NAME: &str = "企业微信";

pub fn client(path: &str) -> bool {
    path.rsplit(['\\', '/']).next().is_some_and(|s| s.eq_ignore_ascii_case("wxwork.exe"))
}

pub fn local(n: &Note) -> bool {
    n.id == ID && n.app == NAME
}

pub fn native(n: &Note) -> bool {
    client(&n.aumid) || [NAME, "WeCom", "WeChat Work", "WXWork"].iter().any(|s| n.app.eq_ignore_ascii_case(s) || n.aumid.eq_ignore_ascii_case(s))
}

pub fn note(aumid: String) -> Note {
    Note { id: ID, app: NAME.into(), aumid, title: NAME.into(), body: "有新提醒，点击查看".into(), at: util::now(), face: None, click: None, source: None, tray: None, asks: false }
}

#[derive(Clone, Copy)]
pub enum Source {
    Taskbar,
    Tray,
}

#[derive(Default)]
pub struct Signals {
    frame: Option<(isize, u32, Instant, Arc<Pixels>)>,
    taskbar: Option<Instant>,
    tray_blink: Option<Instant>,
    shown: Option<Instant>,
    focused: bool,
    left: Option<Instant>,
}

impl Signals {
    // Returning to the chat clears the old reminder. When it goes back to
    // the tray its icon can resume flashing for the *old* unread messages.
    pub fn focus(&mut self, front: bool, now: Instant) {
        if self.focused != front {
            *self = Self { focused: front, left: (!front).then_some(now), ..Default::default() };
        }
    }

    // An unread tray icon can blink for hours. Only join frames from the same
    // source. A new taskbar burst must still get through (and vice versa).
    pub fn begins(&mut self, source: Source, now: Instant) -> bool {
        // A shell redraw can coincide with minimizing. Do not latch that
        // one frame as a burst: a following flash can still signal a message.
        if matches!(source, Source::Taskbar) && self.left.is_some_and(|t| now.duration_since(t) < Duration::from_millis(350)) {
            return false;
        }
        let last = match source {
            Source::Taskbar => &mut self.taskbar,
            Source::Tray => &mut self.tray_blink,
        };
        let first = last.replace(now).is_none_or(|t| now.duration_since(t) >= smooth_core::blink::REST);
        // Consume the whole resumed tray animation, never a new taskbar request.
        if matches!(source, Source::Tray) && self.left.is_some_and(|t| now.duration_since(t) < smooth_core::blink::REST) {
            return false;
        }
        first && self.shown.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(8))
    }

    // The shared cooldown runs from a displayed alert, never the last animation frame.
    pub fn shown(&mut self, now: Instant) {
        self.shown = Some(now);
    }

    pub fn tray(&mut self, old: &[tray::Icon], icons: &[tray::Icon], now: Instant) -> Option<String> {
        for i in icons.iter().filter(|i| i.available() && (!i.pin_key.starts_with("app:") || i.pin_key.starts_with("app:wxwork:"))) {
            let Some(before) = old.iter().find(|o| o.hwnd == i.hwnd && o.uid == i.uid && o.pin_key == i.pin_key && o.available()) else { continue };
            let (Some(a), Some(b)) = (&before.image, &i.image) else { continue };
            // Restoring the normal frame ends a blink, it never starts one.
            if before.dim || (!i.dim && Arc::ptr_eq(a, b)) {
                continue;
            }
            let Some(path) = i.exe.as_deref().map(str::to_owned).or_else(|| util::process_path(tray::owner_pid(i))).filter(|s| client(s)) else { continue };
            if i.dim || self.changed(i.hwnd, i.uid, now, a, b) {
                return Some(path);
            }
        }
        None
    }

    // Require A -> B -> A on the same icon, or a newly added red badge.
    fn changed(&mut self, hwnd: isize, uid: u32, now: Instant, a: &Arc<Pixels>, b: &Pixels) -> bool {
        let blink = self.frame.replace((hwnd, uid, now, a.clone())).is_some_and(|(h, u, t, p)| (hwnd, uid) == (h, u) && now.duration_since(t) < Duration::from_secs(2) && p.as_ref() == b);
        blink || (red_badge(b) && !red_badge(a))
    }
}

fn red_badge(p: &Pixels) -> bool {
    p.bgra.chunks_exact(4).filter(|v| v[3] > 180 && v[2] > 180 && v[1] < 110 && v[0] < 110).take(4).count() == 4
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pixels(color: [u8; 4]) -> Arc<Pixels> {
        Arc::new(Pixels { w: 4, h: 4, bgra: color.repeat(16) })
    }
    #[test]
    fn only_wecom() {
        assert!(client(r"C:\Program Files\WXWork\WXWork.exe"));
        assert!(!client("fakeWXWork.exe"));
        assert!(!client("WeChat.exe"));
        let mut n = note("wxwork.exe".into());
        assert!(local(&n));
        n.id = 77;
        assert!(!local(&n) && native(&n));
    }
    #[test]
    fn blink_and_badge() {
        let mut s = Signals::default();
        let (a, b, c) = (pixels([220, 100, 50, 255]), pixels([0; 4]), pixels([60, 70, 255, 255]));
        let now = Instant::now();
        assert!(!s.changed(1, 1, now, &a, &b));
        assert!(!s.changed(1, 2, now, &b, &a));
        assert!(!s.changed(1, 2, now + Duration::from_secs(5), &a, &b));
        assert!(s.changed(1, 2, now + Duration::from_millis(5500), &b, &a));
        assert!(s.changed(2, 1, now + Duration::from_secs(6), &a, &c));
    }
    #[test]
    #[ignore = "requires a running WeCom window handle in WXWORK_HWND"]
    fn live_wecom_owner_with_simulated_blink() {
        let mut s = Signals::default();
        let now = Instant::now();
        let mut a = tray::Icon::default();
        a.hwnd = std::env::var("WXWORK_HWND").unwrap().parse().unwrap();
        a.pin_key = "app:wxwork:0".into();
        a.image = Some(pixels([255, 110, 30, 255]));
        let mut b = a.clone();
        b.image = Some(pixels([0; 4]));
        let (a, b) = (&[a][..], &[b][..]);
        assert!(s.tray(&[], a, now).is_none());
        assert!(s.tray(a, a, now).is_none());
        assert!(s.tray(a, b, now).is_none());
        assert!(s.tray(b, a, now + Duration::from_millis(600)).is_some_and(|p| client(&p)));
    }

    #[test]
    fn dim_frames_are_attention_signals_even_if_the_bitmap_is_cached() {
        let mut a = tray::Icon::default();
        a.exe = Some("WXWork.exe".into());
        a.image = Some(pixels([90, 100, 230, 255]));
        let mut b = a.clone();
        b.dim = true;
        let mut events = Signals::default();
        let now = Instant::now();
        assert!(events.tray(std::slice::from_ref(&a), std::slice::from_ref(&b), now).is_some());
        assert!(events.begins(Source::Tray, now));
        events.shown(now);
        assert!(events.tray(&[b], &[a], now).is_none());
        assert!(!events.begins(Source::Tray, now + Duration::from_millis(400)));
    }

    #[test]
    fn returning_to_tray_does_not_repeat_unread_alerts() {
        let mut s = Signals::default();
        let time = Instant::now();
        let at = |ms| time + Duration::from_millis(ms);
        s.focus(true, time);
        s.focus(false, at(50));
        assert!(!s.begins(Source::Taskbar, at(120)));
        for i in 1..=12 {
            assert!(!s.begins(Source::Tray, at(i * 500)));
            if i == 1 {
                assert!(s.begins(Source::Taskbar, at(501)));
            }
        }
        assert!(s.begins(Source::Tray, at(9000)));
    }

    #[test]
    fn one_alert_per_burst() {
        let mut s = Signals::default();
        let now = Instant::now();
        assert!(s.begins(Source::Taskbar, now));
        s.shown(now);
        for i in 1..30 {
            assert!(!s.begins(Source::Taskbar, now + Duration::from_secs(i)));
        }
        assert!(s.begins(Source::Taskbar, now + Duration::from_secs(40)));
    }

    #[test]
    fn an_unread_tray_icon_cannot_swallow_later_taskbar_bursts() {
        let mut s = Signals::default();
        let start = Instant::now();
        let mut shown = Vec::new();
        for ms in (0..=57_000).step_by(500) {
            let now = start + Duration::from_millis(ms);
            let flash = ms % 1000 == 0 && matches!(ms / 1000, 0..=3 | 12..=19 | 57);
            for source in [Some(Source::Tray), flash.then_some(Source::Taskbar)].into_iter().flatten() {
                if s.begins(source, now) {
                    s.shown(now);
                    shown.push(ms);
                }
            }
        }
        assert_eq!(shown, [0, 12_000, 57_000]);
    }

    #[test]
    fn only_a_delivered_alert_starts_the_shared_cooldown() {
        let mut s = Signals::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(s.begins(Source::Tray, start)); // Quiet, never displayed.
        assert!(s.begins(Source::Taskbar, at(100)));
        s.shown(at(100));
        assert!(!s.begins(Source::Tray, at(7000)));
        assert!(s.begins(Source::Taskbar, at(8100)));
        s.shown(at(9000)); // Native notification.
        assert!(!s.begins(Source::Tray, at(12_000)));
        assert!(s.begins(Source::Tray, at(17_000)));
    }
}
