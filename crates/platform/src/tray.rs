//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::{self, Pixels};
use crate::util::{hwnd, id, text};
use crate::Post;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    guid: u128,
    /// Window handles, list positions and tooltips can all change during a session.
    pub pin_key: String,
    /// Cached when the owner registers its icon, even if it has no taskbar window.
    pub exe: Option<std::sync::Arc<str>>,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    /// A blank animation frame. Keep the last graphic and the clickable slot.
    pub dim: bool,
    callback: u32,
    version: u32,
}

impl Icon {
    pub fn available(&self) -> bool {
        !self.hidden && !self.of_windows() && self.image.is_some()
    }

    /// Volume, network, battery and notifications, which Windows itself puts there.
    pub fn of_windows(&self) -> bool {
        (0x7820_AE73..=0x7820_AE76).contains(&(self.guid as u32))
    }

    fn matches(&self, guid: u128, hwnd: isize, uid: u32) -> bool {
        if guid != 0 {
            self.guid == guid
        } else {
            self.hwnd == hwnd && self.uid == uid
        }
    }
}

fn owner_path(window: isize) -> Option<std::sync::Arc<str>> {
    if window == 0 {
        return None;
    }
    crate::util::process_path(crate::wins::pid(hwnd(window))).map(Into::into)
}

fn pin_key(r: &Request, by_guid: bool, exe: Option<&str>) -> String {
    if by_guid {
        return format!("guid:{:032x}", r.guid);
    }
    if let Some(path) = exe {
        return format!("app:{}:{}", crate::util::file_stem(path).to_lowercase(), r.uid);
    }
    let h = hwnd(r.hwnd);
    // A higher-integrity process may not allow a query for its executable.
    let mut name = [0u16; 256];
    let len = unsafe { GetClassNameW(h, &mut name) };
    format!("class:{}:{}", String::from_utf16_lossy(&name[..len as usize]), r.uid)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// An old-style balloon: icon owner, title, text.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
    },
}

/// One request to add, change or remove an icon, as it travels between processes.
#[derive(Debug, PartialEq)]
struct Request {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: isize,
    tip: String,
    state: u32,
    mask: u32,
    info: String,
    version: u32,
    title: String,
    guid: u128,
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    Some(Request {
        what: u(4)?,
        // Handles travel as 32 bits and are sign-extended.
        hwnd: u(N + 4)? as i32 as isize,
        uid: u(N + 8)?,
        flags: u(N + 12)?,
        callback: u(N + 16)?,
        hicon: u(N + 20)? as i32 as isize,
        tip: s(N + 24, 128),
        state: u(N + 280).unwrap_or(0),
        mask: u(N + 284).unwrap_or(0),
        info: s(N + 288, 256),
        version: u(N + 800).unwrap_or(0),
        title: s(N + 804, 64),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

/// Last icon under the pointer. The owner can ask for its screen rectangle even before a click.
struct Clicked {
    hwnd: isize,
    uid: u32,
    guid: u128,
    place: RECT,
}
static CLICKED: Mutex<Option<Clicked>> = Mutex::new(None);

/// A program asks where its icon is (`Shell_NotifyIconGetRect`), often to put a menu there. It asks
/// twice, for the corner and for the size. Explorer would name a place on its hidden taskbar.
/// Only the icon clicked last is known. Questions about others still go to Explorer.
fn whereabouts(b: &[u8], clicked: &Clicked) -> Option<isize> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if u(0)? != 0x3475_3423 {
        return None;
    }
    let guid = u128::from_le_bytes(b.get(24..40)?.try_into().unwrap());
    let same = if guid != 0 { guid == clicked.guid } else { (u(16)? as i32 as isize, u(20)?) == (clicked.hwnd, clicked.uid) };
    let (x, y) = match u(4)? {
        1 => (clicked.place.left, clicked.place.top),
        2 => (clicked.place.right - clicked.place.left, clicked.place.bottom - clicked.place.top),
        _ => return None,
    };
    same.then_some(((y as i16 as i32) << 16 | x as u16 as i32) as isize)
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;

/// Apply a request. Returns whether the list changed, or `None` if there was no such icon.
fn apply(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>, removed: impl FnOnce(Icon)) -> Option<bool> {
    let by_guid = r.flags & NIF_GUID.0 != 0 && r.guid != 0;
    let guid = if by_guid { r.guid } else { 0 };
    let at = list.iter().position(|i| i.matches(guid, r.hwnd, r.uid));
    match r.what {
        DELETE => at.map(|i| {
            removed(list.remove(i));
            true
        }),
        SETVERSION => at.map(|i| {
            list[i].version = r.version;
            false
        }),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                let exe = owner_path(r.hwnd);
                let pin_key = pin_key(r, by_guid, exe.as_deref());
                list.push(Icon { hwnd: r.hwnd, uid: r.uid, guid, pin_key, exe, ..Default::default() });
                list.len() - 1
            });
            let before = list[i].clone();
            let o = &mut list[i];
            // A program that names its icon by GUID may leave its window out of later requests.
            // Keep the one we know, or the icon is taken for dead and removed.
            if r.hwnd != 0 {
                if r.hwnd != o.hwnd || (at.is_some() && r.what == ADD) {
                    o.exe = owner_path(r.hwnd);
                }
                (o.hwnd, o.uid) = (r.hwnd, r.uid);
            }
            if r.flags & NIF_MESSAGE.0 != 0 {
                o.callback = r.callback;
            }
            if r.flags & NIF_TIP.0 != 0 {
                o.tip = r.tip.clone();
            }
            if r.flags & NIF_ICON.0 != 0 {
                if r.hicon == 0 {
                    o.dim = o.image.is_some();
                } else if let Some(p) = image(r.hicon) {
                    o.dim = o.image.is_some() && p.bgra.chunks_exact(4).all(|v| v[3] == 0);
                    if !o.dim && o.image.as_deref() != Some(&p) {
                        o.image = Some(p.into());
                    }
                }
            }
            if r.flags & NIF_STATE.0 != 0 && r.mask & NIS_HIDDEN.0 != 0 {
                o.hidden = r.state & NIS_HIDDEN.0 != 0;
            }
            Some(before != list[i] || at.is_none())
        }
        _ => Some(false),
    }
}

/// On TaskbarCreated some programs (e.g. Proton VPN) delete their icon before adding it
/// again. The delete can come to us and the add go to Explorer's new window.
#[derive(Default)]
struct Restart {
    bar: isize,
    wait: u8,
    removed: Vec<Removed>,
}
struct Removed {
    guid: u128,
    hwnd: isize,
    uid: u32,
    pid: u32,
}
impl Restart {
    fn remember(&mut self, i: &Icon, owner: impl Fn(isize) -> u32) {
        // A delete can precede the first tick of a restart. Ignore ordinary deletes
        // while the taskbar from the last tick is still alive.
        if !i.available() || (self.wait == 0 && owner(self.bar) != 0) {
            return;
        }
        let pid = owner(i.hwnd);
        if pid != 0 && pid != std::process::id() {
            self.removed.push(Removed { guid: i.guid, hwnd: i.hwnd, uid: i.uid, pid });
        }
    }

    /// Once the new taskbar has settled, ask only owners whose icons never came back.
    fn tick(&mut self, bar: isize, in_front: bool, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        if bar != self.bar {
            self.bar = bar;
            self.wait = 2;
            return vec![];
        }
        if self.wait == 0 {
            self.removed.clear();
            return vec![];
        }
        self.wait -= 1;
        if self.wait > 0 {
            return vec![];
        }
        let mut ask = vec![];
        for r in self.removed.drain(..) {
            if bar == 0 || !in_front || icons.iter().any(|i| i.matches(r.guid, r.hwnd, r.uid)) {
                continue;
            }
            if !ask.contains(&r.hwnd) && pid(r.hwnd) == r.pid {
                ask.push(r.hwnd);
            }
        }
        ask
    }
}

struct Host {
    icons: Vec<Icon>,
    post: Post<Event>,
    restart: Restart,
}
thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn explorer() -> Option<HWND> {
    crate::taskbar::explorer_bars().into_iter().next()
}
/// Explorer sends this to whichever window is called `Shell_TrayWnd` while it starts its taskbar.
/// Forwarded with `SendMessage`, Explorer runs the startup inside our synchronous send and
/// aborts; posted, Explorer handles it in its own loop, as it expects.
const START_TASKBAR: u32 = 0x574;
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer() else { return LRESULT(0) };
    if m == START_TASKBAR {
        let _ = unsafe { PostMessageW(Some(h), m, w, l) };
        return LRESULT(0);
    }
    let mut out = 0usize;
    unsafe {
        SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out));
    }
    LRESULT(out as isize)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarDataV2 {
    size: u32,
    hwnd: u32,
    callback: u32,
    edge: u32,
    rect: RECT,
    param: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarMsg {
    data: AppBarDataV2,
    message: u32,
    _pad0: u32,
    shared: i64,
    source_pid: u32,
    _pad1: u32,
}

type FarProc = unsafe extern "system" fn() -> isize;
type ShAllocSharedFn = unsafe extern "system" fn(*const c_void, u32, u32) -> *mut c_void;
type ShLockSharedFn = unsafe extern "system" fn(*mut c_void, u32) -> *mut c_void;
type ShUnlockSharedFn = unsafe extern "system" fn(*mut c_void) -> BOOL;
type ShFreeSharedFn = unsafe extern "system" fn(*mut c_void, u32) -> BOOL;

struct ShShared {
    alloc: ShAllocSharedFn,
    lock: ShLockSharedFn,
    unlock: ShUnlockSharedFn,
    free: ShFreeSharedFn,
}

fn sh_shared() -> Option<&'static ShShared> {
    static API: OnceLock<Option<ShShared>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("shlwapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let alloc = std::mem::transmute::<FarProc, ShAllocSharedFn>(GetProcAddress(m, s!("SHAllocShared"))?);
        let lock = std::mem::transmute::<FarProc, ShLockSharedFn>(GetProcAddress(m, s!("SHLockShared"))?);
        let unlock = std::mem::transmute::<FarProc, ShUnlockSharedFn>(GetProcAddress(m, s!("SHUnlockShared"))?);
        let free = std::mem::transmute::<FarProc, ShFreeSharedFn>(GetProcAddress(m, s!("SHFreeShared"))?);
        Some(ShShared { alloc, lock, unlock, free })
    })
    .as_ref()
}

fn appbar_needs_remarshal(cb_data: u32, msg: &AppBarMsg) -> bool {
    cb_data as usize == size_of::<AppBarMsg>() && msg.data.size as usize == size_of::<AppBarDataV2>() && msg.shared != 0 && msg.source_pid != 0
}

/// `SHAppBarMessage` allocates its shared `APPBARDATA` block for whichever process owns the
/// topmost `Shell_TrayWnd` (us). Re-allocate it for Explorer's process before forwarding so
/// in-process, elevated, and third-party AppBar calls (`ABM_QUERYPOS`, `ABM_SETPOS`, etc.) all
/// succeed and receive Explorer's updated rectangle back.
unsafe fn forward_appbar(w: WPARAM, c: &COPYDATASTRUCT) -> LRESULT {
    let raw = || forward(WM_COPYDATA, w, LPARAM(c as *const _ as isize));
    if c.lpData.is_null() || c.cbData as usize != size_of::<AppBarMsg>() {
        return raw();
    }
    let mut msg = unsafe { std::ptr::read_unaligned(c.lpData as *const AppBarMsg) };
    if !appbar_needs_remarshal(c.cbData, &msg) {
        return raw();
    }
    let (Some(eh), Some(sh)) = (explorer(), sh_shared()) else {
        return raw();
    };
    let mut explorer_pid = 0u32;
    unsafe { GetWindowThreadProcessId(eh, Some(&mut explorer_pid)) };
    if explorer_pid == 0 {
        return raw();
    }
    let old = unsafe { (sh.lock)(msg.shared as *mut c_void, msg.source_pid) };
    if old.is_null() {
        return raw();
    }
    let new_h = unsafe { (sh.alloc)(old, size_of::<AppBarDataV2>() as u32, explorer_pid) };
    if new_h.is_null() {
        unsafe {
            let _ = (sh.unlock)(old);
        }
        return raw();
    }
    msg.shared = new_h as isize as i64;
    msg.source_pid = explorer_pid;
    let fwd = COPYDATASTRUCT { dwData: c.dwData, cbData: size_of::<AppBarMsg>() as u32, lpData: &mut msg as *mut _ as *mut c_void };
    let mut out = 0usize;
    let sent = unsafe { SendMessageTimeoutW(eh, WM_COPYDATA, w, LPARAM(&fwd as *const _ as isize), SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out)) };
    if sent.0 != 0 {
        let back = unsafe { (sh.lock)(new_h, explorer_pid) };
        if !back.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(back as *const u8, old as *mut u8, size_of::<AppBarDataV2>());
                let _ = (sh.unlock)(back);
            }
        }
    }
    unsafe {
        let _ = (sh.free)(new_h, explorer_pid);
        let _ = (sh.unlock)(old);
    }
    LRESULT(out as isize)
}

/// Programs look on the first taskbar for the window that keeps the list of tasks. Without it `ITaskbarList` refuses to
/// work at all, which some programs do not survive. Explorer still has one, and a new one whenever it starts again.
unsafe fn lend_tasks(h: HWND) -> isize {
    const NAME: PCWSTR = w!("TaskbandHWND");
    unsafe {
        let bar = explorer();
        let real = bar.map(|e| GetPropW(e, NAME)).unwrap_or_default();
        if real != GetPropW(h, NAME) {
            let _ = if real.is_invalid() { RemovePropW(h, NAME).map(|_| ()) } else { SetPropW(h, NAME, Some(real)) };
        }
        bar.map_or(0, id)
    }
}

const RAISE: usize = 1;

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 3 && !c.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                    if let Some(at) = CLICKED.lock().unwrap().as_ref().and_then(|i| whereabouts(bytes, i)) {
                        return LRESULT(at);
                    }
                }
                let through = if c.dwData == 0 { forward_appbar(w, c) } else { forward(m, w, l) };
                if c.dwData != 1 || c.lpData.is_null() {
                    return through;
                }
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                let Some(r) = parse(bytes) else { return through };
                let mut ok = through;
                let mut events = vec![];
                HOST.with_borrow_mut(|host| {
                    let Some(host) = host else { return };
                    match apply(&mut host.icons, &r, |i| image::from_hicon(HICON(i as _)), |i| host.restart.remember(&i, window_pid)) {
                        Some(changed) => {
                            ok = LRESULT(1);
                            if changed {
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                        }
                        None => ok = LRESULT(0),
                    }
                    if r.what <= MODIFY && r.flags & NIF_INFO.0 != 0 && !r.info.is_empty() {
                        events.push((host.post.clone(), Event::Balloon { hwnd: r.hwnd, title: r.title.clone(), body: r.info.clone() }));
                    }
                });
                for (p, e) in events {
                    p(e);
                }
                ok
            }
            WM_TIMER => {
                let bar = lend_tasks(h);
                // Explorer raises its own window now and then; whoever is in front gets the icons.
                let mut first = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                if first.is_some_and(|f| f != h) {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    first = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                }
                let mut ask = vec![];
                let dead = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.icons.len();
                    host.icons.retain(|i| IsWindow(Some(hwnd(i.hwnd))).as_bool());
                    ask = host.restart.tick(bar, first == Some(h), &host.icons, window_pid);
                    (n != host.icons.len()).then(|| (host.post.clone(), host.icons.clone()))
                });
                if let Some((p, i)) = dead {
                    p(Event::Icons(i));
                }
                for owner in ask {
                    let _ = PostMessageW(Some(hwnd(owner)), RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = RemovePropW(h, w!("TaskbandHWND"));
                PostQuitMessage(0);
                LRESULT(0)
            }
            // Everything else that programs ask of the taskbar goes to the real one.
            _ if m >= WM_USER => forward(m, w, l),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Start collecting icons. Programs are asked to send theirs again.
pub fn start(post: Post<Event>) {
    if WINDOW.load(Relaxed) != 0 {
        return;
    }
    crate::util::thread("tray", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&wc);
        HOST.set(Some(Host { icons: vec![], post, restart: Restart::default() }));
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        // Programs look for the notification area inside.
        let _ = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None);
        // Programs running as administrator are allowed to talk to us, and so are the ones below.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        let bar = lend_tasks(h);
        HOST.with_borrow_mut(|host| {
            if let Some(host) = host {
                host.restart.bar = bar;
            }
        });
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        WINDOW.store(id(h), Relaxed);
        SetTimer(Some(h), RAISE, 2000, None);
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        WINDOW.store(0, Relaxed);
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(hi.into()));
    });
}
pub fn stop() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Left,
    /// The second click; the first was already sent.
    Double,
    Right,
    Middle,
}

fn remember(i: &Icon, place: RECT) {
    *CLICKED.lock().unwrap() = Some(Clicked { hwnd: i.hwnd, uid: i.uid, guid: i.guid, place });
}

fn params(i: &Icon, msg: u32, x: i32, y: i32) -> (WPARAM, LPARAM) {
    if i.version >= 4 {
        (WPARAM(((y as u16 as usize) << 16) | x as u16 as usize), LPARAM(((i.uid << 16) | msg) as isize))
    } else {
        (WPARAM(i.uid as usize), LPARAM(msg as isize))
    }
}

fn notify(i: &Icon, msg: u32, x: i32, y: i32) {
    let (w, l) = params(i, msg, x, y);
    unsafe {
        let _ = SendNotifyMessageW(hwnd(i.hwnd), i.callback, w, l);
    }
}

/// A hover is independent of the icon image: flashing must not restart it.
/// Unlike a click this never grants foreground activation to the owner.
pub struct Hover {
    icon: Icon,
    pid: u32,
    place: RECT,
    at: (i32, i32),
    opened: bool,
    preview: Option<isize>,
}

impl Hover {
    pub fn enter(i: &Icon, at: (i32, i32), place: RECT) -> Option<Self> {
        if !(WM_USER..=0xffff).contains(&i.callback) {
            return None;
        }
        let pid = owner_pid(i);
        if pid == 0 {
            return None;
        }
        remember(i, place);
        notify(i, WM_MOUSEMOVE, at.0, at.1);
        Some(Self { icon: i.clone(), pid, place, at, opened: false, preview: None })
    }

    pub fn matches(&self, i: &Icon) -> bool {
        let old = &self.icon;
        (old.hwnd, old.uid, old.guid, old.callback, old.version) == (i.hwnd, i.uid, i.guid, i.callback, i.version)
    }

    pub fn moved(&mut self, at: (i32, i32)) {
        if self.at != at {
            self.at = at;
            notify(&self.icon, WM_MOUSEMOVE, at.0, at.1);
        }
    }

    pub fn open(&mut self) {
        if !self.opened && self.icon.version >= 4 && owner_pid(&self.icon) == self.pid {
            self.opened = true;
            notify(&self.icon, NIN_POPUPOPEN, self.at.0, self.at.1);
        }
    }

    /// The client places this popup at Explorer's taskbar edge even inside
    /// the expanded tray. Only move its own unread popup during a matching hover.
    pub fn align_wecom(&mut self, window: isize) -> bool {
        use windows::Win32::Graphics::Gdi::*;
        let h = hwnd(window);
        if !self.icon.exe.as_deref().is_some_and(|p| p.rsplit(['\\', '/']).next().is_some_and(|s| s.eq_ignore_ascii_case("WXWork.exe")))
            || crate::wins::pid(h) != self.pid
            || crate::wins::class(h) != "WeWorkNewTipsWindow"
            || owner_pid(&self.icon) != self.pid
        {
            return false;
        }
        unsafe {
            let mut popup = RECT::default();
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !IsWindowVisible(h).as_bool() || GetWindowRect(h, &mut popup).is_err() || !GetMonitorInfoW(MonitorFromRect(&self.place, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
                return false;
            }
            let Some((x, y)) = preview_position(self.place, popup, info.rcWork) else { return false };
            self.preview = Some(window);
            if (popup.left, popup.top) == (x, y) {
                return true;
            }
            SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_ok()
        }
    }

    pub fn check_position(&mut self) {
        if let Some(h) = self.preview {
            self.align_wecom(h);
        }
    }

    fn entering_preview(&self) -> bool {
        let Some(window) = self.preview else { return false };
        let h = hwnd(window);
        let mut r = RECT::default();
        let (x, y) = crate::util::cursor();
        unsafe { crate::wins::pid(h) == self.pid && IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) }
    }

    /// Check only on tooltip delivery. A nearby popup from the same program
    /// should not be obscured by our label. Never inspect its text or controls.
    pub fn popup_visible(&self) -> bool {
        struct Query {
            pid: u32,
            place: RECT,
            found: bool,
        }
        unsafe extern "system" fn check(h: HWND, data: LPARAM) -> BOOL {
            unsafe {
                let q = &mut *(data.0 as *mut Query);
                if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || crate::wins::pid(h) != q.pid {
                    return true.into();
                }
                let style = GetWindowLongW(h, GWL_STYLE) as u32;
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                if style & WS_POPUP.0 == 0 && ex & WS_EX_TOOLWINDOW.0 == 0 {
                    return true.into();
                }
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_ok() && nearby(q.place, r) {
                    q.found = true;
                    return false.into();
                }
                true.into()
            }
        }
        let mut query = Query { pid: self.pid, place: self.place, found: false };
        unsafe {
            let _ = EnumWindows(Some(check), LPARAM(&mut query as *mut _ as isize));
        }
        query.found
    }
}

fn preview_position(icon: RECT, popup: RECT, work: RECT) -> Option<(i32, i32)> {
    let (w, h) = (popup.right - popup.left, popup.bottom - popup.top);
    if w <= 0 || h <= 0 || w > work.right - work.left || h > work.bottom - work.top {
        return None;
    }
    let x = (icon.left + (icon.right - icon.left - w) / 2).clamp(work.left, work.right - w);
    let above = icon.top - h;
    let below = icon.bottom;
    let y = if above >= work.top {
        above
    } else if below + h <= work.bottom {
        below
    } else if icon.top - work.top >= work.bottom - icon.bottom {
        work.top
    } else {
        work.bottom - h
    };
    Some((x, y.clamp(work.top, work.bottom - h)))
}

fn nearby(i: RECT, r: RECT) -> bool {
    let margin = (i.bottom - i.top).max(24) * 2;
    r.right > r.left && r.bottom > r.top && r.left < i.right + margin && r.right > i.left - margin && r.top < i.bottom + margin && r.bottom > i.top - margin
}

impl Drop for Hover {
    fn drop(&mut self) {
        // Hand the pointer directly to the native conversation list.
        // A synthetic leave here could dismiss it before the user can click.
        if owner_pid(&self.icon) != self.pid || self.entering_preview() {
            return;
        }
        if self.opened {
            notify(&self.icon, NIN_POPUPCLOSE, self.at.0, self.at.1);
        }
        if self.icon.version < 4 {
            const WM_MOUSELEAVE: u32 = 0x02a3;
            notify(&self.icon, WM_MOUSELEAVE, self.at.0, self.at.1);
        }
    }
}

/// Tell the icon's owner it was clicked at a point on screen.
pub fn click(i: &Icon, c: Click, x: i32, y: i32, place: RECT) {
    unsafe {
        if i.callback == 0 || !IsWindow(Some(hwnd(i.hwnd))).as_bool() {
            return;
        }
        remember(i, place);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let send = |msg| notify(i, msg, x, y);
        send(WM_MOUSEMOVE);
        match c {
            Click::Left => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(NIN_SELECT);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            Click::Right => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Middle => {
                send(WM_MBUTTONDOWN);
                send(WM_MBUTTONUP);
            }
        }
    }
}
fn window_pid(w: isize) -> u32 {
    crate::wins::pid(hwnd(w))
}
pub fn owner_pid(i: &Icon) -> u32 {
    window_pid(i.hwnd)
}
pub fn double_click_time() -> std::time::Duration {
    std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(what: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8 + 4, 0xFFFF_FF00);
        put(8 + 8, uid);
        put(8 + 12, flags);
        put(8 + 16, 1234);
        for (i, u) in tip.encode_utf16().enumerate() {
            b[8 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }
    #[test]
    #[ignore = "requires WXWORK_HWND and CLOUD_HWND to identify the running clients"]
    fn live_icon_owners_without_tips() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let apps = crate::apps::installed();
        let mut icons = vec![];
        for (var, stem, guid) in [("WXWORK_HWND", "wxwork", 1), ("CLOUD_HWND", "cloudmusic", 0)] {
            let mut req = parse(&wire(ADD, 7, NIF_GUID.0, "")).unwrap();
            req.hwnd = std::env::var(var).unwrap().parse().unwrap();
            req.guid = guid;
            assert_eq!(apply(&mut icons, &req, |_| None, drop), Some(true));
            let icon = icons.last().unwrap();
            assert!(icon.tip.is_empty());
            let exe = icon.exe.clone().unwrap();
            assert!(crate::util::file_stem(&exe).eq_ignore_ascii_case(stem));
            let app = apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe) || a.id.eq_ignore_ascii_case(&exe)).unwrap();
            assert!(!app.name.trim().is_empty());
            eprintln!("{stem} => {}", app.name);
            if guid != 0 {
                req.hwnd = 0;
            }
            req.what = MODIFY;
            req.flags |= NIF_TIP.0;
            req.tip = "Online".into();
            assert_eq!(apply(&mut icons, &req, |_| None, drop), Some(true));
            assert!(std::sync::Arc::ptr_eq(&exe, icons.last().unwrap().exe.as_ref().unwrap()));
        }
    }

    #[test]
    fn life_of_an_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None, drop);
        assert_eq!(go(&mut l, wire(MODIFY, 7, 5, "x")), None, "changing an unknown icon fails");
        assert_eq!(go(&mut l, wire(ADD, 7, 5, "Zażółć")), Some(true));
        assert_eq!((l[0].tip.as_str(), l[0].hwnd, l[0].callback), ("Zażółć", -256, 1234));
        assert_eq!(go(&mut l, wire(MODIFY, 7, 4, "Zażółć")), Some(false), "same tip, nothing to redraw");
        assert_eq!(go(&mut l, wire(DELETE, 7, 0, "")), Some(true));
        assert!(l.is_empty());
    }
    /// As Proton VPN does it: the window comes with the icon and is left out afterwards.
    #[test]
    fn an_icon_named_by_guid_keeps_its_window() {
        let named = |what: u32, window: u32, state: u32| {
            let mut b = wire(what, 0, NIF_GUID.0 | NIF_STATE.0, "");
            let mut put = |at: usize, v: u32| b[8 + at..][..4].copy_from_slice(&v.to_le_bytes());
            put(4, window);
            put(280, state);
            put(284, NIS_HIDDEN.0);
            put(936, 0x5048_7227);
            b
        };
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None, drop);
        assert_eq!(go(&mut l, named(ADD, 67296, NIS_HIDDEN.0)), Some(true));
        let key = l[0].pin_key.clone();
        assert_eq!(go(&mut l, named(MODIFY, 0, 0)), Some(true), "it comes out of hiding");
        assert_eq!((l.len(), l[0].hwnd, l[0].hidden), (1, 67296, false));
        go(&mut l, named(DELETE, 67296, 0));
        go(&mut l, named(ADD, 72951, 0));
        assert_eq!(l[0].pin_key, key);
    }
    #[test]
    fn ask_once_for_an_icon_that_went_to_explorer() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let owner = |h| if h == 42 { 7 } else { 0 };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into()), ..Default::default() };
        let mut list = vec![icon.clone()];
        let mut delete = parse(&wire(DELETE, 0, NIF_GUID.0, "")).unwrap();
        delete.hwnd = 0;
        delete.guid = 123;
        // The old bar is gone, but we haven't had a timer tick yet.
        assert_eq!(apply(&mut list, &delete, |_| None, |i| restart.remember(&i, owner)), Some(true));
        assert!(list.is_empty());
        assert_eq!(restart.removed.len(), 1);
        assert!(restart.tick(0, true, &list, owner).is_empty());
        assert!(restart.tick(0, true, &list, owner).is_empty());
        assert!(restart.tick(11, false, &list, owner).is_empty());
        restart.remember(&Icon { guid: 456, ..icon }, owner);
        assert!(restart.tick(12, false, &list, owner).is_empty());
        assert!(restart.tick(12, true, &list, owner).is_empty());
        assert_eq!(restart.tick(12, true, &list, owner), [42], "one message even for two icons");
        assert!(restart.tick(12, true, &list, owner).is_empty());
    }
    #[test]
    fn skip_normal_deletes_returned_icons_and_reused_windows() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into()), ..Default::default() };
        restart.remember(&icon, |_| 7);
        assert!(restart.removed.is_empty(), "old taskbar still alive");
        let owner = |h| if h == 10 { 0 } else { 7 };
        restart.remember(&icon, owner);
        restart.remember(&Icon { hwnd: 43, guid: 0, ..icon.clone() }, owner);
        assert_eq!(restart.removed.len(), 2);
        let list = [Icon { hwnd: 44, ..icon }];
        for _ in 0..3 {
            assert!(restart.tick(11, true, &list, |h| if h == 43 { 8 } else { 7 }).is_empty());
        }
        assert!(restart.removed.is_empty());
    }
    #[test]
    fn tray_hover_notifies_a_real_window_without_clicks() {
        const CALLBACK: u32 = WM_APP + 44;
        thread_local! {
            static EVENTS: RefCell<Vec<(usize,isize)>> = const { RefCell::new(Vec::new()) };
        }
        unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if msg == CALLBACK {
                EVENTS.with_borrow_mut(|v| v.push((w.0, l.0)));
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(h, msg, w, l) }
        }
        let drain = || EVENTS.with_borrow_mut(std::mem::take);
        unsafe {
            let hi = GetModuleHandleW(None).unwrap();
            let name = w!("SmoothTestTrayHoverReceiver");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, ..Default::default() };
            assert_ne!(RegisterClassW(&wc), 0);
            let h = CreateWindowExW(Default::default(), name, None, WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None).unwrap();
            let place = RECT { left: -100, top: 70, right: -60, bottom: 110 };
            let mut icon = Icon { hwnd: id(h), uid: 9, callback: CALLBACK, ..Default::default() };
            {
                let mut hover = Hover::enter(&icon, (-90, 80), place).unwrap();
                hover.moved((-90, 80));
                hover.open();
                assert_eq!(drain(), [(9, WM_MOUSEMOVE as isize)]);
            }
            assert_eq!(drain(), [(9, 0x02a3)]);
            icon.version = 4;
            let pack = |msg: u32| ((9 << 16) | msg) as isize;
            let point = |x: i16| (80usize << 16) | x as u16 as usize;
            {
                let mut hover = Hover::enter(&icon, (-90, 80), place).unwrap();
                hover.moved((-80, 80));
                hover.open();
                icon.tip = "updated".into();
                icon.image = Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into());
                assert!(hover.matches(&icon));
                icon.uid += 1;
                assert!(!hover.matches(&icon));
                hover.open();
                assert_eq!(drain(), [(point(-90), pack(WM_MOUSEMOVE)), (point(-80), pack(WM_MOUSEMOVE)), (point(-80), pack(NIN_POPUPOPEN))]);
            }
            assert_eq!(drain(), [(point(-80), pack(NIN_POPUPCLOSE))]);
            // A quick pass across the icon never opens or closes a popup.
            icon.uid = 9;
            drop(Hover::enter(&icon, (-90, 80), place));
            assert_eq!(drain(), [(point(-90), pack(WM_MOUSEMOVE))]);
            icon.callback = 0;
            assert!(Hover::enter(&icon, (-90, 80), place).is_none());
            assert!(drain().is_empty());
            DestroyWindow(h).unwrap();
            UnregisterClassW(name, Some(hi.into())).unwrap();
        }
    }

    #[test]
    fn unread_popup_is_flush_with_hover_target() {
        let work = RECT { left: 1920, top: -126, right: 4480, bottom: 1314 };
        let popup = RECT { left: 3386, top: 1156, right: 3606, bottom: 1265 };
        let icon = RECT { left: 3497, top: 1052, right: 3535, bottom: 1090 };
        assert_eq!(preview_position(icon, popup, work), Some((3406, 943)));
        let corner = RECT { left: 1922, top: -120, right: 1960, bottom: -82 };
        assert_eq!(preview_position(corner, popup, work), Some((1920, -82)));
        let left = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        let scaled = RECT { left: -78, top: 830, right: -2, bottom: 906 };
        assert_eq!(preview_position(scaled, popup, left), Some((-220, 721)));
        assert_eq!(preview_position(icon, RECT::default(), work), None);
    }

    #[test]
    fn empty_icon_frames_blink_without_moving_other_icons() {
        let mut list = vec![];
        let mut req = parse(&wire(ADD, 7, NIF_ICON.0, "")).unwrap();
        let image = |handle| match handle {
            1 => Some(Pixels { w: 1, h: 1, bgra: vec![50, 70, 90, 255] }),
            2 => Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }),
            _ => None,
        };
        req.hicon = 1;
        assert_eq!(apply(&mut list, &req, image, drop), Some(true));
        let original = list[0].clone();
        req.what = MODIFY;
        for blank in [0, 2] {
            req.hicon = blank;
            assert_eq!(apply(&mut list, &req, image, drop), Some(true));
            assert!(list[0].available() && list[0].dim);
            assert_eq!(original.image, list[0].image);
            assert_eq!(apply(&mut list, &req, image, drop), Some(false));
            req.hicon = 1;
            assert_eq!(apply(&mut list, &req, image, drop), Some(true));
            assert_eq!(list.as_slice(), std::slice::from_ref(&original));
        }
        req.hicon = 3;
        assert_eq!(apply(&mut list, &req, image, drop), Some(false));
        assert!(!list[0].dim);
    }

    #[test]
    fn popup_must_be_near_the_icon() {
        let place = RECT { left: -100, top: 70, right: -60, bottom: 110 };
        assert!(nearby(place, RECT { left: -300, top: -200, right: -50, bottom: 60 }));
        assert!(!nearby(place, RECT { left: 100, top: 70, right: 200, bottom: 210 }));
        assert!(!nearby(place, RECT::default()));
    }

    #[test]
    fn a_program_learns_where_its_icon_was_clicked() {
        let ask = |what: u32, window: u32, uid: u32, guid: u128| {
            let mut b: Vec<u8> = [0x3475_3423, what, 40, 0, window, uid].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
            b.extend(guid.to_le_bytes());
            b
        };
        // On a screen to the left of the main one.
        let mut i = Clicked { hwnd: -256, uid: 7, guid: 0, place: RECT { left: -300, top: 1030, right: -268, bottom: 1062 } };
        let pair = |v: Option<isize>| v.map(|v| (v as i16, (v >> 16) as i16));
        assert_eq!(pair(whereabouts(&ask(1, 0xFFFF_FF00, 7, 0), &i)), Some((-300, 1030)));
        assert_eq!(pair(whereabouts(&ask(2, 0xFFFF_FF00, 7, 0), &i)), Some((32, 32)), "the size and not the other corner");
        assert_eq!(whereabouts(&ask(1, 0xFFFF_FF00, 8, 0), &i), None, "another icon");
        assert_eq!(whereabouts(&ask(1, 0, 0, 5), &i), None);
        i.guid = 5;
        assert_eq!(pair(whereabouts(&ask(1, 0, 0, 5), &i)), Some((-300, 1030)));
        assert_eq!(whereabouts(&ask(1, 0, 0, 5)[..30], &i), None);
        assert_eq!(whereabouts(&[], &i), None);
    }
    #[test]
    fn rubbish_is_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[1; 40]), None);
        assert!(parse(&wire(ADD, 1, 0, "a")[..40]).is_some_and(|r| r.tip.is_empty()));
    }
    #[test]
    fn appbar_wire_layout_matches_windows() {
        assert_eq!(size_of::<AppBarDataV2>(), 40);
        assert_eq!(size_of::<AppBarMsg>(), 64);
        assert_eq!(std::mem::offset_of!(AppBarDataV2, rect), 16);
        assert_eq!(std::mem::offset_of!(AppBarMsg, message), 40);
        assert_eq!(std::mem::offset_of!(AppBarMsg, shared), 48);
        assert_eq!(std::mem::offset_of!(AppBarMsg, source_pid), 56);
        let mut msg =
            AppBarMsg { data: AppBarDataV2 { size: 40, hwnd: 1, callback: 0, edge: 3, rect: RECT::default(), param: 0 }, message: ABM_SETPOS, _pad0: 0, shared: 0x1234, source_pid: 42, _pad1: 0 };
        assert!(appbar_needs_remarshal(64, &msg));
        assert!(!appbar_needs_remarshal(32, &msg));
        msg.shared = 0;
        assert!(!appbar_needs_remarshal(64, &msg));
        msg.shared = 0x1234;
        msg.data.size = 48;
        assert!(!appbar_needs_remarshal(64, &msg));
    }
}
