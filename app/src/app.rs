//! The window: Steady Frame's look, one page per situation, the rules, the ignored windows
//! and the general settings. The taskbar itself is painted by the worker.

use crate::config::{self, color_hex, parse_color, Accent, Appearance, RuleLook, Rules, Settings, StateKind};
use crate::platform;
use crate::theme::*;
use crate::worker::{self, TaskbarKind};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, StrokeKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    State(StateKind),
    StartMenu,
    Ignored,
    General,
}

static HWND: AtomicIsize = AtomicIsize::new(0);
static EXITING: AtomicBool = AtomicBool::new(false);

/// Like Steady Frame (Mel, 05/12/2026): minimize puts the app near the clock, the close button quits.
/// Minimize closes the eframe window for real (a hidden one spun a core) and sets TO_TRAY,
/// so main.rs keeps the icon instead of quitting.
pub static TO_TRAY: AtomicBool = AtomicBool::new(false);
pub static TRAY_ON: AtomicBool = AtomicBool::new(false);
static OLD_PROC: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn minimize_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if msg == WM_SYSCOMMAND && (wp & 0xFFF0) == SC_MINIMIZE as usize {
        TO_TRAY.store(true, Ordering::SeqCst);
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
        return 0;
    }
    let old: WNDPROC = std::mem::transmute(OLD_PROC.load(Ordering::SeqCst));
    CallWindowProcW(old, hwnd, msg, wp, lp)
}

fn hook_minimize(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_WNDPROC};
    if hwnd == 0 {
        return;
    }
    unsafe {
        let proc: unsafe extern "system" fn(_, u32, usize, isize) -> isize = minimize_proc;
        let old = SetWindowLongPtrW(hwnd as _, GWLP_WNDPROC, proc as usize as isize);
        OLD_PROC.store(old, Ordering::SeqCst);
    }
}

pub struct App {
    page: Page,
    shot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    applied_theme: usize,
    autostart: bool,
    saved: Settings,
    new_rule: [String; 3],
    new_ignored: [String; 3],
    hex_edit: Option<(String, String)>,
    note: Option<String>,
    wallpaper: Option<egui::TextureHandle>,
}

/// Our pixel neon night, built into the exe, for the previews.
fn load_wallpaper(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(include_bytes!("../assets/fond-nuit-neon.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture("fond-nuit-neon", ci, egui::TextureOptions::NEAREST))
}

fn block<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(c(PANEL))
        .stroke(Stroke::new(1.0_f32, c(BORDER)))
        .corner_radius(3)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).color(c(HEAD)));
            ui.add_space(2.0);
            add(ui)
        })
        .inner
}

fn led(ui: &mut egui::Ui, col: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    let p = rect.center();
    ui.painter().circle_filled(p, 6.5, col.gamma_multiply(0.2));
    ui.painter().circle_filled(p, 4.0, col);
}

fn dim(s: impl Into<String>) -> RichText {
    RichText::new(s).color(c(DIM))
}

fn rgba32(c: &[u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<PathBuf>) -> Self {
        load_fonts(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx);
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    HWND.store(w.hwnd.get(), Ordering::SeqCst);
                }
            }
        }
        platform::theme_title_bar(HWND.load(Ordering::SeqCst), rgb(CAPTION), rgb(FRAME), rgb(TEXT));
        let headless = shot.is_some();
        if !headless && TRAY_ON.load(Ordering::SeqCst) {
            hook_minimize(HWND.load(Ordering::SeqCst));
        }
        let settings = worker::shared().settings.clone();
        App {
            // For our captures: PNT_SHOT_PAGE=menu opens on the Start menu page.
            page: if std::env::var("PNT_SHOT_PAGE").as_deref() == Ok("menu") { Page::StartMenu } else { Page::State(StateKind::Desktop) },
            shot,
            frames: 0,
            shot_requested: false,
            applied_theme: THEME.load(Ordering::SeqCst),
            autostart: if headless { false } else { platform::autostart_on() },
            saved: settings,
            new_rule: Default::default(),
            new_ignored: Default::default(),
            hex_edit: None,
            note: None,
            wallpaper: load_wallpaper(&cc.egui_ctx),
        }
    }

    // ------------------------------------------------------------ the left column

    fn sidebar(&mut self, ctx: &egui::Context, s: &Settings) {
        let status = worker::shared().status.clone();
        egui::SidePanel::left("nav")
            .exact_width(250.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(c(PANEL)).inner_margin(Margin::same(14)).stroke(Stroke::new(1.0_f32, c(BORDER))))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PIXEL NEON").color(c(TITLE)).size(22.0));
                });
                ui.label(RichText::new("TASKBAR").color(c(SECTION)).size(22.0));
                ui.label(dim("La barre des tâches, à ta façon."));
                ui.add_space(10.0);
                ui.label(RichText::new("LA BARRE DES TÂCHES QUAND...").color(c(HEAD)).small());
                for k in StateKind::ALL {
                    let on = s.enabled(k);
                    let live = status.iter().any(|t| t.state == k);
                    let selected = self.page == Page::State(k);
                    ui.horizontal(|ui| {
                        led(ui, if live { c(TITLE) } else if on { c(SECTION) } else { ca(DIM, 0.35) });
                        let txt = RichText::new(k.label()).color(if on { c(TEXT) } else { c(DIM) });
                        if ui.add_sized([190.0, 24.0], egui::SelectableLabel::new(selected, txt)).clicked() {
                            self.page = Page::State(k);
                        }
                    });
                }
                ui.add_space(8.0);
                ui.label(RichText::new("PLUS").color(c(HEAD)).small());
                for (p, label) in [(Page::StartMenu, "Couleur du menu Démarrer"), (Page::Ignored, "Fenêtres ignorées"), (Page::General, "Réglages")] {
                    ui.horizontal(|ui| {
                        led(ui, ca(BORDER_LT, 1.0));
                        if ui.add_sized([190.0, 24.0], egui::SelectableLabel::new(self.page == p, label)).clicked() {
                            self.page = p;
                        }
                    });
                }
                ui.add_space(12.0);
                self.status_block(ui, &status);
            });
    }

    fn status_block(&mut self, ui: &mut egui::Ui, status: &[worker::TaskbarStatus]) {
        let (paused, running) = {
            let s = worker::shared();
            (s.paused, s.running)
        };
        block(ui, "EN DIRECT", |ui| {
            if !running {
                ui.label(dim("Aperçu : la barre n'est pas touchée."));
                return;
            }
            if status.is_empty() {
                ui.label(dim("Aucune barre des tâches trouvée."));
            }
            for t in status {
                ui.horizontal(|ui| {
                    led(ui, if paused { c(WARN) } else { c(SECTION) });
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&t.label).color(c(TEXT)));
                        let kind = match (t.kind, t.linked) {
                            (TaskbarKind::Xaml, true) => "Windows 11, reliée",
                            (TaskbarKind::Xaml, false) => "Windows 11, pas encore reliée",
                            _ => "classique",
                        };
                        ui.label(dim(format!("{} • {} • {}", t.state.label(), t.accent.label(), kind)).small());
                    });
                });
            }
            let note = worker::shared().tap_note.clone();
            if !note.is_empty() {
                ui.label(RichText::new(note).color(c(WARN)).small());
            }
            ui.add_space(4.0);
            let txt = if paused { "Reprendre" } else { "Pause" };
            if ui.button(txt).clicked() {
                worker::shared().paused = !paused;
            }
        });
        ui.add_space(8.0);
        let mut a = self.autostart;
        if ui.checkbox(&mut a, RichText::new("Démarrer avec Windows").color(c(TEXT))).changed() {
            self.autostart = platform::set_autostart(a);
        }
        ui.label(dim("Cachée près de l'horloge, comme Steady Frame.").small());
    }

    fn page_start_menu(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        ui.label(RichText::new("COULEUR DU MENU DÉMARRER").color(c(TITLE)).size(26.0));
        ui.label(dim("Le fond du menu Démarrer lui-même. TranslucentTB ne le faisait pas : c'est à nous."));
        ui.add_space(6.0);
        // Our night, alone: the little menu lives beside the settings, not on the picture.
        self.banner(ui);
        ui.add_space(8.0);
        let mut l = s.pixel_neon.start_menu.look.clone();
        let mut on = s.pixel_neon.start_menu.enabled;
        ui.columns(2, |cols| {
            {
                let ui = &mut cols[0];
                block(ui, "APPARENCE", |ui| {
                    ui.checkbox(&mut on, RichText::new("Changer la couleur du menu Démarrer").color(c(TEXT)));
                    self.look_editor(ui, &mut l, "startmenu");
                    if l.accent == Accent::Normal {
                        ui.label(RichText::new("Normal = le menu de Windows, sans couleur. Pour choisir une couleur : Opaque, Transparent ou Acrylique.").color(c(WARN)).small());
                    }
                    ui.label(dim("Le flou devient l'acrylique dans le menu. La couleur se pose à la prochaine ouverture du menu.").small());
                });
            }
            block(&mut cols[1], "APERÇU", |ui| self.mini_start_menu(ui, &l, on));
        });
        s.pixel_neon.start_menu.enabled = on;
        s.pixel_neon.start_menu.look = l;
    }

    /// A little Windows 11 Start menu in the chosen colour: search, Pinned, icons, the user and power.
    fn mini_start_menu(&self, ui: &mut egui::Ui, look: &Appearance, on: bool) {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(egui::vec2(w, 280.0), egui::Sense::hover());
        let p = ui.painter_at(area);
        p.rect_filled(area, CornerRadius::same(3), c(GRAPH));
        let menu = egui::Rect::from_center_size(area.center(), egui::vec2((w - 24.0).min(340.0), 256.0));
        let (fill, rgb) = if !on || look.accent == Accent::Normal {
            // Normal = what Windows shows: Mel's accent colour on Start, or the system grey.
            let w = platform::windows_start_color();
            (Color32::from_rgb(w[0], w[1], w[2]), w)
        } else if look.accent == Accent::Opaque {
            (Color32::from_rgb(look.color[0], look.color[1], look.color[2]), [look.color[0], look.color[1], look.color[2]])
        } else {
            let a = look.color[3].max(if look.accent == Accent::Clear { 0 } else { 150 });
            (Color32::from_rgba_unmultiplied(look.color[0], look.color[1], look.color[2], a), [look.color[0], look.color[1], look.color[2]])
        };
        // Light menu, dark ink; dark menu, light ink.
        let lum = (0.299 * rgb[0] as f32 + 0.587 * rgb[1] as f32 + 0.114 * rgb[2] as f32) / 255.0;
        let ink = |a: f32| if lum > 0.55 { ca(0x1A1A1A, a) } else { ca(0xFFFFFF, a) };
        p.rect_filled(menu, CornerRadius::same(10), fill);
        p.rect_stroke(menu, CornerRadius::same(10), Stroke::new(1.0_f32, ink(0.18)), StrokeKind::Inside);

        // The search field.
        let search = egui::Rect::from_min_size(menu.left_top() + egui::vec2(16.0, 14.0), egui::vec2(menu.width() - 32.0, 24.0));
        p.rect_filled(search, CornerRadius::same(12), ink(0.08));
        p.rect_stroke(search, CornerRadius::same(12), Stroke::new(1.0_f32, ink(0.14)), StrokeKind::Inside);
        let glass = search.left_center() + egui::vec2(14.0, 0.0);
        p.circle_stroke(glass, 4.5, Stroke::new(1.3_f32, ink(0.7)));
        p.text(glass + egui::vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, "Rechercher", egui::FontId::proportional(11.0), ink(0.55));

        // "Pinned" and its "All" chip.
        let row_y = search.bottom() + 20.0;
        p.text(egui::pos2(menu.left() + 22.0, row_y), egui::Align2::LEFT_CENTER, "Épinglé", egui::FontId::proportional(12.0), ink(0.95));
        let chip = egui::Rect::from_center_size(egui::pos2(menu.right() - 42.0, row_y), egui::vec2(46.0, 18.0));
        p.rect_filled(chip, CornerRadius::same(4), ink(0.10));
        p.text(chip.center(), egui::Align2::CENTER_CENTER, "Tous ›", egui::FontId::proportional(10.0), ink(0.85));

        // Three rows of six apps: a coloured tile and its name.
        let tints = [TITLE, SECTION, WARN, 0x9B7BFF, 0x5FD7FF, 0xFF8A65];
        let cell = (menu.width() - 32.0) / 6.0;
        for row in 0..3 {
            for col in 0..6 {
                let cx = menu.left() + 16.0 + cell * (col as f32 + 0.5);
                let cy = row_y + 30.0 + row as f32 * 50.0;
                let tile = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(24.0, 24.0));
                let tint = tints[(row * 2 + col) % tints.len()];
                p.rect_filled(tile, CornerRadius::same(6), ca(tint, 0.9));
                p.rect_filled(tile.shrink(7.0), CornerRadius::same(2), ca(0xFFFFFF, 0.55));
                let name = egui::Rect::from_center_size(egui::pos2(cx, cy + 20.0), egui::vec2(cell * 0.6, 3.0));
                p.rect_filled(name, CornerRadius::same(1), ink(0.35));
            }
        }

        // The user and the power button.
        let foot = menu.bottom() - 22.0;
        p.line_segment([egui::pos2(menu.left(), foot - 18.0), egui::pos2(menu.right(), foot - 18.0)], Stroke::new(1.0_f32, ink(0.12)));
        let me = egui::pos2(menu.left() + 28.0, foot);
        p.circle_filled(me, 9.0, c(TITLE));
        p.text(me + egui::vec2(16.0, 0.0), egui::Align2::LEFT_CENTER, "Mel", egui::FontId::proportional(11.0), ink(0.9));
        let pw = egui::pos2(menu.right() - 28.0, foot);
        p.circle_stroke(pw, 6.0, Stroke::new(1.4_f32, ink(0.8)));
        p.line_segment([pw - egui::vec2(0.0, 8.0), pw - egui::vec2(0.0, 2.0)], Stroke::new(1.6_f32, fill));
        p.line_segment([pw - egui::vec2(0.0, 8.0), pw - egui::vec2(0.0, 1.0)], Stroke::new(1.4_f32, ink(0.8)));
    }

    // ------------------------------------------------------------ the preview strip

    /// Draws our pixel neon night over `rect`, cropped to its middle band so it never stretches.
    fn paint_wallpaper(&self, p: &egui::Painter, rect: egui::Rect) {
        let Some(t) = &self.wallpaper else {
            p.rect_filled(rect, CornerRadius::same(3), c(GRAPH));
            return;
        };
        let [iw, ih] = t.size();
        let img_aspect = iw as f32 / ih.max(1) as f32;
        let rect_aspect = rect.width() / rect.height().max(1.0);
        let uv = if rect_aspect >= img_aspect {
            // The skyline, the moon and the saucer sit a little below the middle.
            let h = (img_aspect / rect_aspect).min(1.0);
            let mid = 0.55_f32.clamp(h / 2.0, 1.0 - h / 2.0);
            egui::Rect::from_min_max(egui::pos2(0.0, mid - h / 2.0), egui::pos2(1.0, mid + h / 2.0))
        } else {
            let w = (rect_aspect / img_aspect).min(1.0);
            egui::Rect::from_min_max(egui::pos2(0.5 - w / 2.0, 0.0), egui::pos2(0.5 + w / 2.0, 1.0))
        };
        p.image(t.id(), rect, uv, Color32::WHITE);
    }

    /// Our pixel neon night, alone, across the top of a page.
    fn banner(&self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 120.0), egui::Sense::hover());
        let p = ui.painter_at(rect);
        self.paint_wallpaper(&p, rect);
        p.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0_f32, c(BORDER)), StrokeKind::Inside);
    }

    /// A little taskbar in the chosen look, over a plain night, beside the settings.
    fn preview(&self, ui: &mut egui::Ui, look: &Appearance) {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 110.0), egui::Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, CornerRadius::same(3), c(GRAPH));

        // The taskbar.
        let bar = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 30.0), rect.right_bottom());
        let col = rgba32(&look.color);
        // The wallpaper's average colour under the bar: a deep neon night.
        let avg = mix(Color32::from_rgb(0x15, 0x12, 0x2B), Color32::from_rgb(0xFF, 0x5F, 0xB8), 0.25);
        match look.accent {
            Accent::Normal => {
                p.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(32, 32, 36, 235));
            }
            Accent::Opaque => {
                p.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgb(look.color[0], look.color[1], look.color[2]));
            }
            Accent::Clear => {
                p.rect_filled(bar, CornerRadius::ZERO, col);
            }
            Accent::Blur => {
                let strength = (look.blur_radius / 30.0).clamp(0.15, 1.0);
                p.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(avg.r(), avg.g(), avg.b(), (strength * 230.0) as u8));
                p.rect_filled(bar, CornerRadius::ZERO, col);
            }
            Accent::Acrylic => {
                p.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(avg.r(), avg.g(), avg.b(), 220));
                p.rect_filled(bar, CornerRadius::ZERO, col);
                let mut seed = 7u32;
                for _ in 0..(w as usize / 3) {
                    seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                    let x = bar.left() + (seed % 10000) as f32 / 10000.0 * bar.width();
                    seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                    let y = bar.top() + (seed % 10000) as f32 / 10000.0 * bar.height();
                    p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(1.0, 1.0)), CornerRadius::ZERO, ca(0xFFFFFF, 0.08));
                }
            }
        }
        if look.show_line {
            p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 60)));
        }
        // Icons in the middle, the clock on the right, the "show desktop" sliver at the end.
        // Like Windows 11: the Start logo, the search glass, then app tiles, the open one underlined.
        let mid = bar.center();
        let tints = [TITLE, SECTION, WARN, 0x9B7BFF, 0x5FD7FF];
        for k in -3..=3 {
            let center = mid + egui::vec2(k as f32 * 28.0, 0.0);
            match k {
                -3 => {
                    for (dx, dy) in [(-3.5, -3.5), (3.5, -3.5), (-3.5, 3.5), (3.5, 3.5)] {
                        let q = egui::Rect::from_center_size(center + egui::vec2(dx, dy), egui::vec2(6.0, 6.0));
                        p.rect_filled(q, CornerRadius::same(1), Color32::from_rgb(0x4C, 0xC2, 0xFF));
                    }
                }
                -2 => {
                    p.circle_stroke(center - egui::vec2(1.5, 1.5), 4.5, Stroke::new(1.4_f32, ca(0xFFFFFF, 0.85)));
                    p.line_segment([center + egui::vec2(2.0, 2.0), center + egui::vec2(5.5, 5.5)], Stroke::new(1.6_f32, ca(0xFFFFFF, 0.85)));
                }
                _ => {
                    let tile = egui::Rect::from_center_size(center, egui::vec2(18.0, 18.0));
                    p.rect_filled(tile, CornerRadius::same(5), ca(tints[(k + 1) as usize % tints.len()], 0.9));
                    p.rect_filled(tile.shrink(5.5), CornerRadius::same(2), ca(0xFFFFFF, 0.55));
                    if k == 0 {
                        let u = egui::Rect::from_center_size(center + egui::vec2(0.0, 12.5), egui::vec2(8.0, 2.5));
                        p.rect_filled(u, CornerRadius::same(1), c(TITLE));
                    }
                }
            }
        }
        // The real time, like the clock on Mel's taskbar.
        let (h, m) = platform::local_time();
        p.text(bar.right_center() - egui::vec2(18.0, 0.0), egui::Align2::RIGHT_CENTER, format!("{h:02}:{m:02}"), egui::FontId::proportional(13.0), Color32::WHITE);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        if look.show_peek {
            let peek = egui::Rect::from_min_max(egui::pos2(bar.right() - 5.0, bar.top() + 4.0), egui::pos2(bar.right() - 3.0, bar.bottom() - 4.0));
            p.rect_filled(peek, CornerRadius::ZERO, ca(0xFFFFFF, 0.6));
        }
        p.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0_f32, c(BORDER)), StrokeKind::Inside);
    }

    // ------------------------------------------------------------ editing a look

    fn look_editor(&mut self, ui: &mut egui::Ui, look: &mut Appearance, id: &str) {
        // Wraps when the column is narrow (the Start menu page shares its width with the preview).
        ui.horizontal_wrapped(|ui| {
            ui.label(dim("Effet").small());
            for a in Accent::ALL {
                let sel = look.accent == a;
                let txt = RichText::new(a.label()).color(if sel { c(BG) } else { c(TEXT) });
                let btn = egui::Button::new(txt).fill(if sel { c(SECTION) } else { c(PANEL_HI) });
                if ui.add(btn).on_hover_text(a.hint()).clicked() {
                    look.accent = a;
                }
            }
        });
        ui.label(dim(look.accent.hint()).small());
        if look.accent != Accent::Normal {
            ui.horizontal(|ui| {
                ui.label(dim("Couleur").small());
                let mut c32 = rgba32(&look.color);
                if egui::color_picker::color_edit_button_srgba(ui, &mut c32, egui::color_picker::Alpha::OnlyBlend).changed() {
                    look.color = c32.to_srgba_unmultiplied();
                }
                let key = id.to_string();
                let mut text = match &self.hex_edit {
                    Some((k, t)) if *k == key => t.clone(),
                    _ => color_hex(&look.color),
                };
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(110.0).font(egui::TextStyle::Monospace));
                if r.changed() {
                    if let Some(col) = parse_color(&text) {
                        look.color = col;
                    }
                    self.hex_edit = Some((key.clone(), text));
                } else if r.lost_focus() {
                    self.hex_edit = None;
                }
                ui.label(dim(format!("opacité {} %", (look.color[3] as u32 * 100 + 127) / 255)).small());
            });
        }
        if look.accent == Accent::Blur {
            ui.horizontal(|ui| {
                ui.label(dim("Flou").small());
                ui.add(egui::Slider::new(&mut look.blur_radius, 0.0..=50.0).step_by(0.5).suffix(" px"));
            });
        }
        // These two belong to the taskbar only, not to the Start menu page.
        if id != "startmenu" {
            ui.checkbox(&mut look.show_line, "La fine ligne en haut de la barre");
            ui.checkbox(&mut look.show_peek, "Le bouton « Afficher le bureau » au bout de la barre");
        }
    }

    fn rules_editor(&mut self, ui: &mut egui::Ui, rules: &mut Rules, kind: StateKind) {
        let groups: [(&str, &str, usize); 3] = [
            ("Programme", "notepad.exe", 2),
            ("Classe de fenêtre", "Notepad", 0),
            ("Titre contient", "YouTube", 1),
        ];
        for (title, example, slot) in groups {
            let map = match slot {
                0 => &mut rules.window_class,
                1 => &mut rules.window_title,
                _ => &mut rules.process_name,
            };
            ui.label(RichText::new(title).color(c(SECTION)));
            let mut remove: Option<String> = None;
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let id = format!("{:?}-{slot}-{key}", kind);
                egui::CollapsingHeader::new(RichText::new(&key).color(c(TEXT))).id_salt(&id).show(ui, |ui| {
                    if let Some(rule) = map.get_mut(&key) {
                        let mut look = rule.look.clone();
                        self.look_editor(ui, &mut look, &id);
                        rule.look = look;
                        let mut has_inactive = rule.inactive.is_some();
                        if ui.checkbox(&mut has_inactive, "Un autre effet quand cette fenêtre n'est pas active").changed() {
                            rule.inactive = if has_inactive { Some(rule.look.clone()) } else { None };
                        }
                        if let Some(mut ina) = rule.inactive.clone() {
                            ui.indent(format!("{id}-ina"), |ui| self.look_editor(ui, &mut ina, &format!("{id}-ina")));
                            rule.inactive = Some(ina);
                        }
                    }
                    if ui.button(RichText::new("Retirer cette règle").color(c(WARN))).clicked() {
                        remove = Some(key.clone());
                    }
                });
            }
            if let Some(k) = remove {
                map.remove(&k);
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_rule[slot]).hint_text(example).desired_width(220.0));
                let name = self.new_rule[slot].trim().to_string();
                if ui.add_enabled(!name.is_empty(), egui::Button::new("Ajouter")).clicked() {
                    let (look, _) = (Appearance::default(), ());
                    map.entry(name).or_insert(RuleLook { look, inactive: None });
                    self.new_rule[slot].clear();
                }
            });
            ui.add_space(6.0);
        }
    }

    fn page_state(&mut self, ui: &mut egui::Ui, s: &mut Settings, k: StateKind) {
        ui.label(RichText::new(k.label().to_uppercase()).color(c(TITLE)).size(26.0));
        ui.label(dim(k.hint()));
        ui.add_space(6.0);
        let preview_look = s.look_mut(k).0.clone();
        let enabled = s.enabled(k);
        // Our night alone on top (Mel, 03/12/2026: nothing drawn on the picture).
        self.banner(ui);
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            block(&mut cols[0], "APPARENCE", |ui| {
                let (look, on) = s.look_mut(k);
                if let Some(on) = on {
                    ui.checkbox(on, RichText::new("Utiliser cet effet dans cette situation").color(c(TEXT)));
                    if !enabled {
                        ui.label(dim("Éteint : la situation suivante dans l'ordre prend la main.").small());
                    }
                } else {
                    ui.label(dim("Le bureau est toujours actif : c'est l'effet quand rien d'autre ne s'applique.").small());
                }
                let mut l = look.clone();
                self.look_editor(ui, &mut l, &format!("{k:?}"));
                *s.look_mut(k).0 = l;
            });
            block(&mut cols[1], "APERÇU", |ui| self.preview(ui, &preview_look));
        });
        if let Some(rules) = s.rules_mut(k) {
            ui.add_space(8.0);
            let mut r = rules.clone();
            block(ui, "RÈGLES PAR FENÊTRE", |ui| {
                ui.label(dim("Un effet à part quand la fenêtre active de cet écran correspond.").small());
                self.rules_editor(ui, &mut r, k);
            });
            *s.rules_mut(k).unwrap() = r;
        }
        ui.add_space(8.0);
        block(ui, "ORDRE DE PRIORITÉ", |ui| {
            ui.label(dim("Économie d'énergie › Vue des tâches › Aperçu du bureau › Démarrer › Recherche › Fenêtre agrandie › Fenêtre visible › Bureau").small());
        });
    }

    fn page_ignored(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        ui.label(RichText::new("FENÊTRES IGNORÉES").color(c(TITLE)).size(26.0));
        ui.label(dim("Ces fenêtres ne comptent pas : la barre fait comme si elles n'étaient pas là."));
        ui.add_space(6.0);
        let groups: [(&str, &str, usize); 3] = [("Programme", "rainmeter.exe", 2), ("Classe de fenêtre", "Chrome_WidgetWin_1", 0), ("Titre contient", "Picture-in-Picture", 1)];
        for (title, example, slot) in groups {
            block(ui, &title.to_uppercase(), |ui| {
                let list = match slot {
                    0 => &mut s.ignored_windows.window_class,
                    1 => &mut s.ignored_windows.window_title,
                    _ => &mut s.ignored_windows.process_name,
                };
                let mut remove = None;
                for (i, item) in list.iter().enumerate() {
                    ui.horizontal(|ui| {
                        led(ui, c(SECTION));
                        ui.label(item);
                        if ui.small_button("Retirer").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    list.remove(i);
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_ignored[slot]).hint_text(example).desired_width(240.0));
                    let v = self.new_ignored[slot].trim().to_string();
                    if ui.add_enabled(!v.is_empty(), egui::Button::new("Ajouter")).clicked() {
                        if !list.contains(&v) {
                            list.push(v);
                        }
                        self.new_ignored[slot].clear();
                    }
                });
            });
            ui.add_space(6.0);
        }
    }

    fn page_general(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, s: &mut Settings) {
        ui.label(RichText::new("RÉGLAGES").color(c(TITLE)).size(26.0));
        ui.add_space(6.0);
        let _ = ctx;
        block(ui, "DÉMARRAGE", |ui| {
            let mut a = self.autostart;
            if ui.checkbox(&mut a, "Démarrer avec Windows (caché près de l'horloge)").changed() {
                self.autostart = platform::set_autostart(a);
            }
            ui.checkbox(&mut s.hide_tray, "Pas d'icône près de l'horloge (au prochain démarrage)");
        });
        ui.add_space(6.0);
        block(ui, "FICHIER DE RÉGLAGES", |ui| {
            ui.label(dim(config::settings_path().display().to_string()).small());
            ui.checkbox(&mut s.disable_saving, "Ne plus rien enregistrer");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Ouvrir dans le Bloc-notes").clicked() {
                    config::save(s);
                    platform::open_in_notepad(&config::settings_path());
                }
                if ui.button("Relire le fichier").clicked() {
                    if let Ok(src) = std::fs::read_to_string(config::settings_path()) {
                        match config::parse(&src) {
                            Ok(n) => {
                                *s = n;
                                self.note = Some("Fichier relu.".into());
                            }
                            Err(e) => self.note = Some(format!("Le fichier n'est pas lisible : {e}")),
                        }
                    }
                }
                if ui.button("Importer des réglages TranslucentTB").clicked() {
                    if let Some(p) = platform::open_json_dialog(HWND.load(Ordering::SeqCst)) {
                        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| config::parse(&t)) {
                            Ok(mut n) => {
                                n.pixel_neon = s.pixel_neon.clone();
                                *s = n;
                                self.note = Some("Réglages importés.".into());
                            }
                            Err(e) => self.note = Some(format!("Import impossible : {e}")),
                        }
                    }
                }
                if ui.button(RichText::new("Réglages d'origine").color(c(WARN))).clicked() {
                    let neon = s.pixel_neon.clone();
                    *s = Settings::default();
                    s.pixel_neon = neon;
                }
            });
            if let Some(n) = &self.note {
                ui.label(RichText::new(n).color(c(SECTION)).small());
            }
        });
    }
}

/// Asked by the clock icon or a second launch: the window comes forward, or opens again
/// (main.rs runs it anew when OPEN is set and `main_tid` is woken).
pub static OPEN: AtomicBool = AtomicBool::new(false);
pub static MAIN_TID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn open_window() {
    let h = HWND.load(Ordering::SeqCst);
    if h != 0 {
        platform::show_window(h, true);
    } else {
        OPEN.store(true, Ordering::SeqCst);
        platform::wake_thread(MAIN_TID.load(Ordering::SeqCst));
    }
}

/// The icon near the clock. Built once on the main thread, it lives while the window comes and goes.
pub fn build_tray() -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = Menu::new();
    let open = MenuItem::new("Ouvrir Pixel Neon Taskbar", true, None);
    let pause = MenuItem::new("Pause / Reprendre", true, None);
    let exit = MenuItem::new("Quitter", true, None);
    let _ = menu.append_items(&[&open, &PredefinedMenuItem::separator(), &pause, &exit]);
    let ids = (open.id().clone(), pause.id().clone(), exit.id().clone());
    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
        let id = ev.id();
        if id == &ids.0 {
            open_window();
        } else if id == &ids.1 {
            let mut s = worker::shared();
            s.paused = !s.paused;
        } else if id == &ids.2 {
            EXITING.store(true, Ordering::SeqCst);
            let s = worker::shared().settings.clone();
            config::save(&s);
            worker::shutdown();
            std::process::exit(0);
        }
    }));
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if matches!(ev, TrayIconEvent::DoubleClick { .. } | TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
            open_window();
        }
    }));
    let icon = Icon::from_rgba(neon_icon(32), 32, 32).ok()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Pixel Neon Taskbar")
        .with_icon(icon)
        .build()
        .ok()
}

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        let col = c(BG);
        [col.r() as f32 / 255.0, col.g() as f32 / 255.0, col.b() as f32 / 255.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // --screenshot: draw ~120 frames, save the window's picture, exit.
        if let Some(path) = self.shot.clone() {
            self.frames += 1;
            ctx.request_repaint();
            if self.frames >= 120 && !self.shot_requested {
                self.shot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let shot = ctx.input(|i| {
                i.raw.events.iter().find_map(|ev| match ev {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                let [w, h] = img.size;
                let mut buf = Vec::with_capacity(w * h * 4);
                for p in &img.pixels {
                    buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Some(rgba) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                    let _ = rgba.save(&path);
                }
                std::process::exit(0);
            }
            if self.frames > 900 {
                std::process::exit(2);
            }
        }

        // The close button really closes the window; the work goes on near the clock (main.rs).
        // A hidden eframe window kept its loop spinning (40 to 60 % of a core, Mel, 04/12/2026).

        let mut s = worker::shared().settings.clone();
        let before = s.clone();

        self.sidebar(ctx, &s);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(c(BG)).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.page {
                    Page::State(k) => self.page_state(ui, &mut s, k),
                    Page::StartMenu => self.page_start_menu(ui, &mut s),
                    Page::Ignored => self.page_ignored(ui, &mut s),
                    Page::General => self.page_general(ui, ctx, &mut s),
                });
            });

        if s != before {
            worker::shared().settings = s.clone();
        }
        if s != self.saved && self.shot.is_none() {
            config::save(&s);
            self.saved = s;
        }
        let t = THEME.load(Ordering::SeqCst);
        if t != self.applied_theme {
            self.applied_theme = t;
            apply_theme(ctx);
            platform::theme_title_bar(HWND.load(Ordering::SeqCst), rgb(CAPTION), rgb(FRAME), rgb(TEXT));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        // PNT_FPS=1: how many frames per 5 s, and why egui wants the next one (CPU checks).
        if std::env::var("PNT_FPS").is_ok() {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            static T: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
            N.fetch_add(1, Ordering::Relaxed);
            let mut t = T.lock().unwrap();
            let start = *t.get_or_insert_with(std::time::Instant::now);
            if start.elapsed().as_secs() >= 5 {
                let causes = ctx.repaint_causes();
                worker::debug_log(&format!("fps-check {} images en 5 s, causes {:?}", N.swap(0, Ordering::Relaxed), causes));
                *t = Some(std::time::Instant::now());
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        HWND.store(0, Ordering::SeqCst);
    }
}
