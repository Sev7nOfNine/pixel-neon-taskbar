//! Small Windows helpers: one copy at a time, showing the window, the title bar colours,
//! starting with Windows, the file picker.

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WINDOW_TITLE: &str = "Pixel Neon Taskbar";

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// True for the first copy; the mutex stays held until the app ends.
pub fn first_instance() -> bool {
    let name = wide("Local\\PixelNeonTaskbar.Instance");
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

// ---------------------------------------------------------------- a clean quit from outside (installer)

const QUIT_EVENT: &str = "Local\\PixelNeonTaskbar.Quit";

/// Called by the running copy: blocks until another process asks it to quit.
pub fn wait_for_quit_request() {
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    let n = wide(QUIT_EVENT);
    unsafe {
        let h = CreateEventW(std::ptr::null(), 1, 0, n.as_ptr());
        if !h.is_null() {
            WaitForSingleObject(h, INFINITE);
        }
    }
}

/// `--quitter`: asks the running copy to put the taskbars back and quit, and waits up to 5 s.
pub fn request_quit() -> bool {
    use windows_sys::Win32::System::Threading::{OpenEventW, OpenMutexW, SetEvent, EVENT_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE};
    let n = wide(QUIT_EVENT);
    let m = wide("Local\\PixelNeonTaskbar.Instance");
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr());
        if h.is_null() {
            return true; // nothing running
        }
        SetEvent(h);
        for _ in 0..50 {
            let mx = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, m.as_ptr());
            if mx.is_null() {
                return true;
            }
            windows_sys::Win32::Foundation::CloseHandle(mx);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }
}

// ---------------------------------------------------------------- a second launch opens the window

const SHOW_EVENT: &str = "Local\\PixelNeonTaskbar.Show";

/// A second launch asks the running copy to open its window.
pub fn request_show() {
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let n = wide(SHOW_EVENT);
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr());
        if !h.is_null() {
            SetEvent(h);
        }
    }
}

/// The running copy: blocks until a second launch asks for the window (auto-reset, so once per ask).
pub fn wait_for_show_request() -> bool {
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    static H: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let h = *H.get_or_init(|| {
        let n = wide(SHOW_EVENT);
        unsafe { CreateEventW(std::ptr::null(), 0, 0, n.as_ptr()) as isize }
    });
    h != 0 && unsafe { WaitForSingleObject(h as _, INFINITE) } == 0
}

/// Wakes the main thread's message wait (while the window is closed).
pub fn wake_thread(tid: u32) {
    unsafe {
        PostThreadMessageW(tid, WM_NULL, 0, 0);
    }
}

pub fn current_thread_id() -> u32 {
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

/// While the window is closed: keeps the clock icon alive until `done()` says to open it.
pub fn pump_messages_until(done: impl Fn() -> bool) {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while !done() {
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn show_window(hwnd: isize, show: bool) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        if show {
            ShowWindow(h, SW_SHOW);
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        } else {
            ShowWindow(h, SW_HIDE);
        }
    }
}

/// Paints the Windows title bar and border in the theme, like Steady Frame does.
pub fn theme_title_bar(hwnd: isize, caption: u32, border: u32, text: u32) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    if hwnd == 0 {
        return;
    }
    let bgr = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
    unsafe {
        for (attr, c) in [(35u32, caption), (34u32, border), (36u32, text)] {
            let v = bgr(c);
            DwmSetWindowAttribute(hwnd as HWND, attr, &v as *const u32 as *const _, 4);
        }
    }
}

/// The Windows "Open" dialog, for a settings.json to import.
pub fn open_json_dialog(owner: isize) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut file = vec![0u16; 4096];
    let filter: Vec<u16> = "Réglages (*.json)\0*.json\0Tous les fichiers\0*.*\0\0".encode_utf16().collect();
    let title = wide("Importer des réglages TranslucentTB");
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as HWND;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    Some(std::path::PathBuf::from(from_wide(&file)))
}

fn reg_dword(key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let k = wide(key);
    let n = wide(name);
    let mut v: u32 = 0;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as *mut _, &mut size) };
    (r == 0).then_some(v)
}

/// The colour Windows itself gives the Start menu ("Normal"): the accent colour when
/// "show accent colour on Start and taskbar" is on, else the dark or light system grey.
pub fn windows_start_color() -> [u8; 3] {
    let perso = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    if reg_dword(perso, "ColorPrevalence") == Some(1) {
        if let Some(abgr) = reg_dword("Software\\Microsoft\\Windows\\DWM", "AccentColor") {
            return [abgr as u8, (abgr >> 8) as u8, (abgr >> 16) as u8];
        }
    }
    if reg_dword(perso, "SystemUsesLightTheme") == Some(1) {
        [238, 238, 238]
    } else {
        [32, 32, 36]
    }
}

/// The local hour and minute, for the clock in the preview.
pub fn local_time() -> (u16, u16) {
    let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st) };
    (st.wHour, st.wMinute)
}

// ---------------------------------------------------------------- start with Windows (like Steady Frame)

const TASK_NAME: &str = "Pixel Neon Taskbar";

fn run_hidden(exe: &str, args: &[&str]) -> i32 {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(exe)
        .args(args)
        .creation_flags(0x0800_0000)
        .status()
        .map(|s| s.code().unwrap_or(-1))
        .unwrap_or(-1)
}

pub fn autostart_on() -> bool {
    run_hidden("schtasks.exe", &["/Query", "/TN", TASK_NAME]) == 0
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Creates or removes the logon task that starts the app hidden near the clock (--tray).
/// Returns the state Windows really has afterwards (true = the task exists), for the checkbox.
pub fn set_autostart(on: bool) -> bool {
    if !on {
        run_hidden("schtasks.exe", &["/Delete", "/TN", TASK_NAME, "/F"]);
        return autostart_on();
    }
    let user = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
  <RegistrationInfo><Description>Pixel Neon Taskbar</Description></RegistrationInfo>\r\n\
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{u}</UserId><Delay>PT5S</Delay></LogonTrigger></Triggers>\r\n\
  <Principals><Principal id=\"Author\"><UserId>{u}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\r\n\
  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><AllowHardTerminate>false</AllowHardTerminate><Priority>4</Priority></Settings>\r\n\
  <Actions Context=\"Author\"><Exec><Command>{e}</Command><Arguments>--tray</Arguments></Exec></Actions>\r\n\
</Task>\r\n",
        u = xml_escape(&user),
        e = xml_escape(&exe)
    );
    let path = std::env::temp_dir().join("pixel-neon-taskbar-task.xml");
    let mut bytes: Vec<u8> = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    if std::fs::write(&path, bytes).is_err() {
        return false;
    }
    let p = path.display().to_string();
    run_hidden("schtasks.exe", &["/Create", "/TN", TASK_NAME, "/XML", &p, "/F"]);
    let _ = std::fs::remove_file(&path);
    autostart_on()
}

pub fn open_in_notepad(path: &std::path::Path) {
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}
