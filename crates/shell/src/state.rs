//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Config, Island};
use smooth_core::date::{minutes, Date};
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    WheelVolume,
    FloatingMusic,
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    /// The languages to choose from.
    Language,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    About,
}
impl Page {
    pub const ALL: [Page; 11] = [Page::General, Page::Look, Page::Bar, Page::Home, Page::Search, Page::Alerts, Page::Keys, Page::Ai, Page::Feeds, Page::Privacy, Page::About];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Which programs of Claude tell its limits. Claude Code has to be connected; the app is read as well then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Claude {
    Off,
    App,
    Code,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    ShowDesktop,
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mixer,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    Claude(Claude),
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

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

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub cloud: Option<os::cloudmusic::Target>,
    pub music_clicks: MusicClicks,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,
    pub tray_alerts: HashMap<String, Instant>,
    pub tray_dim: bool,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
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
    st.wins = os::wins::Lister::default().list();
    assert!(st.refresh_caption());
    assert_eq!(st.pill(), Pill::Media);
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
        assert_ne!(st.pill(), Pill::Media);
        st.cfg.home.floating_music = false;
        assert_eq!(st.pill(), Pill::Media);
        st.cfg.home.floating_music = true;
    }
    st.cfg.home.media = false;
    assert!(!st.floating_music());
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
    // sources == 0 is reserved for caption metadata. A native session wins.
    pub fn refresh_caption(&mut self) -> bool {
        if self.track.as_ref().is_some_and(|t| t.sources > 0) {
            self.cloud = None;
            return false;
        }
        let found = if self.cfg.home.media && self.players.is_empty() {
            self.wins.iter().find_map(|w| {
                let (title, artist) = cloud_caption(&w.exe, &w.title)?;
                Some((self.owner.get(&w.hwnd).unwrap_or(&w.exe), title, artist, os::cloudmusic::Target { hwnd: w.hwnd, pid: w.pid }))
            })
        } else {
            None
        };
        let Some((id, title, artist, target)) = found else {
            // Some builds temporarily replace the title with the app name while buffering.
            if let Some(os::media::Cmd::Cloud(target, _)) = self.music_clicks.pending {
                if self.cfg.home.media && self.players.is_empty() && self.wins.iter().any(|w| (w.hwnd, w.pid) == (target.hwnd, target.pid)) {
                    return false;
                }
            }
            self.cloud = None;
            self.music_clicks.pending = None;
            return self.track.take().is_some();
        };
        let same = self.cloud.replace(target) == Some(target);
        if same && self.track.as_ref().is_some_and(|t| t.app == *id && t.title == title && t.artist == artist) {
            return false;
        }
        self.music_clicks.pending = None;
        self.track = Some(os::media::Track {
            app: id.clone(),
            title: title.into(),
            artist: artist.into(),
            cover: None,
            playing: same && self.track.as_ref().is_some_and(|t| t.playing),
            position: 0.0,
            duration: 0.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: false,
            sources: 0,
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

    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            cloud: None,
            music_clicks: Default::default(),
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            code: None,
            shot: None,
            volume_until: None,
            tray: vec![],
            tray_alerts: HashMap::new(),
            tray_dim: false,
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn installed_name(&self, exe: &str) -> Option<&str> {
        self.apps.iter().find(|a| (a.target.eq_ignore_ascii_case(exe) || a.id.eq_ignore_ascii_case(exe)) && !a.name.trim().is_empty()).map(|a| a.name.trim())
    }

    /// Return true only once for each path that needs a background file lookup.
    pub fn remember_tray_name(&mut self, exe: &str) -> bool {
        if exe.is_empty() || self.names.contains_key(exe) {
            return false;
        }
        let name = self.installed_name(exe);
        let describe = name.is_none();
        self.names.insert(exe.to_string(), name.map(str::to_owned).unwrap_or_else(|| os::util::file_stem(exe)));
        describe
    }

    // The initial list of installed applications often arrives after the icons.
    pub fn update_tray_names(&mut self) {
        for i in &self.tray {
            let Some(exe) = i.exe.as_deref() else { continue };
            if let Some(name) = self.installed_name(exe).map(str::to_owned) {
                self.names.insert(exe.to_owned(), name);
            }
        }
    }

    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn floating_music(&self) -> bool {
        self.cfg.home.media && self.cfg.home.floating_music && self.track.is_some()
    }

    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if !self.floating_music() && self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if !self.floating_music() && self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false }];
        assert_eq!(st.pill(), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
}
