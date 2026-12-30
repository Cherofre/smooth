//! A caption-only CloudMusic client can register the Windows media keys without
//! publishing an SMTC session. The key is global, so recheck at dispatch time.
use crate::{audio, keys, util, wins};
use std::time::Instant;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub hwnd: isize,
    pub pid: u32,
}

impl Target {
    fn valid(self) -> bool {
        self.pid != 0
            && wins::pid(util::hwnd(self.hwnd)) == self.pid
            && util::process_path(self.pid).is_some_and(|path| path.rsplit(['\\', '/']).next().is_some_and(|s| s.eq_ignore_ascii_case("cloudmusic.exe")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Read,
    Timeline,
    Previous,
    Toggle,
    Next,
}

#[derive(Debug)]
pub struct Reply {
    pub target: Target,
    pub key: Control,
    pub sent: Instant,
    pub playing: Option<bool>,
    pub failed: bool,
    pub timing: Option<Timing>,
}

#[derive(Debug)]
pub struct Timing {
    pub title: String,
    pub artist: String,
    pub duration: f64,
    pub position: f64,
}

fn estimate(caption: &str, row: &[String], now: f64) -> Option<Timing> {
    let [started, name, first_artist, length] = row else { return None };
    let (title, artist) = caption.rsplit_once(" - ")?;
    let (title, artist) = (title.trim(), artist.trim());
    if name.trim().is_empty() || first_artist.trim().is_empty() || title != name.trim() || !artist.contains(first_artist.trim()) {
        return None;
    }
    let duration = length.parse::<u64>().ok()? as f64 / 1000.0;
    let position = now - started.parse::<u64>().ok()? as f64 / 1000.0;
    if !(1.0..=86400.0).contains(&duration) || !(-2.0..duration).contains(&position) {
        return None;
    }
    Some(Timing { title: title.into(), artist: artist.into(), duration, position: position.max(0.0) })
}

/// Read only the most recent playback start, on a title change. No collection
/// scans for matching song names, network requests, or guesses at seek positions.
fn timing(target: Target) -> Option<Timing> {
    let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Netease\CloudMusic\Library\webdb.dat");
    let row = crate::sqlite::Db::open(&path)?.rows(c"SELECT playtime, json_extract(jsonStr,'$.name'), json_extract(jsonStr,'$.artists[0].name'), json_extract(jsonStr,'$.duration') FROM historyTracks WHERE rowid=(SELECT rowid FROM historyTracks ORDER BY playtime DESC LIMIT 1)",0)?.pop()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
    estimate(&wins::title(target.hwnd), &row, now)
}

#[test]
fn estimate_requires_a_recent_matching_song() {
    let row = ["100000", "Track", "Artist", "180500"].map(str::to_owned);
    let t = estimate("Track - Artist", &row, 125.0).unwrap();
    assert_eq!((t.position, t.duration), (25.0, 180.5));
    assert!(estimate("Other - Artist", &row, 125.0).is_none());
    assert!(estimate("Track - Other", &row, 125.0).is_none());
    assert!(estimate("Track - Artist", &row, 300.0).is_none());
    assert!(estimate("Track - Artist", &row, 0.0).is_none());
}

#[test]
#[ignore = "requires a matching currently playing local NetEase window"]
fn local_timing_for_current_song() {
    let target = wins::Lister::default().list(false).into_iter().map(|(w, _)| Target { hwnd: w.hwnd, pid: w.pid }).find(|t| t.valid()).unwrap();
    let t = timing(target).expect("no matching recent local timing");
    assert!(t.position >= 0.0 && t.position < t.duration);
    println!("Matched caption, duration {:.1}s and approximate position {:.1}s", t.duration, t.position);
}

fn allow(known: bool, count: Option<u32>, current: bool) -> bool {
    known && count == Some(0) && !current
}

pub(crate) fn dispatch(manager: &Manager, target: Target, key: Control, sent: Instant) -> Reply {
    let mut reply = Reply { target, key, sent, playing: None, failed: false, timing: None };
    if matches!(key, Control::Read | Control::Timeline) {
        if target.valid() {
            reply.playing = audio::cloud_playing(target.pid);
            if key == Control::Timeline {
                reply.timing = timing(target);
            }
        }
        return reply;
    }
    let count = manager.GetSessions().and_then(|v| v.Size()).ok();
    reply.failed = !allow(target.valid(), count, manager.GetCurrentSession().is_ok()) || sent.elapsed() > crate::media::MAX_KEY_AGE || !keys::transport(key);
    reply
}

#[test]
fn skip_other_players_and_stale_targets() {
    assert!(allow(true, Some(0), false));
    assert!(!allow(false, Some(0), false));
    assert!(!allow(true, None, false));
    assert!(!allow(true, Some(1), false));
    assert!(!allow(true, Some(0), true));
}
