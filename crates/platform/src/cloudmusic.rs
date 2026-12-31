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
}

fn allow(known: bool, count: Option<u32>, current: bool) -> bool {
    known && count == Some(0) && !current
}

pub(crate) fn dispatch(manager: &Manager, target: Target, key: Control, sent: Instant) -> Reply {
    let mut reply = Reply { target, key, sent, playing: None, failed: false };
    if key == Control::Read {
        if target.valid() {
            reply.playing = audio::cloud_playing(target.pid);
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
