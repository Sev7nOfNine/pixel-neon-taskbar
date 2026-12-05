//! The worker: watches what's on each screen, picks the situation for each taskbar in the
//! original's order, and repaints the taskbar. Rules and numbers: MECHANICS.md.

use crate::config::{Accent, Appearance, Settings, StateKind};
use crate::platform::{from_wide, wide};
use crate::tap_protocol::TapEntry;

/// The blur strength is the setting's radius divided by this (float at 0x1400a2800).
pub const BLUR_DIVISOR: f32 = 3.0;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// How a taskbar is drawn: the classic one (Windows 10) takes the accent policy on its window;
/// the XAML one (Windows 11) paints its own background inside Explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskbarKind {
    Classic,
    Xaml,
}

#[derive(Clone, Debug)]
pub struct TaskbarStatus {
    pub label: String,
    pub kind: TaskbarKind,
    pub state: StateKind,
    pub accent: Accent,
    /// Windows 11 only: the helper inside Explorer found this taskbar.
    pub linked: bool,
}

pub struct Shared {
    pub settings: Settings,
    pub paused: bool,
    pub running: bool,
    pub status: Vec<TaskbarStatus>,
    pub foreground: String,
    pub tap_note: String,
}

static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
static QUIT: AtomicBool = AtomicBool::new(false);
static PEEK: AtomicBool = AtomicBool::new(false);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub fn init(settings: Settings) {
    let _ = SHARED.set(Mutex::new(Shared { settings, paused: false, running: false, status: Vec::new(), foreground: String::new(), tap_note: String::new() }));
}

pub fn shared() -> MutexGuard<'static, Shared> {
    SHARED.get().expect("worker::init first").lock().unwrap_or_else(|e| e.into_inner())
}

pub fn start() {
    QUIT.store(false, Ordering::SeqCst);
    shared().running = true;
    let h = std::thread::Builder::new().name("taskbar-worker".into()).spawn(run).ok();
    *THREAD.lock().unwrap() = h;
}

/// Stops the worker; it puts every taskbar back to normal before it ends.
pub fn shutdown() {
    QUIT.store(true, Ordering::SeqCst);
    if let Some(h) = THREAD.lock().unwrap().take() {
        let _ = h.join();
    }
}

// ---------------------------------------------------------------- hooks

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_SYSTEM_PEEKSTART: u32 = 0x0021;
const EVENT_SYSTEM_PEEKEND: u32 = 0x0022;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
const WM_DWMCOMPOSITIONCHANGED: u32 = 0x031E;

unsafe extern "system" fn peek_proc(_h: HWINEVENTHOOK, event: u32, _w: HWND, _o: i32, _c: i32, _t: u32, _ms: u32) {
    PEEK.store(event == EVENT_SYSTEM_PEEKSTART, Ordering::SeqCst);
}

/// Set when something that can change the taskbar happened (a top-level window shown, hidden,
/// focused, minimized...). Windows sends these events for every tooltip, caret and Chrome tab too:
/// only whole top-level windows count, or the loop would rescan hundreds of times a second
/// (14 % CPU, Mel, 04/12/2026).
static WAKE: AtomicBool = AtomicBool::new(true);

unsafe extern "system" fn wake_proc(_h: HWINEVENTHOOK, _e: u32, w: HWND, obj: i32, child: i32, _t: u32, _ms: u32) {
    if obj == 0 && child == 0 && !w.is_null() && GetAncestor(w, GA_ROOT) == w {
        WAKE.store(true, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------- reading windows

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The title as Windows keeps it, without asking the window: asking our own window from this
/// thread while the window's thread waits for us would freeze both.
fn title_of(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { InternalGetWindowText(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    pid
}

fn exe_of_pid(pid: u32) -> String {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(p);
        if !ok {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit('\\').next().unwrap_or("").to_string()
    }
}

fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    let hr = unsafe { DwmGetWindowAttribute(h, 14, &mut v as *mut u32 as *mut c_void, 4) };
    hr == 0 && v != 0
}

fn monitor_of(h: HWND) -> isize {
    unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) as isize }
}

unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
    let v = &mut *(l as *mut Vec<isize>);
    v.push(h as isize);
    1
}

fn top_windows() -> Vec<isize> {
    let mut v: Vec<isize> = Vec::with_capacity(256);
    unsafe { EnumWindows(Some(collect), &mut v as *mut Vec<isize> as LPARAM) };
    // While Start is open, Windows 11 leaves the Start menu (and the main taskbar) out of that
    // list; looking them up by class still finds them.
    for cls in ["Windows.UI.Core.CoreWindow", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let c = wide(cls);
        let mut prev: HWND = std::ptr::null_mut();
        loop {
            let h = unsafe { FindWindowExW(std::ptr::null_mut(), prev, c.as_ptr(), std::ptr::null()) };
            if h.is_null() {
                break;
            }
            if !v.contains(&(h as isize)) {
                v.push(h as isize);
            }
            prev = h;
        }
    }
    v
}

pub struct Taskbar {
    pub hwnd: isize,
    pub monitor: isize,
    pub kind: TaskbarKind,
    pub primary: bool,
}

fn find_taskbars(all: &[isize]) -> Vec<Taskbar> {
    let bridge = wide("Windows.UI.Composition.DesktopWindowContentBridge");
    // While Start is open, Windows 11 takes the main taskbar out of the window list: it's also
    // looked for by its class name, which still finds it.
    let mut candidates: Vec<isize> = all.to_vec();
    unsafe {
        for cls in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            let c = wide(cls);
            let mut prev: HWND = std::ptr::null_mut();
            loop {
                let h = FindWindowExW(std::ptr::null_mut(), prev, c.as_ptr(), std::ptr::null());
                if h.is_null() {
                    break;
                }
                if !candidates.contains(&(h as isize)) {
                    candidates.push(h as isize);
                }
                prev = h;
            }
        }
    }
    let mut out = Vec::new();
    for &w in &candidates {
        let cls = class_of(w as HWND);
        let primary = cls == "Shell_TrayWnd";
        if !primary && cls != "Shell_SecondaryTrayWnd" {
            continue;
        }
        let xaml = unsafe { !FindWindowExW(w as HWND, std::ptr::null_mut(), bridge.as_ptr(), std::ptr::null()).is_null() };
        out.push(Taskbar { hwnd: w, monitor: monitor_of(w as HWND), kind: if xaml { TaskbarKind::Xaml } else { TaskbarKind::Classic }, primary });
    }
    out.sort_by_key(|t| !t.primary);
    out
}

/// What's on the screens right now.
#[derive(Default)]
struct Snapshot {
    fg: isize,
    fg_monitor: isize,
    maximized: HashMap<isize, Vec<Win>>,
    visible: HashMap<isize, Vec<Win>>,
    start_monitor: Option<isize>,
    /// The Start menu's own process, while it's open.
    start_pid: u32,
    search_monitor: Option<isize>,
    task_view: bool,
    battery_saver: bool,
    peek: bool,
}

#[derive(Clone)]
struct Win {
    hwnd: isize,
    class: String,
    title: String,
    exe: String,
}

const SHELL_CLASSES: [&str; 8] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "NotifyIconOverflowWindow",
];

fn battery_saver_on() -> bool {
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    unsafe { GetSystemPowerStatus(&mut s) != 0 && s.SystemStatusFlag == 1 }
}

fn scan(settings: &Settings, all: &[isize], exes: &mut HashMap<u32, String>) -> Snapshot {
    let mut snap = Snapshot { peek: PEEK.load(Ordering::SeqCst), battery_saver: battery_saver_on(), ..Default::default() };
    let fg = unsafe { GetForegroundWindow() };
    snap.fg = fg as isize;
    snap.fg_monitor = if fg.is_null() { 0 } else { monitor_of(fg) };
    if !fg.is_null() {
        let cls = class_of(fg);
        snap.task_view = (cls == "XamlExplorerHostIslandWindow" && !cloaked(fg)) || cls == "MultitaskingViewFrame";
    }
    for &w in all {
        let h = w as HWND;
        unsafe {
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                continue;
            }
        }
        if cloaked(h) {
            continue;
        }
        let class = class_of(h);
        let pid = pid_of(h);
        let exe = exes.entry(pid).or_insert_with(|| exe_of_pid(pid)).clone();
        if class == "Windows.UI.Core.CoreWindow" {
            let e = exe.to_ascii_lowercase();
            if e == "startmenuexperiencehost.exe" {
                snap.start_monitor = Some(monitor_of(h));
                snap.start_pid = pid;
            } else if e == "searchhost.exe" || e == "searchapp.exe" || e == "searchui.exe" {
                snap.search_monitor = Some(monitor_of(h));
            }
            continue;
        }
        if SHELL_CLASSES.contains(&class.as_str()) {
            continue;
        }
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        if ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_APPWINDOW == 0 {
            continue;
        }
        let title = title_of(h);
        if title.is_empty() {
            continue;
        }
        let mut r = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(h, &mut r) };
        if r.right - r.left <= 0 || r.bottom - r.top <= 0 {
            continue;
        }
        if settings.ignored_windows.matches(&class, &title, &exe) {
            continue;
        }
        let mon = monitor_of(h);
        let win = Win { hwnd: w, class, title, exe };
        if unsafe { IsZoomed(h) } != 0 {
            snap.maximized.entry(mon).or_default().push(win.clone());
        }
        snap.visible.entry(mon).or_default().push(win);
    }
    snap
}

/// Looks for a rule: first on the active window of this screen, then (for its "inactive" look)
/// on the other windows there.
fn rule_look(rules: &crate::config::Rules, wins: &[Win], fg: isize) -> Option<Appearance> {
    if rules.is_empty() {
        return None;
    }
    if let Some(w) = wins.iter().find(|w| w.hwnd == fg) {
        if let Some(r) = rules.find(&w.class, &w.title, &w.exe) {
            return Some(r.look.clone());
        }
    }
    for w in wins.iter().filter(|w| w.hwnd != fg) {
        if let Some(r) = rules.find(&w.class, &w.title, &w.exe) {
            if let Some(i) = &r.inactive {
                return Some(i.clone());
            }
        }
    }
    None
}

/// The original's order (TaskbarAttributeWorker, 0x140046060).
fn choose(s: &Settings, snap: &Snapshot, mon: isize) -> (StateKind, Appearance) {
    if s.battery_saver_appearance.enabled && snap.battery_saver {
        return (StateKind::Battery, s.battery_saver_appearance.look.clone());
    }
    if s.task_view_opened_appearance.enabled && snap.task_view {
        return (StateKind::TaskView, s.task_view_opened_appearance.look.clone());
    }
    if snap.peek {
        return (StateKind::Desktop, s.desktop_appearance.clone());
    }
    let start_here = snap.start_monitor == Some(mon);
    if s.start_opened_appearance.enabled && start_here {
        return (StateKind::Start, s.start_opened_appearance.look.clone());
    }
    if s.search_opened_appearance.enabled && !start_here && snap.search_monitor == Some(mon) {
        return (StateKind::Search, s.search_opened_appearance.look.clone());
    }
    let fg = if snap.fg_monitor == mon { snap.fg } else { 0 };
    if s.maximized_window_appearance.enabled {
        if let Some(wins) = snap.maximized.get(&mon).filter(|v| !v.is_empty()) {
            let look = rule_look(&s.maximized_window_appearance.rules, wins, fg).unwrap_or_else(|| s.maximized_window_appearance.look.clone());
            return (StateKind::Maximized, look);
        }
    }
    if s.visible_window_appearance.enabled {
        if let Some(wins) = snap.visible.get(&mon).filter(|v| !v.is_empty()) {
            let look = rule_look(&s.visible_window_appearance.rules, wins, fg).unwrap_or_else(|| s.visible_window_appearance.look.clone());
            return (StateKind::Visible, look);
        }
    }
    (StateKind::Desktop, s.desktop_appearance.clone())
}

// ---------------------------------------------------------------- painting the taskbar

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

fn set_wca() -> Option<SetWca> {
    static F: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *F.get_or_init(|| unsafe {
        let lib = wide("user32.dll");
        let m = LoadLibraryW(lib.as_ptr());
        if m.is_null() {
            return None;
        }
        GetProcAddress(m, b"SetWindowCompositionAttribute\0".as_ptr()).map(|f| f as usize)
    });
    addr.map(|a| unsafe { std::mem::transmute::<usize, SetWca>(a) })
}

/// 0xAABBGGRR, the order the accent policy reads.
fn abgr(c: &[u8; 4]) -> u32 {
    c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16 | (c[3] as u32) << 24
}

/// SetAttribute, classic path (0x140046a40): attribute 0x13, 16 bytes, flags 2 (0 for acrylic),
/// and an acrylic colour never fully transparent.
fn paint_classic(hwnd: isize, look: &Appearance) {
    let h = hwnd as HWND;
    if look.accent == Accent::Normal {
        unsafe { SendMessageW(h, WM_DWMCOMPOSITIONCHANGED, 1, 0) };
        return;
    }
    let mut color = look.color;
    if look.accent == Accent::Acrylic && color[3] == 0 {
        color[3] = 1;
    }
    let mut policy = AccentPolicy {
        state: look.accent.code(),
        flags: if look.accent == Accent::Acrylic { 0 } else { 2 },
        color: abgr(&color),
        animation: 0,
    };
    let mut data = CompositionData { attribute: 0x13, data: &mut policy as *mut AccentPolicy as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
    if let Some(f) = set_wca() {
        unsafe { f(h, &mut data) };
    }
}

fn restore_classic(hwnd: isize) {
    let mut policy = AccentPolicy { state: 0, flags: 0, color: 0, animation: 0 };
    let mut data = CompositionData { attribute: 0x13, data: &mut policy as *mut AccentPolicy as *mut c_void, size: 16 };
    if let Some(f) = set_wca() {
        unsafe { f(hwnd as HWND, &mut data) };
    }
    unsafe { SendMessageW(hwnd as HWND, WM_DWMCOMPOSITIONCHANGED, 1, 0) };
}

/// The "show desktop" sliver at the right end: made see-through with a layered alpha of 0.
fn show_peek_button(taskbar: isize, show: bool) {
    let notify = wide("TrayNotifyWnd");
    let peek = wide("TrayShowDesktopButtonWClass");
    unsafe {
        let tray = FindWindowExW(taskbar as HWND, std::ptr::null_mut(), notify.as_ptr(), std::ptr::null());
        if tray.is_null() {
            return;
        }
        let b = FindWindowExW(tray, std::ptr::null_mut(), peek.as_ptr(), std::ptr::null());
        if b.is_null() {
            return;
        }
        let ex = GetWindowLongPtrW(b, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED as isize == 0 {
            SetWindowLongPtrW(b, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        }
        SetLayeredWindowAttributes(b, 0, if show { 255 } else { 0 }, LWA_ALPHA);
    }
}

#[derive(Clone, PartialEq)]
struct Applied {
    look: Appearance,
}

fn restore_all(applied: &HashMap<isize, Applied>) {
    for (&h, _) in applied {
        if unsafe { IsWindow(h as HWND) } != 0 {
            restore_classic(h);
            show_peek_button(h, true);
        }
    }
}

fn run() {
    let hooks: Vec<HWINEVENTHOOK> = unsafe {
        vec![
            SetWinEventHook(EVENT_SYSTEM_PEEKSTART, EVENT_SYSTEM_PEEKEND, std::ptr::null_mut(), Some(peek_proc), 0, 0, 0),
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, std::ptr::null_mut(), Some(wake_proc), 0, 0, 0),
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND + 0x13, EVENT_SYSTEM_MINIMIZEEND, std::ptr::null_mut(), Some(wake_proc), 0, 0, 0),
            SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW + 1, std::ptr::null_mut(), Some(wake_proc), 0, 0, 0),
            SetWinEventHook(EVENT_OBJECT_UNCLOAKED - 1, EVENT_OBJECT_UNCLOAKED, std::ptr::null_mut(), Some(wake_proc), 0, 0, 0),
        ]
    };
    let mut applied: HashMap<isize, Applied> = HashMap::new();
    let mut tap = crate::tap::Client::new();
    let mut last_force = Instant::now();
    let mut exes: HashMap<u32, String> = HashMap::new();
    let mut known_xaml: std::collections::HashSet<isize> = std::collections::HashSet::new();
    let mut last_seen: Vec<(isize, TaskbarKind)> = Vec::new();
    let mut last_states: Vec<(isize, StateKind, Accent)> = Vec::new();
    let mut last_exe_flush = Instant::now();
    let mut last_work = Instant::now() - Duration::from_secs(1);

    loop {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if QUIT.load(Ordering::SeqCst) {
            break;
        }
        // Work only when a real window changed, at most every 50 ms (bursts are gathered),
        // and otherwise five times a second to catch what sends no event.
        let since = last_work.elapsed();
        let woken = WAKE.load(Ordering::SeqCst);
        if !(woken && since >= Duration::from_millis(50)) && since < Duration::from_millis(200) {
            let left = if woken { Duration::from_millis(50) - since } else { Duration::from_millis(200) - since };
            unsafe {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, left.as_millis().max(1) as u32, QS_ALLINPUT);
            }
            continue;
        }
        WAKE.store(false, Ordering::SeqCst);
        last_work = Instant::now();
        if last_exe_flush.elapsed() > Duration::from_secs(30) {
            exes.clear();
            last_exe_flush = Instant::now();
        }
        let (settings, paused) = {
            let s = shared();
            (s.settings.clone(), s.paused)
        };
        let all = top_windows();
        let mut taskbars = find_taskbars(&all);
        // Opening Start hides the XAML bridge window for a moment: a taskbar seen as Windows 11
        // once stays one, or the look would drop back to Windows' own while Start is open.
        for tb in taskbars.iter_mut() {
            if tb.kind == TaskbarKind::Xaml {
                known_xaml.insert(tb.hwnd);
            } else if known_xaml.contains(&tb.hwnd) {
                tb.kind = TaskbarKind::Xaml;
            }
        }
        known_xaml.retain(|h| taskbars.iter().any(|t| t.hwnd == *h));
        let seen: Vec<(isize, TaskbarKind)> = taskbars.iter().map(|t| (t.hwnd, t.kind)).collect();
        if seen != last_seen {
            debug_log(&format!("taskbars {seen:x?}"));
            last_seen = seen;
        }
        let mut status = Vec::new();
        let any_xaml = taskbars.iter().any(|t| t.kind == TaskbarKind::Xaml);
        let explorer_pid = taskbars.first().map(|t| pid_of(t.hwnd as HWND)).unwrap_or(0);
        if paused {
            restore_all(&applied);
            applied.clear();
            tap.restore();
        } else {
            let linked_ok = any_xaml && tap.ensure(explorer_pid);
            let found = tap.bars();
            let mut entries: Vec<TapEntry> = Vec::new();
            let snap = scan(&settings, &all, &mut exes);
            // Explorer puts its own look back from time to time; the classic look is re-applied every second.
            let force = last_force.elapsed() > Duration::from_secs(1);
            if force {
                last_force = Instant::now();
            }
            let mut second = 1;
            for tb in &taskbars {
                let (state, look) = choose(&settings, &snap, tb.monitor);
                if tb.kind == TaskbarKind::Xaml {
                    // Windows 11: the helper inside Explorer paints it (SetTaskbarBrush/Blur, 0x140046a40).
                    entries.push(TapEntry {
                        taskbar: tb.hwnd as u64,
                        accent: look.accent.code(),
                        color: look.color,
                        blur: look.blur_radius / BLUR_DIVISOR,
                        show_line: look.show_line as u32,
                    });
                } else {
                    let now = Applied { look: look.clone() };
                    let changed = applied.get(&tb.hwnd) != Some(&now);
                    if changed || (force && look.accent != Accent::Normal) {
                        paint_classic(tb.hwnd, &look);
                        show_peek_button(tb.hwnd, look.show_peek);
                        applied.insert(tb.hwnd, now);
                    }
                }
                let linked = tb.kind == TaskbarKind::Xaml && linked_ok && found.contains(&tb.hwnd);
                let label = if tb.primary {
                    "Écran principal".to_string()
                } else {
                    second += 1;
                    format!("Écran {second}")
                };
                status.push(TaskbarStatus { label, kind: tb.kind, state, accent: look.accent, linked });
            }
            applied.retain(|h, _| taskbars.iter().any(|t| t.hwnd == *h));
            if linked_ok {
                tap.send(&entries);
            }
            start_menu_look(&settings, snap.start_pid);
            let states: Vec<(isize, StateKind, Accent)> = taskbars.iter().zip(status.iter()).map(|(t, s)| (t.hwnd, s.state, s.accent)).collect();
            if states != last_states {
                debug_log(&format!("states {states:x?} fg_class {:?}", class_of(snap_fg(&all))));
                last_states = states;
            }
        }
        let fg = unsafe { GetForegroundWindow() };
        let fg_title = if fg.is_null() { String::new() } else { title_of(fg) };
        {
            let mut s = shared();
            s.status = status;
            s.tap_note = tap.note.clone();
            s.foreground = fg_title;
        }
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 200, QS_ALLINPUT);
        }
    }
    restore_all(&applied);
    tap.restore();
    for h in hooks {
        if !h.is_null() {
            unsafe { UnhookWinEvent(h) };
        }
    }
    shared().running = false;
}

// ---------------------------------------------------------------- the Start menu's own colour

static START_BUSY: AtomicBool = AtomicBool::new(false);
/// (Start menu process, look) last sent, and when the last try was.
static START_SENT: Mutex<Option<(u32, String)>> = Mutex::new(None);
static START_TRY: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// While Start is open (its process is awake then), loads the helper into it with the wanted
/// look whenever that look changed. Runs on its own thread: Windows may take a moment.
fn start_menu_look(s: &Settings, pid: u32) {
    static LAST_PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if LAST_PID.swap(pid, Ordering::SeqCst) != pid {
        debug_log(&format!("start menu process seen: {pid}"));
    }
    if pid == 0 || START_BUSY.load(Ordering::SeqCst) {
        return;
    }
    let sm = &s.pixel_neon.start_menu;
    let accent = if sm.enabled { sm.look.accent.code() } else { 0 };
    let data = format!("startmenu:{}:{}", accent, crate::config::color_hex(&sm.look.color));
    let sent = START_SENT.lock().unwrap().clone();
    if sent.as_ref() == Some(&(pid, data.clone())) {
        return;
    }
    // Switched off: only undo a colour if our helper is in this Start process (an earlier run
    // may have painted it).
    if !sm.enabled && sent.as_ref().map(|(p, _)| *p != pid).unwrap_or(true) && !helper_loaded_in(pid) {
        return;
    }
    if let Some((t, d)) = START_TRY.lock().unwrap().as_ref() {
        if *d == data && t.elapsed() < Duration::from_secs(5) {
            return;
        }
    }
    *START_TRY.lock().unwrap() = Some((Instant::now(), data.clone()));
    debug_log(&format!("start menu open (pid {pid}): sending {data}"));
    START_BUSY.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let r = crate::tap::paint_start_menu(pid, &data, loaded_helper_path(pid));
        debug_log(&format!("start menu {data} pid {pid}: {r:?}"));
        match r {
            Ok(()) => *START_SENT.lock().unwrap() = Some((pid, data)),
            Err(e) => shared().tap_note = e,
        }
        START_BUSY.store(false, Ordering::SeqCst);
    });
}

/// Is one of our helper copies (pnt_tap-*.dll) loaded in that process?
fn helper_loaded_in(pid: u32) -> bool {
    loaded_helper_path(pid).is_some()
}

/// The path of the helper copy already loaded in that process, if any. The Start menu must keep
/// using that one: a second copy would take the first one's colour for the menu's own.
fn loaded_helper_path(pid: u32) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return None;
        }
        let mut me: MODULEENTRY32W = std::mem::zeroed();
        me.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        let mut found = None;
        let mut ok = Module32FirstW(snap, &mut me) != 0;
        while ok {
            if from_wide(&me.szModule).to_ascii_lowercase().starts_with("pnt_tap") {
                found = Some(std::path::PathBuf::from(from_wide(&me.szExePath)));
                break;
            }
            ok = Module32NextW(snap, &mut me) != 0;
        }
        CloseHandle(snap);
        found
    }
}

fn snap_fg(_all: &[isize]) -> HWND {
    unsafe { GetForegroundWindow() }
}

/// A short log of what the worker decides (app.log beside the settings, kept under 256 KB).
pub fn debug_log(line: &str) {
    use std::io::Write;
    let path = crate::config::home_dir().join("app.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let _ = writeln!(f, "{t} {line}");
    }
}

/// For the preview: what the window title of something looks like as text.
#[allow(dead_code)]
pub fn wide_to_string(buf: &[u16]) -> String {
    from_wide(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn order_follows_the_original() {
        let mut s = Settings::default();
        s.visible_window_appearance.enabled = true;
        s.start_opened_appearance.enabled = true;
        s.battery_saver_appearance.enabled = true;
        s.task_view_opened_appearance.enabled = true;
        let w = Win { hwnd: 7, class: "Notepad".into(), title: "x".into(), exe: "notepad.exe".into() };
        let mut snap = Snapshot::default();
        assert_eq!(choose(&s, &snap, 1).0, StateKind::Desktop);
        snap.visible.insert(1, vec![w.clone()]);
        assert_eq!(choose(&s, &snap, 1).0, StateKind::Visible);
        snap.maximized.insert(1, vec![w]);
        assert_eq!(choose(&s, &snap, 1).0, StateKind::Maximized);
        snap.start_monitor = Some(1);
        assert_eq!(choose(&s, &snap, 1).0, StateKind::Start);
        assert_eq!(choose(&s, &snap, 2).0, StateKind::Desktop);
        snap.peek = true;
        assert_eq!(choose(&s, &snap, 1).0, StateKind::Desktop);
        snap.task_view = true;
        assert_eq!(choose(&s, &snap, 1).0, StateKind::TaskView);
        snap.battery_saver = true;
        assert_eq!(choose(&s, &snap, 1).0, StateKind::Battery);
    }

    #[test]
    fn abgr_order() {
        assert_eq!(abgr(&[0x11, 0x22, 0x33, 0x44]), 0x44332211);
    }
}
