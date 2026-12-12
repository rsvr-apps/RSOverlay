//! Visual tokens. One source of truth so every card looks like it came from
//! the same product.
//!
//! Direction: RSOverlay's own. Calm, work-first and flat on AMOLED
//! black: neutral graphite surfaces with hairline borders (no glows,
//! sheens or shadows), Inter throughout with medium-weight display
//! type, sentence-case labels, and the rose accent as the signature,
//! marking where you are (selected item, page-title rule), never
//! decoration.

#[allow(unused_imports)]
use crate::i18n::{tf, tr};
use egui::Color32;

/// Colour theme (Settings › Appearance). One global mode for every panel;
/// each egui context re-applies its style when it changes ([`sync`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Follow the operating system: dark → AMOLED, light → Light. The
    /// default.
    #[default]
    System,
    /// Everything true black (unlit OLED pixels), told apart by
    /// hairlines, not grey fills.
    Amoled,
    /// Black background, graphite cards and controls.
    Dark,
    /// Light grey background, white cards, dark text.
    Light,
}

/// How much room the UI takes (Settings › Appearance): spacing inside
/// and between cards, and control height. Text size is separate
/// (Accessibility › UI text size).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Roomy,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Compact, Density::Comfortable, Density::Roomy];

    /// As saved in the config.
    pub fn key(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Comfortable => "comfortable",
            Density::Roomy => "roomy",
        }
    }

    pub fn from_key(s: &str) -> Self {
        Self::ALL.into_iter().find(|d| d.key() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => tr("Compact"),
            Density::Comfortable => tr("Comfortable"),
            Density::Roomy => tr("Roomy"),
        }
    }

    /// Spacing factor.
    fn scale(self) -> f32 {
        match self {
            Density::Compact => 0.65,
            Density::Comfortable => 1.0,
            Density::Roomy => 1.35,
        }
    }

    /// Control height. Compact stays tall enough for a jittery laser.
    fn control_height(self) -> f32 {
        match self {
            Density::Compact => 26.0,
            Density::Comfortable => 30.0,
            Density::Roomy => 34.0,
        }
    }
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::System, Mode::Amoled, Mode::Dark, Mode::Light];

    /// As saved in the config ("system" / "amoled" / "dark" / "light").
    pub fn key(self) -> &'static str {
        match self {
            Mode::System => "system",
            Mode::Amoled => "amoled",
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }

    pub fn from_key(s: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.key() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::System => tr("System"),
            Mode::Amoled => tr("AMOLED"),
            Mode::Dark => tr("Dark"),
            Mode::Light => tr("Light"),
        }
    }
}

/// Every surface and text colour of one theme.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Palette {
    pub root: Color32,
    pub card: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub stroke: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// VR keyboard: key tops and their legends.
    pub key: Color32,
    pub legend: Color32,
    /// Dark text on light surfaces: egui's light visuals, dark scrims.
    pub light: bool,
}

const AMOLED: Palette = Palette {
    root: Color32::from_rgb(0x00, 0x00, 0x00),
    card: Color32::from_rgb(0x00, 0x00, 0x00),
    raised: Color32::from_rgb(0x0E, 0x0E, 0x10),
    hover: Color32::from_rgb(0x1A, 0x1A, 0x1E),
    active: Color32::from_rgb(0x25, 0x25, 0x2A),
    stroke: Color32::from_rgb(0x24, 0x24, 0x28),
    fg: Color32::from_rgb(0xF2, 0xF2, 0xF4),
    muted: Color32::from_rgb(0x9C, 0x9C, 0xA6),
    faint: Color32::from_rgb(0x5A, 0x5A, 0x62),
    key: Color32::from_rgb(0x00, 0x00, 0x00),
    legend: Color32::from_rgb(0xC9, 0xC9, 0xCE),
    light: false,
};

const DARK: Palette = Palette {
    root: Color32::from_rgb(0x00, 0x00, 0x00),
    card: Color32::from_rgb(0x12, 0x12, 0x14),
    raised: Color32::from_rgb(0x1C, 0x1C, 0x1F),
    hover: Color32::from_rgb(0x27, 0x27, 0x2B),
    active: Color32::from_rgb(0x32, 0x32, 0x37),
    stroke: Color32::from_rgb(0x25, 0x25, 0x29),
    fg: Color32::from_rgb(0xF2, 0xF2, 0xF4),
    muted: Color32::from_rgb(0x9C, 0x9C, 0xA6),
    faint: Color32::from_rgb(0x5A, 0x5A, 0x62),
    key: Color32::from_rgb(0x16, 0x16, 0x19),
    legend: Color32::from_rgb(0xD4, 0xD4, 0xD9),
    light: false,
};

const LIGHT: Palette = Palette {
    root: Color32::from_rgb(0xF3, 0xF3, 0xF5),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    raised: Color32::from_rgb(0xEA, 0xEA, 0xEE),
    hover: Color32::from_rgb(0xDE, 0xDE, 0xE3),
    active: Color32::from_rgb(0xD2, 0xD2, 0xD8),
    stroke: Color32::from_rgb(0xD6, 0xD6, 0xDC),
    fg: Color32::from_rgb(0x16, 0x16, 0x1A),
    muted: Color32::from_rgb(0x5E, 0x5E, 0x68),
    faint: Color32::from_rgb(0xA4, 0xA4, 0xAC),
    key: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    legend: Color32::from_rgb(0x2A, 0x2A, 0x30),
    light: true,
};

/// A named palette beyond the four modes: built in ([`builtin_themes`])
/// or a `.toml` file in the themes folder ([`parse_theme`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub palette: Palette,
    /// Shipped with RSOverlay (not a file).
    pub builtin: bool,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Extra palettes that ship with RSOverlay.
pub fn builtin_themes() -> Vec<Theme> {
    let t = |name: &str, palette: Palette| Theme { name: name.into(), palette, builtin: true };
    vec![
        t("Midnight", Palette { // i18n: keys
            root: rgb(0x05070D), card: rgb(0x0B0F19), raised: rgb(0x131A28), hover: rgb(0x1B2436), active: rgb(0x243047),
            stroke: rgb(0x1E2738), fg: rgb(0xE8EDF7), muted: rgb(0x8F9AB3), faint: rgb(0x4D5870),
            key: rgb(0x0B0F19), legend: rgb(0xC8D2E6), light: false,
        }),
        t("Paper", Palette { // i18n: keys
            root: rgb(0xF4F1EA), card: rgb(0xFBF9F4), raised: rgb(0xECE7DC), hover: rgb(0xE2DCCF), active: rgb(0xD7D0C1),
            stroke: rgb(0xDDD6C8), fg: rgb(0x1F1B16), muted: rgb(0x6B6358), faint: rgb(0xABA394),
            key: rgb(0xFBF9F4), legend: rgb(0x2E2924), light: true,
        }),
        t("High contrast", Palette { // i18n: keys
            root: rgb(0x000000), card: rgb(0x000000), raised: rgb(0x111111), hover: rgb(0x2A2A2A), active: rgb(0x3A3A3A),
            stroke: rgb(0x8A8A8A), fg: rgb(0xFFFFFF), muted: rgb(0xD6D6D6), faint: rgb(0xA0A0A0),
            key: rgb(0x000000), legend: rgb(0xFFFFFF), light: false,
        }),
    ]
}

/// The colour names a theme file can set, in file order.
pub const THEME_KEYS: [&str; 11] = ["root", "card", "raised", "hover", "active", "stroke", "fg", "muted", "faint", "key", "legend"];

fn slot<'a>(p: &'a mut Palette, key: &str) -> Option<&'a mut Color32> {
    Some(match key {
        "root" => &mut p.root,
        "card" => &mut p.card,
        "raised" => &mut p.raised,
        "hover" => &mut p.hover,
        "active" => &mut p.active,
        "stroke" => &mut p.stroke,
        "fg" => &mut p.fg,
        "muted" => &mut p.muted,
        "faint" => &mut p.faint,
        "key" => &mut p.key,
        "legend" => &mut p.legend,
        _ => return None,
    })
}

/// `#rrggbb` (or `rrggbb`) to a colour.
pub fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(rgb)
}

/// A theme file: `base = "amoled" | "dark" | "light"` (default "dark")
/// gives every colour, then any of [`THEME_KEYS`] as `"#rrggbb"`
/// replaces it. `name` defaults to the file name.
pub fn parse_theme(file_stem: &str, text: &str) -> Result<Theme, String> {
    let v: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_owned())?;
    let base = v.get("base").and_then(|b| b.as_str()).unwrap_or("dark");
    let mut palette = match base {
        "amoled" => AMOLED,
        "dark" => DARK,
        "light" => LIGHT,
        other => return Err(tf("base = \"{0}\": use \"amoled\", \"dark\" or \"light\"", &[&other])),
    };
    for (k, val) in &v {
        if k == "base" || k == "name" {
            continue;
        }
        let Some(dst) = slot(&mut palette, k) else {
            return Err(tf("unknown colour \"{0}\" (known: {1})", &[&k, &THEME_KEYS.join(", ")]));
        };
        *dst = val.as_str().and_then(parse_hex).ok_or_else(|| format!("{k}: expected \"#rrggbb\""))?;
    }
    let name = v.get("name").and_then(|n| n.as_str()).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(file_stem).to_owned();
    Ok(Theme { name, palette, builtin: false })
}

/// A theme file holding `p`'s colours: what "Open themes folder" leaves
/// as a starting point.
pub fn theme_file(name: &str, p: &Palette) -> String {
    let mut out = format!(
        "# RSOverlay colour theme. Copy this file, change the colours, then pick it in\n# Settings > Appearance > Theme (press Reload after editing).\n# base: \"amoled\", \"dark\" or \"light\"; colours left out come from it.\nname = \"{name}\"\nbase = \"{}\"\n",
        if p.light { "light" } else { "dark" }
    );
    let mut q = *p;
    for k in THEME_KEYS {
        let c = slot(&mut q, k).map(|c| *c).unwrap_or_default();
        out += &format!("{k} = \"#{:02x}{:02x}{:02x}\"\n", c.r(), c.g(), c.b());
    }
    out
}

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::RwLock;

static MODE: AtomicU8 = AtomicU8::new(0);
/// [`Density`] as its index in [`Density::ALL`].
static DENSITY: AtomicU8 = AtomicU8::new(1);
/// The picked named theme, if any (wins over [`MODE`]).
static CUSTOM: RwLock<Option<Theme>> = RwLock::new(None);
/// Built-in + loaded file themes ([`reload_themes`]).
static THEMES: RwLock<Vec<Theme>> = RwLock::new(Vec::new());
/// Bumped on every theme change: contexts re-apply their style.
static GEN: AtomicU32 = AtomicU32::new(1);
/// The OS uses a light theme (kept fresh by [`watch_system`]).
static SYSTEM_LIGHT: AtomicBool = AtomicBool::new(false);

/// Switch every panel to `m` (each picks it up on its next frame).
pub fn set_mode(m: Mode) {
    MODE.store(m as u8, Ordering::Relaxed);
    if let Ok(mut c) = CUSTOM.write() {
        *c = None;
    }
    GEN.fetch_add(1, Ordering::Relaxed);
}

/// Switch every panel to `d` (each picks it up on its next frame).
pub fn set_density(d: Density) {
    let i = Density::ALL.iter().position(|x| *x == d).unwrap_or(1) as u8;
    if DENSITY.swap(i, Ordering::Relaxed) != i {
        GEN.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn density() -> Density {
    Density::ALL.get(DENSITY.load(Ordering::Relaxed) as usize).copied().unwrap_or_default()
}

/// Gap between cards and page sections.
pub fn gutter() -> f32 {
    (GUTTER * density().scale()).round()
}

/// A card's inner margin, left and right.
pub fn pad_card_h() -> f32 {
    (PAD_CARD_H * density().scale()).round()
}

/// A card's inner margin, top and bottom.
pub fn pad_card_v() -> f32 {
    (PAD_CARD_V * density().scale()).round()
}

/// Switch every panel to a named theme.
pub fn set_theme(t: Theme) {
    if let Ok(mut c) = CUSTOM.write() {
        *c = Some(t);
    }
    GEN.fetch_add(1, Ordering::Relaxed);
}

/// The named theme in use, if any.
pub fn custom() -> Option<Theme> {
    CUSTOM.read().ok().and_then(|c| c.clone())
}

/// Every named theme: built in first, then the themes folder's files.
pub fn themes() -> Vec<Theme> {
    let t = THEMES.read().map(|t| t.clone()).unwrap_or_default();
    if t.is_empty() {
        builtin_themes()
    } else {
        t
    }
}

/// Re-read the themes folder. Returns the files that didn't load, with
/// why. A picked file theme is refreshed (or dropped to System if its
/// file is gone).
pub fn reload_themes(dir: &std::path::Path) -> Vec<String> {
    let mut all = builtin_themes();
    let mut errors = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"))).collect();
    files.sort();
    for f in files {
        let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| parse_theme(&stem, &t)) {
            Ok(t) if all.iter().any(|o| o.name.eq_ignore_ascii_case(&t.name)) => errors.push(format!("{}: the name \"{}\" is already taken", f.display(), t.name)),
            Ok(t) => all.push(t),
            Err(e) => errors.push(format!("{}: {e}", f.display())),
        }
    }
    if let Some(cur) = custom() {
        match all.iter().find(|t| t.name == cur.name) {
            Some(t) if *t != cur => set_theme(t.clone()),
            Some(_) => {}
            None => set_mode(Mode::System),
        }
    }
    if let Ok(mut t) = THEMES.write() {
        *t = all;
    }
    errors
}

/// As saved in the config: a mode's key, or `custom:<theme name>`.
pub fn saved_key() -> String {
    match custom() {
        Some(t) => format!("custom:{}", t.name),
        None => mode().key().into(),
    }
}

/// Apply a saved key ([`saved_key`]); an unknown theme name falls back
/// to System. Load the themes ([`reload_themes`]) first.
pub fn apply_saved(key: &str) {
    match key.strip_prefix("custom:") {
        Some(name) => match themes().into_iter().find(|t| t.name == name) {
            Some(t) => set_theme(t),
            None => set_mode(Mode::System),
        },
        None => set_mode(Mode::from_key(key)),
    }
}

/// The chosen theme (may be [`Mode::System`]).
pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        1 => Mode::Amoled,
        2 => Mode::Dark,
        3 => Mode::Light,
        _ => Mode::System,
    }
}

/// The theme being drawn: System resolved to AMOLED or Light.
pub fn effective() -> Mode {
    match mode() {
        Mode::System if SYSTEM_LIGHT.load(Ordering::Relaxed) => Mode::Light,
        Mode::System => Mode::Amoled,
        m => m,
    }
}

/// Keep [`SYSTEM_LIGHT`] in step with the OS: one small thread, a check
/// every 2 s (a registry read on Windows), so switching the system theme
/// switches RSOverlay live.
fn watch_system() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        SYSTEM_LIGHT.store(rsoverlay_core::os_theme::prefers_light().unwrap_or(false), Ordering::Relaxed);
        let _ = std::thread::Builder::new().name("os-theme".into()).spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            SYSTEM_LIGHT.store(rsoverlay_core::os_theme::prefers_light().unwrap_or(false), Ordering::Relaxed);
        });
    });
}

pub fn palette() -> Palette {
    if let Some(t) = CUSTOM.read().ok().and_then(|c| c.as_ref().map(|t| t.palette)) {
        return t;
    }
    match effective() {
        Mode::Dark => DARK,
        Mode::Light => LIGHT,
        _ => AMOLED,
    }
}

/// The theme being drawn has dark text on light surfaces.
pub fn is_light() -> bool {
    palette().light
}

/// Window / panel background.
pub fn bg_root() -> Color32 {
    palette().root
}
/// Cards, sidebar, panels.
pub fn bg_card() -> Color32 {
    palette().card
}
/// Controls on a card (buttons, inputs, slider rails).
pub fn bg_raised() -> Color32 {
    palette().raised
}
pub fn bg_hover() -> Color32 {
    palette().hover
}
pub fn bg_active() -> Color32 {
    palette().active
}
/// Hairline border on every surface.
pub fn stroke_card() -> Color32 {
    palette().stroke
}
pub fn fg_primary() -> Color32 {
    palette().fg
}
pub fn fg_muted() -> Color32 {
    palette().muted
}
/// Quieter than muted: disabled glyphs, placeholder text.
pub fn fg_faint() -> Color32 {
    palette().faint
}

/// A tint laid over pictures and fades so the theme's text stays
/// readable: black in the dark modes, white in Light. `a`: 0..255.
pub fn scrim(a: u8) -> Color32 {
    if is_light() {
        Color32::from_rgba_premultiplied(a, a, a, a)
    } else {
        Color32::from_black_alpha(a)
    }
}
/// Default accent (rose), overridden at runtime by the Appearance card.
pub const ACCENT: Color32 = Color32::from_rgb(0xE8, 0x8F, 0xA2);
/// Warning state (low battery). A true red, apart from every accent.
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x53, 0x4B);
/// Charging mark (battery rows).
pub const CHARGING: Color32 = Color32::from_rgb(0x5C, 0xD6, 0x7A);

/// Accent choices offered in the Appearance picker: muted tones.
pub const ACCENT_PRESETS: &[(&str, Color32)] = &[
    ("rose",    Color32::from_rgb(0xE8, 0x8F, 0xA2)), // i18n: keys
    ("clay",    Color32::from_rgb(0xD9, 0x77, 0x57)), // i18n: keys
    ("kraft",   Color32::from_rgb(0xD4, 0xA2, 0x7F)), // i18n: keys
    ("olive",   Color32::from_rgb(0x9A, 0xAE, 0x7A)), // i18n: keys
    ("sky",     Color32::from_rgb(0x6A, 0x9B, 0xCC)), // i18n: keys
    ("heather", Color32::from_rgb(0xA8, 0x95, 0xD0)), // i18n: keys
    ("white",   Color32::from_rgb(0xF2, 0xF2, 0xF4)), // i18n: keys
];

pub const RADIUS_CARD: f32 = 14.0;
pub const RADIUS_CONTROL: f32 = 10.0;
pub const RADIUS_PILL: f32 = 14.0;
pub const RADIUS_CHIP: f32 = 6.0;

pub const PAD_CARD_H: f32 = 20.0;
pub const PAD_CARD_V: f32 = 18.0;

pub const GUTTER: f32 = 14.0;

pub const SIZE_HEADLINE: f32 = 40.0;
pub const SIZE_CARD_TITLE: f32 = 16.0;
pub const SIZE_BODY: f32 = 15.0;
pub const SIZE_CAPTION: f32 = 12.0;

/// Display type: page titles, the wordmark, the clock (Inter medium).
pub fn display(size: f32) -> egui::FontId {
    medium(size)
}

/// Medium-weight Inter: card titles, selected items, display type.
pub fn medium(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("medium".into()))
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!("fonts/Inter-Regular.ttf")[..]),
        ("inter-medium", &include_bytes!("fonts/Inter-Medium.ttf")[..]),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes));
    }
    // egui's bundled fonts stay on as fallbacks (symbols, emoji).
    let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "inter".into());
    let mut chain = vec!["inter-medium".to_string()];
    chain.extend(fallback.iter().cloned());
    fonts.families.insert(egui::FontFamily::Name("medium".into()), chain);
    // Last: the system's fonts for other scripts.
    for f in crate::sysfonts::fallbacks() {
        let mut data = egui::FontData::from_static(f.bytes);
        data.index = f.index;
        fonts.font_data.insert(f.name.clone(), data);
        for family in fonts.families.values_mut() {
            family.push(f.name.clone());
        }
    }
    ctx.set_fonts(fonts);
}

fn mode_id() -> egui::Id {
    egui::Id::new("rsoverlay-theme-mode")
}

/// Install the base style on the egui context once at startup.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    apply_style(ctx);
}

/// Re-apply the colours if the theme changed since this context last
/// drew (call before each frame).
pub fn sync(ctx: &egui::Context) {
    if mode() == Mode::System {
        watch_system();
    }
    // The generation catches named-theme switches; the effective mode
    // catches System following the OS.
    let stamp = GEN.load(Ordering::Relaxed) << 8 | effective() as u32;
    if ctx.data(|d| d.get_temp::<u32>(mode_id())) != Some(stamp) {
        apply_style(ctx);
    }
}

fn apply_style(ctx: &egui::Context) {
    if mode() == Mode::System {
        watch_system();
    }
    let stamp = GEN.load(Ordering::Relaxed) << 8 | effective() as u32;
    ctx.data_mut(|d| d.insert_temp(mode_id(), stamp));
    let mut style = (*ctx.style()).clone();
    // Start from egui's own light / dark set (selection, hyperlinks,
    // text cursor), then put ours on top.
    style.visuals = if is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    style.visuals.override_text_color = Some(fg_primary());
    style.visuals.panel_fill = bg_root();
    style.visuals.window_fill = bg_root();
    style.visuals.window_stroke = egui::Stroke::new(1.0_f32, stroke_card());
    style.visuals.window_rounding = egui::Rounding::same(RADIUS_CONTROL);
    // Shadows band in the SteamVR compositor; hairlines carry depth.
    style.visuals.popup_shadow = egui::epaint::Shadow::NONE;
    style.visuals.window_shadow = egui::epaint::Shadow::NONE;
    // Text fields + slider rails: one step above the card so inputs read
    // as inputs.
    style.visuals.extreme_bg_color = bg_raised();
    style.visuals.widgets.noninteractive.bg_fill = bg_card();
    style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, stroke_card());
    let k = density().scale();
    style.spacing.item_spacing = egui::vec2(gutter(), (8.0 * k).round());
    // Scrollbar: wide enough and bright enough to actually read against
    // AMOLED-true-black. Default egui scrollbars disappear on #000.
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.bar_inner_margin = 4.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.scroll.handle_min_length = 32.0;
    // Controls: raised fills with a hairline edge.
    for (w, fill) in [
        (&mut style.visuals.widgets.inactive, bg_raised()),
        (&mut style.visuals.widgets.hovered, bg_hover()),
        (&mut style.visuals.widgets.active, bg_active()),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = egui::Stroke::new(1.0_f32, stroke_card());
        w.rounding = egui::Rounding::same(RADIUS_CONTROL);
        w.expansion = 0.0;
    }
    style.visuals.widgets.inactive.fg_stroke.color = fg_primary();
    // Tooltips name every icon. A laser never holds perfectly still, so
    // "only when still" would mean "never" in VR.
    style.interaction.show_tooltips_only_when_still = false;
    style.interaction.tooltip_delay = 0.25;
    // VR hit targets: lasers jitter, so every control gets real height.
    style.spacing.interact_size.y = density().control_height();
    // Sliders fill up to the handle (in the accent): many ranges don't
    // start at 0 (Wrist size 50-150 %), and a bare rail made 100 % look
    // like "half" (tester).
    style.visuals.slider_trailing_fill = true;
    style.spacing.button_padding = egui::vec2((12.0 * k).round(), (6.0 * k).round().max(4.0));
    ctx.set_style(style);
}

/// A card frame: black, hairline edge.
pub fn card() -> egui::Frame {
    egui::Frame::none()
        .fill(bg_card())
        .stroke(egui::Stroke::new(1.0_f32, stroke_card()))
        .rounding(RADIUS_CARD)
        .inner_margin(egui::Margin::symmetric(pad_card_h(), pad_card_v()))
}

/// A faint veil (white on the dark modes, black on Light), as a
/// premultiplied colour built directly.
/// `Color32::from_white_alpha` builds in *linear* light and gamma-encodes
/// it, so a "3 %" veil lands near 20 % grey, far too bright on AMOLED
/// black. `veil(8)` really is ~3 %.
pub fn veil(level: u8) -> egui::Color32 {
    if is_light() {
        egui::Color32::from_rgba_premultiplied(0, 0, 0, level)
    } else {
        egui::Color32::from_rgba_premultiplied(level, level, level, level)
    }
}

/// A free-standing panel surface (VR dashboard, wrist rows, widgets,
/// keyboard): true black body, one warm hairline. Nothing else.
pub fn surface(p: &egui::Painter, r: egui::Rect, radius: f32) {
    mark_hit_area(p.ctx(), r);
    p.rect_filled(r, radius, bg_root());
    p.rect_stroke(r, radius, egui::Stroke::new(1.0_f32, stroke_card()));
}

/// A card frame with the pill radius — used for toasts.
pub fn pill() -> egui::Frame {
    egui::Frame::none()
        .fill(bg_card())
        .stroke(egui::Stroke::new(1.0_f32, stroke_card()))
        .rounding(RADIUS_PILL)
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
}

/// Section label: small, muted, sentence case (no shouting caps).
pub fn caption(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(SIZE_CAPTION + 1.0).color(fg_muted())
}

/// Card title: medium-weight sans.
/// A card's title. Callers pass the English caption (it doubles as the
/// card's id for search and pop-out); it's translated here.
pub fn card_title(text: &str) -> egui::RichText {
    egui::RichText::new(crate::i18n::tr(text)).font(medium(SIZE_CARD_TITLE)).color(fg_primary())
}

pub fn body(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(SIZE_BODY).color(fg_primary())
}

pub fn body_muted(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(SIZE_BODY).color(fg_muted())
}

pub fn headline(text: &str) -> egui::RichText {
    egui::RichText::new(text).font(display(SIZE_HEADLINE)).color(fg_primary())
}

pub fn accent_dot_for(c: Color32) -> egui::RichText {
    egui::RichText::new("●").color(c)
}

/// Size the next slider in a `label · slider · value` row to the room
/// left after the label, so rows never push a card past its column.
/// A 0..1 value shown and typed as a whole percentage ("60%"), so the
/// number reads like the filled share of the rail.
pub fn percent(s: egui::Slider<'_>) -> egui::Slider<'_> {
    s.custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
        .custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0))
}

pub fn fit_slider(ui: &mut egui::Ui) {
    let room = ui.available_width() - 72.0 - ui.spacing().item_spacing.x;
    ui.spacing_mut().slider_width = room.clamp(40.0, 220.0);
}

fn hit_id() -> egui::Id {
    egui::Id::new("rsoverlay-hit-areas")
}

/// Record a visible surface this frame: in VR the laser only catches
/// these (SteamVR intersection mask), so empty space between the
/// wrist's rows or around a panel's rounded card lets it pass through
/// to what's behind.
pub fn mark_hit_area(ctx: &egui::Context, r: egui::Rect) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<egui::Rect>>(hit_id()).push(r));
}

/// This frame's hit areas (points), cleared for the next frame.
pub fn take_hit_areas(ctx: &egui::Context) -> Vec<egui::Rect> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<egui::Rect>>(hit_id())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The theme is global: tests that switch it take turns.
    static GLOBAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn system_follows_the_os_and_saved_keys_round_trip() {
        let _turn = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
        for m in Mode::ALL {
            assert_eq!(Mode::from_key(m.key()), m);
        }
        assert_eq!(Mode::from_key("nonsense"), Mode::System);
        set_mode(Mode::System);
        SYSTEM_LIGHT.store(false, Ordering::Relaxed);
        assert_eq!(effective(), Mode::Amoled, "dark system: AMOLED");
        SYSTEM_LIGHT.store(true, Ordering::Relaxed);
        assert_eq!(effective(), Mode::Light);
        assert_eq!(palette().card, LIGHT.card);
        set_mode(Mode::Dark);
        assert_eq!(effective(), Mode::Dark, "a fixed choice ignores the system");
        set_mode(Mode::System);
    }

    #[test]
    fn theme_files_fill_gaps_from_their_base_and_say_what_is_wrong() {
        let t = parse_theme("ocean", "base = \"light\"\ncard = \"#102030\"\nfg = \"0a0b0c\"").unwrap();
        assert_eq!(t.name, "ocean", "name defaults to the file name");
        assert_eq!(t.palette.card, Color32::from_rgb(0x10, 0x20, 0x30));
        assert_eq!(t.palette.fg, Color32::from_rgb(0x0a, 0x0b, 0x0c));
        assert_eq!(t.palette.root, LIGHT.root, "unset colours come from the base");
        assert!(t.palette.light);
        assert_eq!(parse_theme("x", "name = \"Deep\"").unwrap().name, "Deep");
        assert!(parse_theme("x", "base = \"neon\"").unwrap_err().contains("base"));
        assert!(parse_theme("x", "crad = \"#000000\"").unwrap_err().contains("crad"));
        assert!(parse_theme("x", "card = \"red\"").unwrap_err().contains("#rrggbb"));
        assert!(parse_theme("x", "card = ").is_err(), "broken TOML");
    }

    #[test]
    fn a_saved_theme_file_reads_back_the_same() {
        for t in builtin_themes() {
            let again = parse_theme("f", &theme_file(&t.name, &t.palette)).unwrap();
            assert_eq!(again.palette, t.palette, "{}", t.name);
            assert_eq!(again.name, t.name);
        }
    }

    #[test]
    fn named_themes_save_and_restore_by_name() {
        let _turn = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
        let mid = builtin_themes().into_iter().find(|t| t.name == "Midnight").unwrap();
        set_theme(mid.clone());
        assert_eq!(saved_key(), "custom:Midnight");
        assert_eq!(palette(), mid.palette);
        set_mode(Mode::Dark);
        assert_eq!(saved_key(), "dark");
        apply_saved("custom:Midnight");
        assert_eq!(custom().map(|t| t.name), Some("Midnight".into()));
        apply_saved("custom:Gone");
        assert_eq!(saved_key(), "system", "a missing theme falls back to System");
        set_mode(Mode::System);
    }
}
