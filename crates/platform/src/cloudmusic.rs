//! A caption-only CloudMusic client can register the Windows media keys without
//! publishing an SMTC session. The key is global, so recheck at dispatch time.
use crate::{audio, keys, util, wins};
use std::time::{Duration, Instant};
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

/// Ignore fades and brief gaps. A failed read cannot confirm a pause.
#[derive(Default)]
pub(crate) struct Probe {
    quiet: Option<(Target, Instant)>,
}

impl Probe {
    fn observe(&mut self, target: Target, signal: Option<audio::CloudSignal>, now: Instant) -> Option<bool> {
        use audio::CloudSignal::*;
        let old = self.quiet.take();
        match signal? {
            Audible => Some(true),
            Inactive => Some(false),
            Quiet => {
                let since = old.filter(|(t, _)| *t == target).map_or(now, |(_, at)| at);
                self.quiet = Some((target, since));
                (now.duration_since(since) >= Duration::from_secs(10)).then_some(false)
            }
        }
    }

    pub(crate) fn dispatch(&mut self, manager: &Manager, target: Target, key: Control, sent: Instant) -> Reply {
        let mut reply = Reply { target, key, sent, playing: None, failed: false };
        if key == Control::Read {
            let signal = target.valid().then(|| audio::cloud_signal(target.pid)).flatten();
            reply.playing = self.observe(target, signal, sent);
            return reply;
        }
        self.quiet = None;
        let count = manager.GetSessions().and_then(|v| v.Size()).ok();
        reply.failed = !allow(target.valid(), count, manager.GetCurrentSession().is_ok()) || sent.elapsed() > crate::media::MAX_KEY_AGE || !keys::transport(key);
        reply
    }
}

#[test]
fn a_quiet_stream_must_stay_quiet_before_it_counts_as_paused() {
    use audio::CloudSignal::*;
    let mut probe = Probe::default();
    let a = Target { hwnd: 1, pid: 2 };
    let b = Target { hwnd: 2, pid: 3 };
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    assert_eq!(probe.observe(a, Some(Quiet), start), None);
    assert_eq!(probe.observe(a, Some(Quiet), at(5)), None);
    assert_eq!(probe.observe(a, Some(Audible), at(6)), Some(true));
    assert_eq!(probe.observe(a, Some(Quiet), at(11)), None);
    assert_eq!(probe.observe(b, Some(Quiet), at(21)), None);
    assert_eq!(probe.observe(b, None, at(27)), None);
    assert_eq!(probe.observe(b, Some(Quiet), at(32)), None);
    assert_eq!(probe.observe(b, Some(Quiet), at(42)), Some(false));
    assert_eq!(probe.observe(b, Some(Audible), at(47)), Some(true));
    assert_eq!(probe.observe(b, Some(Inactive), at(48)), Some(false));
}

#[test]
fn skip_other_players_and_stale_targets() {
    assert!(allow(true, Some(0), false));
    assert!(!allow(false, Some(0), false));
    assert!(!allow(true, None, false));
    assert!(!allow(true, Some(1), false));
    assert!(!allow(true, Some(0), true));
}
