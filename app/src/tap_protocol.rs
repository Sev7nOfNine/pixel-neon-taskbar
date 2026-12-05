//! What the app and its helper inside Explorer share: one small block of memory and one event.
//! The helper creates both; the app writes the look of each taskbar and sets the event.
//! Both sides compile this same file, so the layout can't drift apart.

#![allow(dead_code)]

/// The block's name; each build of the helper gets its own (the app passes it to the helper as
/// its initialization data), so an older helper still loaded in Explorer never answers for a new one.
pub const MAPPING_NAME: &str = "Local\\PixelNeonTaskbar.Tap.v1";

pub fn mapping_name(stamp: &str) -> String {
    format!("{MAPPING_NAME}.{stamp}")
}

pub fn event_name(mapping: &str) -> String {
    format!("{mapping}.Apply")
}
pub const MAGIC: u32 = 0x544E_5050; // "PPNT"
pub const VERSION: u32 = 1;
pub const MAX: usize = 16;

/// The helper's class id, given to InitializeXamlDiagnosticsEx.
pub const TAP_CLSID: u128 = 0x7c2e9a4b_5d1f_4e8a_9b3c_6f0a1d2e8b47;

/// Accent numbers, the same as the accent policy (MECHANICS.md).
pub const ACCENT_NORMAL: u32 = 0;
pub const ACCENT_OPAQUE: u32 = 1;
pub const ACCENT_CLEAR: u32 = 2;
pub const ACCENT_BLUR: u32 = 3;
pub const ACCENT_ACRYLIC: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct TapEntry {
    /// The taskbar's top-level window (Shell_TrayWnd or Shell_SecondaryTrayWnd).
    pub taskbar: u64,
    pub accent: u32,
    /// Red, green, blue, alpha.
    pub color: [u8; 4],
    /// Strength of the blur (the setting's radius already divided by 3).
    pub blur: f32,
    pub show_line: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TapShared {
    pub magic: u32,
    pub version: u32,
    /// The app's process id: when it dies, the helper puts the taskbars back.
    pub owner_pid: u32,
    /// Raised by the app after each write.
    pub seq: u32,
    /// Raised by the helper about once a second.
    pub heartbeat: u32,
    /// The last seq the helper applied.
    pub done_seq: u32,
    /// Taskbars the helper found inside Explorer.
    pub bar_count: u32,
    pub entry_count: u32,
    pub bars: [u64; MAX],
    pub entries: [TapEntry; MAX],
}
