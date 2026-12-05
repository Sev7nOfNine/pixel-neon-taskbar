//! The settings file. Same keys as the original's settings.json (so an old file can be imported),
//! plus our own "pixel_neon" block. Unknown keys are kept as they are.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The five looks. Their numbers are the ones Windows' accent policy uses (MECHANICS.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Normal,
    Opaque,
    Clear,
    Blur,
    Acrylic,
}

impl Accent {
    pub const ALL: [Accent; 5] = [Accent::Normal, Accent::Opaque, Accent::Clear, Accent::Blur, Accent::Acrylic];
    pub fn code(self) -> u32 {
        match self {
            Accent::Normal => 0,
            Accent::Opaque => 1,
            Accent::Clear => 2,
            Accent::Blur => 3,
            Accent::Acrylic => 4,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Accent::Normal => "Normal",
            Accent::Opaque => "Opaque",
            Accent::Clear => "Transparent",
            Accent::Blur => "Flou",
            Accent::Acrylic => "Acrylique",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Accent::Normal => "La barre de Windows, sans rien changer.",
            Accent::Opaque => "Une couleur pleine, sans transparence.",
            Accent::Clear => "La couleur choisie, avec sa transparence.",
            Accent::Blur => "Le fond flouté, teinté de la couleur.",
            Accent::Acrylic => "Le verre dépoli de Windows, teinté de la couleur.",
        }
    }
}

/// A colour kept as red, green, blue, alpha; written "#RRGGBBAA".
pub type Rgba = [u8; 4];

pub fn parse_color(s: &str) -> Option<Rgba> {
    let h = s.trim().trim_start_matches('#');
    let nib = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        3 => Some([nib(0)?, nib(1)?, nib(2)?, 255]),
        4 => Some([nib(0)?, nib(1)?, nib(2)?, nib(3)?]),
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

pub fn color_hex(c: &Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])
}

mod hexcolor {
    use super::*;
    pub fn serialize<S: Serializer>(c: &Rgba, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&color_hex(c))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Rgba, D::Error> {
        let s = String::deserialize(d)?;
        Ok(parse_color(&s).unwrap_or([0, 0, 0, 0]))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub accent: Accent,
    #[serde(with = "hexcolor")]
    pub color: Rgba,
    pub show_peek: bool,
    pub show_line: bool,
    pub blur_radius: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { accent: Accent::Normal, color: [0, 0, 0, 0], show_peek: true, show_line: true, blur_radius: 9.0 }
    }
}

impl Appearance {
    pub fn new(accent: Accent, peek: bool, line: bool) -> Self {
        Appearance { accent, show_peek: peek, show_line: line, ..Default::default() }
    }
}

/// A look that only counts when it's switched on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OptionalAppearance {
    pub enabled: bool,
    #[serde(flatten)]
    pub look: Appearance,
}

/// One rule: the look for one window, and optionally another look while it isn't the active one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RuleLook {
    #[serde(flatten)]
    pub look: Appearance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inactive: Option<Appearance>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Rules {
    pub window_class: BTreeMap<String, RuleLook>,
    pub window_title: BTreeMap<String, RuleLook>,
    pub process_name: BTreeMap<String, RuleLook>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.window_class.is_empty() && self.window_title.is_empty() && self.process_name.is_empty()
    }
    /// Class: exact. Title: contains. Process: exact, any case (MECHANICS.md, "estimated").
    pub fn find(&self, class: &str, title: &str, exe: &str) -> Option<&RuleLook> {
        if let Some(r) = self.window_class.get(class) {
            return Some(r);
        }
        if let Some((_, r)) = self.process_name.iter().find(|(k, _)| k.eq_ignore_ascii_case(exe)) {
            return Some(r);
        }
        self.window_title.iter().find(|(k, _)| !k.is_empty() && title.contains(k.as_str())).map(|(_, r)| r)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RuledAppearance {
    pub enabled: bool,
    #[serde(flatten)]
    pub look: Appearance,
    pub rules: Rules,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Ignored {
    pub window_class: Vec<String>,
    pub window_title: Vec<String>,
    pub process_name: Vec<String>,
}

impl Ignored {
    pub fn matches(&self, class: &str, title: &str, exe: &str) -> bool {
        self.window_class.iter().any(|c| c == class)
            || self.process_name.iter().any(|p| p.eq_ignore_ascii_case(exe))
            || self.window_title.iter().any(|t| !t.is_empty() && title.contains(t.as_str()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Neon {
    pub theme: String,
    /// Ours, not in the original: the colour of the Start menu itself.
    pub start_menu: OptionalAppearance,
}

impl Default for Neon {
    fn default() -> Self {
        let mut look = Appearance::new(Accent::Opaque, true, true);
        look.color = [0, 0, 0, 255];
        Neon { theme: "NEON".into(), start_menu: OptionalAppearance { enabled: false, look } }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub desktop_appearance: Appearance,
    pub visible_window_appearance: RuledAppearance,
    pub maximized_window_appearance: RuledAppearance,
    pub start_opened_appearance: OptionalAppearance,
    pub search_opened_appearance: OptionalAppearance,
    pub task_view_opened_appearance: OptionalAppearance,
    pub battery_saver_appearance: OptionalAppearance,
    pub ignored_windows: Ignored,
    pub hide_tray: bool,
    pub disable_saving: bool,
    pub verbosity: String,
    pub pixel_neon: Neon,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    /// Mel's own TranslucentTB settings (the settings.json beside the original), as she had them
    /// (03/12/2026): clear desktop (black over her black wallpaper), black opaque when maximized.
    fn default() -> Self {
        Settings {
            desktop_appearance: Appearance::new(Accent::Clear, false, false),
            visible_window_appearance: RuledAppearance { enabled: false, look: Appearance::new(Accent::Opaque, true, false), rules: Rules::default() },
            maximized_window_appearance: RuledAppearance { enabled: true, look: Appearance::new(Accent::Opaque, true, true), rules: Rules::default() },
            start_opened_appearance: OptionalAppearance { enabled: false, look: Appearance::new(Accent::Normal, true, true) },
            search_opened_appearance: OptionalAppearance { enabled: false, look: Appearance::new(Accent::Normal, true, true) },
            task_view_opened_appearance: OptionalAppearance { enabled: true, look: Appearance::new(Accent::Normal, false, true) },
            battery_saver_appearance: OptionalAppearance { enabled: false, look: Appearance::new(Accent::Opaque, true, false) },
            ignored_windows: Ignored::default(),
            hide_tray: false,
            disable_saving: false,
            verbosity: "warn".into(),
            pixel_neon: Neon::default(),
            extra: serde_json::Map::new(),
        }
    }
}

/// The seven situations, in the order the original checks them is in worker::choose().
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateKind {
    Desktop,
    Visible,
    Maximized,
    Start,
    Search,
    TaskView,
    Battery,
}

impl StateKind {
    pub const ALL: [StateKind; 7] =
        [StateKind::Desktop, StateKind::Visible, StateKind::Maximized, StateKind::Start, StateKind::Search, StateKind::TaskView, StateKind::Battery];
    pub fn label(self) -> &'static str {
        match self {
            StateKind::Desktop => "Bureau",
            StateKind::Visible => "Fenêtre visible",
            StateKind::Maximized => "Fenêtre agrandie",
            StateKind::Start => "Démarrer ouvert",
            StateKind::Search => "Recherche ouverte",
            StateKind::TaskView => "Vue des tâches ouverte",
            StateKind::Battery => "Économie d'énergie",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            StateKind::Desktop => "La barre quand rien n'est ouvert sur cet écran.",
            StateKind::Visible => "La barre quand une fenêtre est ouverte sur cet écran.",
            StateKind::Maximized => "La barre quand une fenêtre est agrandie sur cet écran.",
            StateKind::Start => "La barre pendant que le menu Démarrer est ouvert (le menu lui-même : page « Couleur du menu Démarrer »).",
            StateKind::Search => "La barre pendant que la recherche est ouverte.",
            StateKind::TaskView => "La barre pendant la vue des tâches (Win + Tab).",
            StateKind::Battery => "La barre quand l'économiseur d'énergie de Windows est allumé.",
        }
    }
}

impl Settings {
    /// The look of a situation, and its on/off switch (the desktop has none: it's the fallback).
    pub fn look_mut(&mut self, k: StateKind) -> (&mut Appearance, Option<&mut bool>) {
        match k {
            StateKind::Desktop => (&mut self.desktop_appearance, None),
            StateKind::Visible => (&mut self.visible_window_appearance.look, Some(&mut self.visible_window_appearance.enabled)),
            StateKind::Maximized => (&mut self.maximized_window_appearance.look, Some(&mut self.maximized_window_appearance.enabled)),
            StateKind::Start => (&mut self.start_opened_appearance.look, Some(&mut self.start_opened_appearance.enabled)),
            StateKind::Search => (&mut self.search_opened_appearance.look, Some(&mut self.search_opened_appearance.enabled)),
            StateKind::TaskView => (&mut self.task_view_opened_appearance.look, Some(&mut self.task_view_opened_appearance.enabled)),
            StateKind::Battery => (&mut self.battery_saver_appearance.look, Some(&mut self.battery_saver_appearance.enabled)),
        }
    }
    pub fn enabled(&self, k: StateKind) -> bool {
        match k {
            StateKind::Desktop => true,
            StateKind::Visible => self.visible_window_appearance.enabled,
            StateKind::Maximized => self.maximized_window_appearance.enabled,
            StateKind::Start => self.start_opened_appearance.enabled,
            StateKind::Search => self.search_opened_appearance.enabled,
            StateKind::TaskView => self.task_view_opened_appearance.enabled,
            StateKind::Battery => self.battery_saver_appearance.enabled,
        }
    }
    pub fn rules_mut(&mut self, k: StateKind) -> Option<&mut Rules> {
        match k {
            StateKind::Visible => Some(&mut self.visible_window_appearance.rules),
            StateKind::Maximized => Some(&mut self.maximized_window_appearance.rules),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- the file

pub fn home_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    base.join("PixelNeonTaskbar")
}

pub fn settings_path() -> PathBuf {
    home_dir().join("settings.json")
}

/// The original's file starts with "//" comments; JSON doesn't allow them, so they're removed first.
pub fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let b: Vec<char> = src.chars().collect();
    let (mut i, mut in_str, mut esc) = (0, false, false);
    while i < b.len() {
        let ch = b[i];
        if in_str {
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
        } else if ch == '/' && i + 1 < b.len() && b[i + 1] == '/' {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        } else if ch == '/' && i + 1 < b.len() && b[i + 1] == '*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else {
            out.push(ch);
        }
        i += 1;
    }
    out
}

pub fn parse(src: &str) -> Result<Settings, String> {
    let s = src.trim_start_matches('\u{feff}');
    serde_json::from_str::<Settings>(&strip_comments(s)).map_err(|e| e.to_string())
}

pub fn load() -> Settings {
    match std::fs::read_to_string(settings_path()) {
        Ok(src) => parse(&src).unwrap_or_default(),
        Err(_) => {
            let s = Settings::default();
            save(&s);
            s
        }
    }
}

pub fn save(s: &Settings) {
    if s.disable_saving {
        return;
    }
    let _ = std::fs::create_dir_all(home_dir());
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let text = format!("// Pixel Neon Taskbar - réglages (mêmes clés que TranslucentTB)\n{json}\n");
        let tmp = settings_path().with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, settings_path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_original_file() {
        let src = include_str!("../tests/translucenttb-settings.json");
        let s = parse(src).unwrap();
        assert_eq!(s.desktop_appearance.accent, Accent::Clear);
        assert!(s.maximized_window_appearance.enabled);
        assert!(s.maximized_window_appearance.look.show_line);
        assert_eq!(s.task_view_opened_appearance.look.accent, Accent::Normal);
        assert_eq!(s.desktop_appearance.blur_radius, 9.0);
    }
    #[test]
    fn defaults_are_mels_translucenttb_settings() {
        let mut orig = parse(include_str!("../tests/translucenttb-settings.json")).unwrap();
        orig.extra.clear();
        let mut d = Settings::default();
        d.extra.clear();
        assert_eq!(d, orig);
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#FF000080"), Some([255, 0, 0, 128]));
        assert_eq!(parse_color("#0F0"), Some([0, 255, 0, 255]));
        assert_eq!(color_hex(&[1, 2, 3, 4]), "#01020304");
    }
}
