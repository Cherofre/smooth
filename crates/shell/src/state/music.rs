//! Playback feedback and the CloudMusic caption fallback.
#[cfg(test)]
use super::Pill;
use super::State;
use smooth_platform as os;
use std::time::{Duration, Instant};

// Shared by the pill and Home. Drop repeats instead of scheduling them.
// A quick title change should not turn a double click into a second skip.
#[derive(Default)]
pub struct MusicClicks {
    pub pending: Option<os::media::Cmd>,
    skip: Option<Instant>,
    toggle: Option<Instant>,
}

impl MusicClicks {
    pub fn accept(&mut self, cmd: os::media::Cmd, now: Instant) -> bool {
        use os::{cloudmusic::Control, media::Cmd};
        let recent = |t: Instant| now.saturating_duration_since(t) < Duration::from_millis(450);
        match cmd {
            Cmd::Prev | Cmd::Next | Cmd::Cloud(_, Control::Previous | Control::Next) => {
                if self.pending.is_some() || self.skip.is_some_and(recent) {
                    return false;
                }
                self.pending = Some(cmd);
                self.skip = Some(now);
            }
            Cmd::Toggle | Cmd::Cloud(_, Control::Toggle) => {
                if self.toggle.is_some_and(recent) {
                    return false;
                }
                self.toggle = Some(now);
            }
            _ => {}
        }
        true
    }

    pub fn label(&self) -> &'static str {
        if smooth_core::i18n::tag().starts_with("zh") {
            "切换中…"
        } else {
            "Switching…"
        }
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        self.skip.map_or(Duration::ZERO, |t| Duration::from_secs(4).saturating_sub(now.saturating_duration_since(t)))
    }

    pub fn outdated(&self, sent: Instant) -> bool {
        self.toggle.is_some_and(|t| sent < t) || self.skip.is_some_and(|t| sent < t)
    }
}

// Only accept captions from the desktop client, never from a browser.
fn cloud_caption<'a>(exe: &str, caption: &'a str) -> Option<(&'a str, &'a str)> {
    if !exe.rsplit(['\\', '/']).next()?.eq_ignore_ascii_case("cloudmusic.exe") {
        return None;
    }
    let (title, artist) = caption.rsplit_once(" - ")?;
    let (title, artist) = (title.trim(), artist.trim());
    if title.is_empty() || artist.is_empty() || matches!(artist, "网易云音乐" | "NetEase Cloud Music") {
        return None;
    }
    Some((title, artist))
}

#[test]
#[ignore = "requires the desktop CloudMusic client with a song title"]
fn live_cloud_title() {
    let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "zh-cn", accent: None };
    let mut st = State::new(Default::default(), look);
    st.cfg.home.media = true;
    st.wins = os::wins::Lister::default().list(false).into_iter().map(|(w, _)| w).collect();
    assert!(st.refresh_caption());
    assert_eq!(st.pill(1), Pill::Media);
    assert!(!st.refresh_caption());
    let track = st.track.as_mut().unwrap();
    assert_eq!(track.sources, 0);
    assert!(!track.playing && !track.can_seek && track.can_next && track.can_prev);
    assert!(st.cloud.is_some());
    track.sources = 1;
    st.wins.clear();
    assert!(!st.refresh_caption());
    assert!(st.cloud.is_none());
    st.track.as_mut().unwrap().sources = 0;
    assert!(st.refresh_caption());
    assert!(st.track.is_none());
}

#[test]
fn detached_player_frees_the_pill_until_unpinned() {
    let mut st = State::new(Default::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "zh-cn", accent: None });
    st.cfg.home.floating_music = true;
    assert!(!st.floating_music());
    st.wins.push(os::wins::Win { hwnd: 3, pid: 4, exe: "cloudmusic.exe".into(), title: "A - Artist".into(), aumid: String::new(), minimized: true, monitor: 1 });
    assert!(st.refresh_caption());
    for playing in [false, true] {
        st.track.as_mut().unwrap().playing = playing;
        assert!(st.floating_music());
        assert_ne!(st.pill(1), Pill::Media);
        st.cfg.home.floating_music = false;
        assert_eq!(st.pill(1), Pill::Media);
        st.cfg.home.floating_music = true;
    }
    st.cfg.home.media = false;
    assert!(!st.floating_music());
    assert!(!st.refresh_caption(), "the pill is independent of Home");
    st.cfg.pill.music = false;
    assert!(st.refresh_caption());
    assert!(st.track.is_none());
}

#[test]
fn slow_song_change_drops_repeats_and_keeps_the_pill() {
    use os::{cloudmusic::Control, media::Cmd};
    let mut st = State::new(Default::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "zh-cn", accent: None });
    st.cfg.home.media = true;
    st.wins.push(os::wins::Win { hwnd: 3, pid: 4, exe: "cloudmusic.exe".into(), title: "A - Artist".into(), aumid: String::new(), minimized: true, monitor: 1 });
    assert!(st.refresh_caption());
    let target = st.cloud.unwrap();
    let next = Cmd::Cloud(target, Control::Next);
    let prev = Cmd::Cloud(target, Control::Previous);
    let now = Instant::now();
    assert!(st.music_clicks.accept(next, now));
    assert!(!st.check_song(target, "A - Artist".into()));
    st.wins[0].title = "网易云音乐".into();
    assert!(!st.refresh_caption());
    assert_eq!(st.track.as_ref().unwrap().title, "A");
    for i in 1..=15 {
        assert!(!st.music_clicks.accept(if i % 2 == 0 { prev } else { next }, now + Duration::from_millis(i * 200)));
    }
    assert_eq!(st.music_clicks.pending, Some(next));
    assert_eq!(st.music_clicks.remaining(now + Duration::from_secs(4)), Duration::ZERO);
    assert!(!st.check_song(os::cloudmusic::Target { pid: 5, ..target }, "B - Artist".into()));
    assert!(st.check_song(target, "B - Artist".into()));
    assert_eq!(st.track.as_ref().unwrap().title, "B");
    assert_eq!(st.music_clicks.pending, None);
    assert!(st.music_clicks.accept(prev, now + Duration::from_millis(3100)));
}

#[test]
fn quick_song_change_and_toggle_dont_replay_double_clicks() {
    use os::media::Cmd;
    let mut clicks = MusicClicks::default();
    let now = Instant::now();
    assert!(clicks.accept(Cmd::Next, now));
    clicks.pending = None;
    assert!(!clicks.accept(Cmd::Next, now + Duration::from_millis(120)));
    assert!(clicks.accept(Cmd::Prev, now + Duration::from_millis(500)));
    assert!(clicks.accept(Cmd::Toggle, now + Duration::from_millis(550)));
    assert!(!clicks.accept(Cmd::Toggle, now + Duration::from_millis(650)));
    assert!(clicks.outdated(now + Duration::from_millis(530)));
    assert!(!clicks.outdated(now + Duration::from_millis(680)));
    assert!(clicks.accept(Cmd::Toggle, now + Duration::from_millis(1100)));
}

#[test]
fn cloud_caption_requires_the_right_exe_and_a_song() {
    assert_eq!(cloud_caption(r"D:\CloudMusic\CloudMusic.EXE", "歌曲 - Live - 歌手"), Some(("歌曲 - Live", "歌手")));
    assert_eq!(cloud_caption("browser.exe", "歌曲 - 歌手"), None);
    assert_eq!(cloud_caption("cloudmusic.exe", "网易云音乐"), None);
    assert_eq!(cloud_caption("cloudmusic.exe", " - 歌手"), None);
    assert_eq!(cloud_caption("cloudmusic.exe", "首页 - 网易云音乐"), None);
}

impl State {
    pub fn caption_source(&self) -> Option<(&String, &str, &str, os::cloudmusic::Target)> {
        if !self.cfg.pill.cloudmusic || !(self.cfg.home.media || self.cfg.pill.music) || self.media_apps.iter().any(|id| os::media::netease(id)) {
            return None;
        }
        self.wins.iter().find_map(|w| {
            let (title, artist) = cloud_caption(&w.exe, &w.title)?;
            let id = self.owner.get(&w.hwnd).unwrap_or(&w.exe);
            if self.cfg.pill.quiet.iter().any(|q| q.eq_ignore_ascii_case(id) || q.eq_ignore_ascii_case(&w.exe)) {
                return None;
            }
            Some((id, title, artist, os::cloudmusic::Target { hwnd: w.hwnd, pid: w.pid }))
        })
    }

    // sources == 0 is reserved for caption metadata. A native session wins.
    pub fn refresh_caption(&mut self) -> bool {
        if self.track.as_ref().is_some_and(|t| t.sources > 0) {
            self.cloud = None;
            return false;
        }
        let found = self.caption_source().map(|(id, title, artist, target)| (id.clone(), title.to_owned(), artist.to_owned(), target));
        let Some((id, title, artist, target)) = found else {
            // Some builds temporarily replace the title with the app name while buffering.
            if let Some(os::media::Cmd::Cloud(target, _)) = self.music_clicks.pending {
                if self.cfg.pill.cloudmusic
                    && (self.cfg.home.media || self.cfg.pill.music)
                    && self.music_clicks.remaining(Instant::now()) > Duration::ZERO
                    && self.wins.iter().any(|w| (w.hwnd, w.pid) == (target.hwnd, target.pid))
                {
                    return false;
                }
            }
            self.cloud = None;
            self.music_clicks.pending = None;
            return self.track.take().is_some();
        };
        let same = self.cloud.replace(target) == Some(target);
        if same && self.track.as_ref().is_some_and(|t| t.app == id && t.title == title && t.artist == artist) {
            return false;
        }
        self.music_clicks.pending = None;
        self.track = Some(os::media::Track {
            app: id,
            title,
            artist,
            cover: None,
            playing: same && self.track.as_ref().is_some_and(|t| t.playing),
            position: 0.0,
            duration: 0.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: false,
            sources: 0,
            source: None,
        });
        true
    }

    // A skip may finish after the shell event or give no event at all.
    // Update only the known window, without rebuilding the whole taskbar.
    pub fn check_song(&mut self, target: os::cloudmusic::Target, caption: String) -> bool {
        if self.cloud != Some(target) {
            return false;
        }
        let Some(w) = self.wins.iter_mut().find(|w| w.hwnd == target.hwnd && w.pid == target.pid) else { return false };
        if w.title == caption || cloud_caption(&w.exe, &caption).is_none() {
            return false;
        }
        w.title = caption;
        self.refresh_caption()
    }

    pub fn floating_music(&self) -> bool {
        self.cfg.home.media && self.cfg.home.floating_music && self.track.is_some()
    }
}

#[test]
fn caption_is_a_player_beside_a_browser_but_never_duplicates_netease() {
    let mut st = State::new(Default::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "zh-cn", accent: None });
    st.wins.push(os::wins::Win { hwnd: 3, pid: 4, exe: "cloudmusic.exe".into(), title: "A - Artist".into(), aumid: String::new(), minimized: true, monitor: 1 });
    st.media_apps = vec!["Chrome".into()];
    st.has_sessions = true;
    assert!(st.refresh_caption());
    assert!(st.cloud.is_some());
    st.media_apps.push("CloudMusic.exe".into());
    assert!(st.refresh_caption());
    assert!(st.cloud.is_none());
    st.media_apps.clear();
    st.cfg.pill.cloudmusic = false;
    assert!(st.caption_source().is_none());
}

#[test]
fn paused_caption_expires_only_in_the_pill_and_can_resume_the_same_song() {
    let mut st = State::new(Default::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "zh-cn", accent: None });
    st.wins.push(os::wins::Win { hwnd: 3, pid: 4, exe: "cloudmusic.exe".into(), title: "A - Artist".into(), aumid: String::new(), minimized: true, monitor: 1 });
    assert!(st.refresh_caption());
    let now = Instant::now();
    st.sync_pause(now - super::SILENCE);
    assert!(!st.refresh_caption());
    st.sync_pause(now);
    assert_eq!(st.pill(1), Pill::Idle);
    assert_eq!(st.pill(2), Pill::Idle);
    st.cfg.home.floating_music = true;
    assert!(st.floating_music());
    st.cfg.home.floating_music = false;
    st.track.as_mut().unwrap().playing = true;
    st.sync_pause(now);
    assert_eq!(st.pill(1), Pill::Media);
}
