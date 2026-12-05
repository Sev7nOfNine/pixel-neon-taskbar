//! Steady Frame's seven palettes (the same as Pixel Neon Hotkeys), and the egui style built on them.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, Stroke};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub const BG: u32 = 0;
pub const PANEL: u32 = 1;
pub const PANEL_HI: u32 = 2;
pub const PANEL_ACT: u32 = 3;
pub const TITLE: u32 = 4;
pub const HEAD: u32 = 5;
pub const SECTION: u32 = 6;
pub const WARN: u32 = 7;
pub const TEXT: u32 = 8;
pub const DIM: u32 = 9;
pub const BORDER: u32 = 10;
pub const BORDER_LT: u32 = 11;
pub const GRAPH: u32 = 12;
pub const CAPTION: u32 = 13;
pub const FRAME: u32 = 14;

pub struct Theme {
    pub name: &'static str,
    pub col: [u32; 15],
    pub light: bool,
}

/// One theme only (Mel, 03/12/2026): a NEON taken from our pixel night wallpaper,
/// a softer violet night instead of near-black, the moon's pink and the saucer's cyan.
pub const THEMES: [Theme; 1] = [
    Theme { name: "NEON", col: [0x1E1840, 0x2A2156, 0x352A68, 0x46327A, 0xFF6EC7, 0x5CF2E0, 0x5CF2E0, 0xFFC46B, 0xF2EDFF, 0xB4A9D8, 0xB0509A, 0x3E3275, 0x120E2A, 0x1E1840, 0xFF6EC7], light: false },
];

pub static THEME: AtomicUsize = AtomicUsize::new(0);

pub fn theme() -> &'static Theme {
    &THEMES[THEME.load(Ordering::Relaxed).min(THEMES.len() - 1)]
}

pub fn set_by_name(name: &str) {
    if let Some(i) = THEMES.iter().position(|t| t.name.eq_ignore_ascii_case(name.trim())) {
        THEME.store(i, Ordering::SeqCst);
    }
}

pub fn rgb(role: u32) -> u32 {
    if role < 15 {
        theme().col[role as usize]
    } else {
        role
    }
}

pub fn c(role: u32) -> Color32 {
    let v = rgb(role);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn ca(role: u32, a: f32) -> Color32 {
    let v = rgb(role);
    Color32::from_rgba_unmultiplied((v >> 16) as u8, (v >> 8) as u8, v as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Our icon (the family tile of Steady Frame and the Decks, Mel, 03/12/2026), its 32 or 64 px image,
/// made one by one and sharpened by `fais_ico.py`. Returns RGBA of `size` x `size`.
pub fn neon_icon(size: u32) -> Vec<u8> {
    let bytes: &[u8] = if size <= 32 { include_bytes!("../assets/icon-32.png") } else { include_bytes!("../assets/icon-64.png") };
    let mut img = image::load_from_memory(bytes).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(size, size));
    if img.width() != size {
        img = image::imageops::resize(&img, size, size, image::imageops::FilterType::Lanczos3);
    }
    img.into_raw()
}

pub fn load_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "share_tech_mono".into(),
        Arc::new(FontData::from_static(include_bytes!("../assets/ShareTechMono-Regular.ttf"))),
    );
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.entry(fam).or_default().insert(0, "share_tech_mono".into());
    }
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut st = (*ctx.style()).clone();
    use egui::{FontId, TextStyle};
    st.text_styles = [
        (TextStyle::Heading, FontId::proportional(24.0)),
        (TextStyle::Body, FontId::proportional(15.0)),
        (TextStyle::Monospace, FontId::monospace(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
    ]
    .into();
    st.spacing.item_spacing = egui::vec2(8.0, 7.0);
    st.spacing.button_padding = egui::vec2(8.0, 5.0);
    st.spacing.window_margin = Margin::same(12);
    st.spacing.scroll.bar_width = 10.0;
    st.spacing.slider_width = 260.0;

    let light = theme().light;
    let v = &mut st.visuals;
    *v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.override_text_color = Some(c(TEXT));
    v.panel_fill = c(BG);
    v.window_fill = c(PANEL);
    v.extreme_bg_color = c(GRAPH);
    v.faint_bg_color = if light { ca(0x000000, 0.03) } else { ca(0xFFFFFF, 0.02) };
    v.code_bg_color = c(GRAPH);
    v.hyperlink_color = c(SECTION);
    v.warn_fg_color = c(WARN);
    v.error_fg_color = c(TITLE);
    // The selected line glows the moon's pink.
    v.selection.bg_fill = ca(TITLE, 0.32);
    v.selection.stroke = Stroke::new(1.0_f32, c(TEXT));
    v.window_stroke = Stroke::new(1.0_f32, c(BORDER));
    v.window_corner_radius = CornerRadius::same(3);
    v.menu_corner_radius = CornerRadius::same(3);
    v.text_cursor.stroke = Stroke::new(2.0_f32, c(TEXT));
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c(BG);
    w.noninteractive.weak_bg_fill = c(BG);
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, c(BORDER));
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, c(TEXT));
    for (wv, fill) in [(&mut w.inactive, PANEL_HI), (&mut w.hovered, PANEL_ACT), (&mut w.active, BORDER), (&mut w.open, PANEL_ACT)] {
        wv.bg_fill = c(fill);
        wv.weak_bg_fill = c(fill);
        wv.corner_radius = CornerRadius::same(2);
        wv.fg_stroke = Stroke::new(1.0_f32, c(TEXT));
    }
    w.inactive.bg_stroke = Stroke::new(1.0_f32, c(BORDER_LT));
    w.hovered.bg_stroke = Stroke::new(1.0_f32, c(SECTION));
    w.active.bg_stroke = Stroke::new(1.0_f32, c(SECTION));
    w.open.bg_stroke = Stroke::new(1.0_f32, c(BORDER));
    ctx.set_style(st);
}
