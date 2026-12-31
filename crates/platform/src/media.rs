//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;
use windows_future::{AsyncStatus, IAsyncOperation};

pub(crate) const MAX_KEY_AGE: Duration = Duration::from_millis(500);

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// Its place among all that offer something to play, and how many these are.
    pub source: Option<usize>,
    pub sources: usize,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek)
            && (self.source, self.sources) == (o.source, o.sources)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Use a stable key so a disappearing player cannot redirect a click.
    Source(u64),
    Caption(bool),
    PickCaption,
    Automatic,
    Players,
    Preview(u64, Button),
    Cloud(crate::cloudmusic::Target, crate::cloudmusic::Control),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
// Stamp at submission, not when rendering a button. A slow metadata read
// must never turn an old click into a media key several seconds later.
#[derive(Clone)]
pub struct Remote(Sender<(Cmd, Instant)>);
impl Remote {
    pub fn send(&self, cmd: Cmd) -> std::result::Result<(), std::sync::mpsc::SendError<(Cmd, Instant)>> {
        self.0.send((cmd, Instant::now()))
    }
}

impl Transport {
    fn new(key: u64, session: Session, tx: &Remote) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<(Player, bool)> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let video = info.PlaybackType().and_then(|v| v.Value()).is_ok_and(|kind| kind == windows::Media::MediaPlaybackType::Video);
        Ok((
            Player {
                key: self.key,
                app: self.app.clone(),
                playing,
                can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
                can_prev: c.IsPreviousEnabled()?,
                can_next: c.IsNextEnabled()?,
            },
            video,
        ))
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

/// What Windows announced since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct News {
    sessions: bool,
    players: bool,
    song: bool,
}
/// Players announce every change several times over, and Windows does it on threads of its own that are still busy with the session
/// when the first word arrives. So let it finish before asking the same session about it.
const SETTLE: Duration = Duration::from_millis(40);

/// All the news of a moment, up to the first thing the user wants, which does not wait.
fn gather(first: (Cmd, Instant), rx: &Receiver<(Cmd, Instant)>) -> (News, Option<(Cmd, Instant)>) {
    let (mut news, mut next, until) = (News::default(), first, Instant::now() + SETTLE);
    loop {
        match next.0 {
            Cmd::Sessions => news.sessions = true,
            Cmd::Players => news.players = true,
            Cmd::Song => news.song = true,
            Cmd::Changed => {}
            _ => return (news, Some(next)),
        }
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => next = c,
            Err(_) => return (news, None),
        }
    }
}

/// The answer of a player or of Windows. One that hangs must not keep this thread for ever.
fn answer<T: RuntimeType + 'static>(asked: Result<IAsyncOperation<T>>) -> Result<T> {
    let (asked, until) = (asked?, Instant::now() + Duration::from_secs(3));
    while asked.Status()? == AsyncStatus::Started {
        if Instant::now() > until {
            let _ = asked.Cancel();
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ABORT));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    asked.GetResults()
}
/// Windows refuses while players come and go. Without another try there would be no music until the next start.
fn manager() -> Option<Manager> {
    [0, 1, 2, 5, 15, 60, 300].into_iter().find_map(|wait| {
        std::thread::sleep(Duration::from_secs(wait));
        answer(Manager::RequestAsync()).ok()
    })
}

const TICKS: f64 = 1e7;

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = answer(r.OpenReadAsync()).ok()?;
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    // Some players do not know the size beforehand, or hand it over in pieces.
    let mut b = vec![];
    loop {
        let (at, n) = (b.len(), answer::<u32>(rd.LoadAsync(1 << 16).and_then(|a| a.cast())).ok()? as usize);
        if n == 0 {
            return image::decode(&b, 400).ok();
        }
        if at + n > 20_000_000 {
            return None;
        }
        b.resize(at + n, 0);
        rd.ReadBytes(&mut b[at..]).ok()?;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Players {
    pub visible: Vec<Player>,
    pub apps: Vec<String>,
    pub occupied: bool,
}

#[derive(Clone)]
struct Filter {
    quiet: Vec<String>,
    videos: bool,
    prefer_cloud: bool,
}
static FILTER: Mutex<Filter> = Mutex::new(Filter { quiet: vec![], videos: true, prefer_cloud: false });
pub fn configure(cfg: &smooth_core::config::PillCfg) {
    *FILTER.lock().unwrap() = Filter { quiet: cfg.quiet.clone(), videos: cfg.videos, prefer_cloud: cfg.prefer_cloud };
}

/// Settings and Windows sometimes give a player its executable name and
/// sometimes its application id. Keep each app on a single switch.
const SOURCES: &[(&str, &str, &str)] = &[
    ("BiliBiliPC", "bilibili.exe", "Bilibili"),
    ("Chrome", "chrome.exe", "Google Chrome"),
    ("MSEdge", "msedge.exe", "Microsoft Edge"),
    ("308046B0AF4A39CB", "firefox.exe", "Firefox"),
    ("Tencent.QQBrowser.Default", "qqbrowser.exe", "QQ Browser"),
    ("Brave", "brave.exe", "Brave"),
    ("Vivaldi", "vivaldi.exe", "Vivaldi"),
    ("OperaStable", "opera.exe", "Opera"),
];

pub fn source_id(id: &str) -> &str {
    let exe = id.rsplit(['/', '\\']).next().unwrap_or(id);
    SOURCES.iter().find(|(key, file, _)| id.eq_ignore_ascii_case(key) || exe.eq_ignore_ascii_case(file)).map_or(id, |s| s.0)
}

pub fn known_source(id: &str) -> Option<&'static str> {
    SOURCES.iter().find(|s| s.0.eq_ignore_ascii_case(id)).map(|s| s.2)
}

pub fn netease(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.contains("cloudmusic") || id.contains("neteasemusic") || id.contains("网易云音乐")
}

impl Filter {
    fn allows(&self, id: &str, video: bool) -> bool {
        (self.videos || !video) && !self.quiet.iter().any(|q| source_id(q).eq_ignore_ascii_case(source_id(id)))
    }
}

fn choose(players: &[Player], current: Option<usize>, picked: Option<u64>, caption: bool, prefer: bool) -> Option<usize> {
    if let Some(key) = picked {
        if let Some(i) = players.iter().position(|p| p.key == key) {
            return Some(i);
        }
    }
    if prefer {
        if let Some(i) = players.iter().position(|p| netease(&p.app)) {
            return Some(i);
        }
        if caption {
            return None;
        }
    }
    current.filter(|&i| players.get(i).is_some_and(|p| p.playing)).or_else(|| players.iter().position(|p| p.playing)).or_else(|| {
        if caption {
            None
        } else {
            current.or_else(|| (!players.is_empty()).then_some(0))
        }
    })
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Remote) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn name(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}
/// The place of a player among all of them. Windows may hand out another object for the same one; then its name tells, if it is
/// the only one of that name. A browser can have several.
fn place<T: PartialEq>(all: &[T], one: &T, app: &str, name: impl Fn(&T) -> String) -> Option<usize> {
    all.iter().position(|x| x == one).or_else(|| {
        let mut same = (0..all.len()).filter(|i| name(&all[*i]) == app);
        same.next().filter(|_| same.next().is_none())
    })
}

fn read(s: &Session, song: &(String, String, Option<Arc<Pixels>>), all: &[Session]) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let end = t.EndTime()?.Duration as f64 / TICKS - t.StartTime()?.Duration as f64 / TICKS;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        app: name(s),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        position: (t.Position()?.Duration as f64 / TICKS + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
        source: place(all, s, &name(s), name),
        sources: all.len(),
    })
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Players>, post_cloud: Post<crate::cloudmusic::Reply>) -> Remote {
    let (tx, rx) = channel();
    let tx = Remote(tx);
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Some(m) = manager() else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut picked = None;
        let mut probe = crate::cloudmusic::Probe::default();
        let (mut caption, mut picked_caption) = (false, false);
        let mut song = (String::new(), String::new(), None);
        // Has a missing cover been asked for a second time?
        let mut again = false;
        let mut last: Option<Track> = None;
        let (mut news, mut wish, mut sent) = (News { sessions: true, ..Default::default() }, None, Instant::now());
        let mut transports = Vec::new();
        let mut players = Players::default();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        let mut occupied = false;
        loop {
            if news.sessions {
                let raw: Vec<Session> = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                occupied = !raw.is_empty();
                // Windows also says so when only the current player changes: a session that is still there keeps its key
                // and its subscription. A stale preview click must never control a replacement session.
                let mut old = std::mem::take(&mut transports);
                transports = raw
                    .iter()
                    .filter_map(|s| match old.iter().position(|t: &Transport| t.session == *s) {
                        Some(i) => Some(old.swap_remove(i)),
                        None => {
                            sequence += 1;
                            Transport::new(sequence, s.clone(), &own).ok()
                        }
                    })
                    .collect();
            }
            if let Some(Cmd::Cloud(target, key)) = wish {
                post_cloud(probe.dispatch(&m, target, key, sent));
            }
            let select = matches!(wish, Some(Cmd::Source(_) | Cmd::PickCaption | Cmd::Caption(_) | Cmd::Automatic));
            if news.sessions || news.players || news.song || select {
                let filter = FILTER.lock().unwrap().clone();
                let mut next = Players { occupied, ..Default::default() };
                all.clear();
                for transport in &transports {
                    next.apps.push(transport.app.clone());
                    if let Ok((player, video)) = transport.state() {
                        if filter.allows(&player.app, video) {
                            next.visible.push(player);
                            all.push(transport.session.clone());
                        }
                    }
                }
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
                match wish {
                    Some(Cmd::Caption(on)) => {
                        caption = on;
                        picked_caption &= on;
                    }
                    Some(Cmd::PickCaption) if caption => {
                        picked_caption = true;
                        picked = None;
                    }
                    Some(Cmd::Source(key)) if players.visible.iter().any(|p| p.key == key) => {
                        picked_caption = false;
                        picked = Some(key);
                    }
                    Some(Cmd::Automatic) => {
                        picked_caption = false;
                        picked = None;
                    }
                    _ => {}
                }
                picked = picked.filter(|key| players.visible.iter().any(|p| p.key == *key));
                let current = m.GetCurrentSession().ok().and_then(|c| place(&all, &c, &name(&c), name));
                let index = if picked_caption { None } else { choose(&players.visible, current, picked, caption, filter.prefer_cloud) };
                let chosen = index.and_then(|i| all.get(i)).cloned();
                if watch.as_ref().map(|w| &w.session) != chosen.as_ref() {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    song = Default::default();
                    again = false;
                    news.song = true;
                }
            }
            if let Some(Cmd::Preview(key, button)) = wish {
                if let Some(p) = transports.iter().find(|p| p.key == key && players.visible.iter().any(|v| v.key == key)) {
                    let _ = p.press(button);
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                let _ = match wish {
                    Some(Cmd::Next | Cmd::Prev) if sent.elapsed() > MAX_KEY_AGE => Ok(()),
                    Some(Cmd::Toggle) => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Some(Cmd::Next) => s.TrySkipNextAsync().map(|_| ()),
                    Some(Cmd::Prev) => s.TrySkipPreviousAsync().map(|_| ()),
                    Some(Cmd::Seek(t)) => s.TryChangePlaybackPositionAsync((t * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
                if !(news.song || again || song.0.is_empty()) && song.2.is_none() {
                    (news.song, again) = (true, true);
                }
                if news.song {
                    if let Ok(p) = answer(s.TryGetMediaPropertiesAsync()) {
                        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                        let new = p.Thumbnail().ok().and_then(|t| cover(&t));
                        // Keep the same picture object when nothing changed, so nothing is redrawn.
                        let keep = song.0 == title && song.1 == artist && song.2.as_deref() == new.as_ref();
                        if !keep {
                            again &= song.0 == title && song.1 == artist;
                            song = (title, artist, new.map(Arc::new));
                        }
                    }
                }
            } else {
                song = Default::default();
            }
            let now = watch.as_ref().and_then(|w| read(&w.session, &song, &all).ok()).filter(|t| !t.title.is_empty());
            if now != last {
                last = now.clone();
                post(now);
            }
            (news, wish) = match rx.recv() {
                Ok(c) => {
                    let (news, wish) = gather(c, &rx);
                    (
                        news,
                        wish.map(|(cmd, at)| {
                            sent = at;
                            cmd
                        }),
                    )
                }
                Err(_) => break,
            };
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_sources_stay_out_of_the_player_list() {
        let mut f = Filter { quiet: vec![], videos: true, prefer_cloud: false };
        assert!(f.allows("BiliBiliPC", true));
        f.quiet.push("BiliBiliPC".into());
        assert!(!f.allows("bilibilipc", false));
        assert!(!f.allows(r"D:\Apps\Bilibili.exe", false));
        assert_eq!(source_id("chrome.exe"), "Chrome");
        assert!(f.allows("Chrome", true));
        f.videos = false;
        assert!(!f.allows("Chrome", true));
        assert!(f.allows("Chrome", false));
        assert_eq!(known_source("MSEdge"), Some("Microsoft Edge"));
    }
    #[test]
    fn manual_choice_wins_and_paused_browser_yields_to_caption() {
        let player = |key, app: &str, playing| Player { key, app: app.into(), playing, can_play_pause: true, can_prev: false, can_next: false };
        let mut all = vec![player(3, "MSEdge", false)];
        assert_eq!(choose(&all, Some(0), None, true, false), None);
        assert_eq!(choose(&all, Some(0), Some(3), true, true), Some(0));
        all[0].playing = true;
        assert_eq!(choose(&all, Some(0), None, true, false), Some(0));
        assert_eq!(choose(&all, Some(0), None, true, true), None);
        all.push(player(9, "CloudMusic.exe", false));
        assert_eq!(choose(&all, Some(0), None, false, true), Some(1));
        assert_eq!(choose(&all, Some(0), Some(3), false, true), Some(0));
        assert_eq!(choose(&[], None, Some(9), false, false), None);
    }
    #[test]
    fn a_player_is_found_by_its_name_only_if_that_is_its_own() {
        let name = |s: &(i32, &str)| s.1.to_string();
        let all = [(1, "browser"), (2, "browser"), (3, "songs")];
        assert_eq!(place(&all, &(2, "browser"), "browser", name), Some(1));
        assert_eq!(place(&all, &(7, "songs"), "songs", name), Some(2));
        assert_eq!(place(&all, &(7, "browser"), "browser", name), None);
        assert_eq!(place(&all, &(7, "radio"), "radio", name), None);
    }
    #[test]
    fn news_come_together_and_wishes_at_once() {
        let (tx, rx) = channel();
        let tx = Remote(tx);
        [Cmd::Players, Cmd::Changed, Cmd::Song, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather((Cmd::Changed, Instant::now()), &rx), (News { players: true, song: true, sessions: false }, None));
        [Cmd::Toggle, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        let (news, wish) = gather((Cmd::Sessions, Instant::now()), &rx);
        assert_eq!((news, wish.map(|w| w.0)), (News { sessions: true, ..Default::default() }, Some(Cmd::Toggle)));
        assert_eq!(rx.try_recv().map(|v| v.0), Ok(Cmd::Changed), "what came later is still there");
    }
}
