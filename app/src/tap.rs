//! The app's side of the Windows 11 helper: loads it into Explorer once (XAML diagnostics),
//! then writes the look of each taskbar into the memory block the helper shares.

use crate::platform::wide;
use crate::tap_protocol::*;
use std::ffi::c_void;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS};
use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

type InitializeXamlDiagnosticsEx = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, GUID, *const u16) -> i32;

pub struct Client {
    map: HANDLE,
    view: *mut TapShared,
    event: HANDLE,
    last_heartbeat: u32,
    heartbeat_seen: Instant,
    last_try: Option<Instant>,
    last_sent: Option<Vec<TapEntry>>,
    last_send_time: Instant,
    /// The helper copy for this build, and its block's name.
    helper: Option<(PathBuf, String)>,
    pub note: String,
}

unsafe impl Send for Client {}

impl Client {
    pub fn new() -> Self {
        Client {
            map: std::ptr::null_mut(),
            view: std::ptr::null_mut(),
            event: std::ptr::null_mut(),
            last_heartbeat: 0,
            heartbeat_seen: Instant::now(),
            last_try: None,
            last_sent: None,
            last_send_time: Instant::now(),
            helper: None,
            note: String::new(),
        }
    }

    fn helper(&mut self) -> Result<(PathBuf, String), String> {
        if self.helper.is_none() {
            self.helper = Some(Self::helper_copy()?);
        }
        Ok(self.helper.clone().unwrap())
    }

    pub fn connected(&self) -> bool {
        !self.view.is_null()
    }

    fn open(&mut self) -> bool {
        let Ok((_, mapping)) = self.helper() else {
            return false;
        };
        let name = wide(&mapping);
        let ev = wide(&event_name(&mapping));
        unsafe {
            let map = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, name.as_ptr());
            if map.is_null() {
                return false;
            }
            let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, std::mem::size_of::<TapShared>()).Value as *mut TapShared;
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, ev.as_ptr());
            if view.is_null() || event.is_null() || (*view).magic != MAGIC || (*view).version != VERSION {
                if !view.is_null() {
                    UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: view as *mut c_void });
                }
                if !event.is_null() {
                    CloseHandle(event);
                }
                CloseHandle(map);
                return false;
            }
            self.map = map;
            self.view = view;
            self.event = event;
            self.last_heartbeat = (*view).heartbeat;
            self.heartbeat_seen = Instant::now();
            self.last_sent = None;
        }
        true
    }

    fn close(&mut self) {
        unsafe {
            if !self.view.is_null() {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view as *mut c_void });
            }
            if !self.event.is_null() {
                CloseHandle(self.event);
            }
            if !self.map.is_null() {
                CloseHandle(self.map);
            }
        }
        self.view = std::ptr::null_mut();
        self.event = std::ptr::null_mut();
        self.map = std::ptr::null_mut();
    }

    /// A copy of the helper that Explorer may keep loaded while the app is rebuilt.
    pub fn helper_copy() -> Result<(PathBuf, String), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let src = exe.with_file_name("pnt_tap.dll");
        let meta = std::fs::metadata(&src).map_err(|_| format!("pièce Windows 11 introuvable ({})", src.display()))?;
        let stamp = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        let dir = crate::config::home_dir().join("tap");
        let _ = std::fs::create_dir_all(&dir);
        let tag = format!("{}-{}", meta.len(), stamp);
        let dst = dir.join(format!("pnt_tap-{tag}.dll"));
        if !dst.exists() {
            std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
        }
        Ok((dst, mapping_name(&tag)))
    }

    fn inject(&mut self, explorer_pid: u32) -> Result<(), String> {
        let (dll, mapping) = self.helper()?;
        let dll_w = wide(&dll.display().to_string());
        let init_w = wide(&mapping);
        unsafe {
            let lib = wide("Windows.UI.Xaml.dll");
            let m = LoadLibraryW(lib.as_ptr());
            if m.is_null() {
                return Err("Windows.UI.Xaml.dll absent".into());
            }
            let f = GetProcAddress(m, b"InitializeXamlDiagnosticsEx\0".as_ptr()).ok_or("InitializeXamlDiagnosticsEx absent")?;
            let init: InitializeXamlDiagnosticsEx = std::mem::transmute(f);
            let clsid = GUID::from_u128(TAP_CLSID);
            let mut last = 0i32;
            for n in 1..=20 {
                let ep = wide(&format!("VisualDiagConnection{n}"));
                last = init(ep.as_ptr(), explorer_pid, std::ptr::null(), dll_w.as_ptr(), clsid, init_w.as_ptr());
                if last >= 0 {
                    return Ok(());
                }
            }
            Err(format!("Windows a refusé (0x{:08X})", last as u32))
        }
    }

    /// Connected to a living helper, loading it into Explorer if needed (at most every 10 s).
    pub fn ensure(&mut self, explorer_pid: u32) -> bool {
        if self.connected() {
            let hb = unsafe { (*self.view).heartbeat };
            if hb != self.last_heartbeat {
                self.last_heartbeat = hb;
                self.heartbeat_seen = Instant::now();
            } else if self.heartbeat_seen.elapsed() > Duration::from_secs(4) {
                // Explorer restarted: this block belongs to the old one.
                self.close();
            }
            if self.connected() {
                return true;
            }
        }
        if self.open() {
            self.note.clear();
            return true;
        }
        if explorer_pid == 0 || self.last_try.map(|t| t.elapsed() < Duration::from_secs(10)).unwrap_or(false) {
            return false;
        }
        self.last_try = Some(Instant::now());
        match self.inject(explorer_pid) {
            Ok(()) => {
                for _ in 0..30 {
                    std::thread::sleep(Duration::from_millis(100));
                    if self.open() {
                        self.note.clear();
                        return true;
                    }
                }
                self.note = "La pièce Windows 11 ne répond pas.".into();
                false
            }
            Err(e) => {
                self.note = e;
                false
            }
        }
    }

    /// Writes the wanted looks (only when they change, and once a second to keep the link).
    pub fn send(&mut self, entries: &[TapEntry]) {
        if !self.connected() {
            return;
        }
        if self.last_sent.as_deref() == Some(entries) && self.last_send_time.elapsed() < Duration::from_secs(1) {
            return;
        }
        unsafe {
            let sh = &mut *self.view;
            sh.owner_pid = std::process::id();
            let k = entries.len().min(MAX);
            sh.entries[..k].copy_from_slice(&entries[..k]);
            sh.entry_count = k as u32;
            sh.seq = sh.seq.wrapping_add(1);
            SetEvent(self.event);
        }
        self.last_sent = Some(entries.to_vec());
        self.last_send_time = Instant::now();
    }

    /// The taskbars the helper found inside Explorer.
    pub fn bars(&self) -> Vec<isize> {
        if !self.connected() {
            return Vec::new();
        }
        unsafe {
            let sh = &*self.view;
            sh.bars[..(sh.bar_count as usize).min(MAX)].iter().map(|&b| b as isize).collect()
        }
    }

    /// Back to Windows' own look, right now (pause and exit).
    pub fn restore(&mut self) {
        if self.connected() {
            self.last_sent = None;
            self.send(&[]);
        }
    }
}

/// The Start menu runs sandboxed (an app container): it may only load the helper if every app
/// package is allowed to read it.
fn allow_app_packages(dir: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let d = dir.display().to_string();
    for sid in ["*S-1-15-2-1:(OI)(CI)(RX)", "*S-1-15-2-2:(OI)(CI)(RX)"] {
        let _ = std::process::Command::new("icacls.exe").args([d.as_str(), "/grant", sid, "/T", "/Q"]).creation_flags(0x0800_0000).status();
    }
}

/// Loads the helper into the Start menu's own process (pid) with the wanted look as its data.
/// Blocks until Windows answers: call it from its own thread, while Start is open.
pub fn paint_start_menu(pid: u32, data: &str, already_loaded: Option<PathBuf>) -> Result<(), String> {
    let dll = match already_loaded {
        Some(p) => p,
        None => Client::helper_copy()?.0,
    };
    if let Some(dir) = dll.parent() {
        allow_app_packages(dir);
    }
    let dll_w = wide(&dll.display().to_string());
    let data_w = wide(data);
    unsafe {
        let lib = wide("Windows.UI.Xaml.dll");
        let m = LoadLibraryW(lib.as_ptr());
        if m.is_null() {
            return Err("Windows.UI.Xaml.dll absent".into());
        }
        let f = GetProcAddress(m, b"InitializeXamlDiagnosticsEx\0".as_ptr()).ok_or("InitializeXamlDiagnosticsEx absent")?;
        let init: InitializeXamlDiagnosticsEx = std::mem::transmute(f);
        let clsid = GUID::from_u128(TAP_CLSID);
        let mut last = 0i32;
        for n in 1..=40 {
            let ep = wide(&format!("VisualDiagConnection{n}"));
            last = init(ep.as_ptr(), pid, std::ptr::null(), dll_w.as_ptr(), clsid, data_w.as_ptr());
            if last >= 0 {
                return Ok(());
            }
        }
        Err(format!("le menu Démarrer a refusé (0x{:08X})", last as u32))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}
