//! Visual identity: light/dark palettes, egui visuals, and fonts loaded from
//! the system at runtime (zero bytes added to the binary).

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, Theme, Visuals,
    epaint::text::FontTweak,
};
use sizesight_core::categories::Category;
use std::sync::Arc;

/// Segoe Fluent Icons / Segoe MDL2 Assets code points.
pub mod icon {
    pub const BACK: &str = "\u{E72B}";
    pub const FORWARD: &str = "\u{E72A}";
    pub const UP: &str = "\u{E74A}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SEARCH: &str = "\u{E721}";
    pub const DELETE: &str = "\u{E74D}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const FOLDER_OPEN: &str = "\u{E838}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const USB: &str = "\u{E88E}";
    pub const NETWORK: &str = "\u{E8CE}";
    pub const HOME: &str = "\u{E80F}";
    pub const SIDEBAR: &str = "\u{E8A0}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const CHEVRON: &str = "\u{E76C}";
    pub const CANCEL: &str = "\u{E711}";
    pub const ADD: &str = "\u{E710}";
    pub const REMOVE: &str = "\u{E738}";
    pub const CHECK: &str = "\u{E73E}";
    pub const BASKET: &str = "\u{E7BF}";
    pub const INFO: &str = "\u{E946}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const COPY: &str = "\u{E8C8}";
    pub const BRIGHTNESS: &str = "\u{E706}";
    pub const MOON: &str = "\u{E708}";
    pub const SYSTEM: &str = "\u{E770}";
    pub const BOLT: &str = "\u{E945}";
    pub const FILE: &str = "\u{E7C3}";
}

pub const ICON_FAMILY: &str = "icons";
pub const SEMIBOLD_FAMILY: &str = "semibold";

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_FAMILY.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD_FAMILY.into()))
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub danger: Color32,
    pub success: Color32,
    /// Treemap canvas background.
    pub canvas: Color32,
    /// Directory frame fill by depth (cycled).
    pub dir_frames: [Color32; 4],
    pub dir_header_text: Color32,
    pub rest: Color32,
    categories: [Color32; 11],
}

impl Palette {
    pub fn category(&self, c: Category) -> Color32 {
        self.categories[c as usize]
    }
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub static LIGHT: Palette = Palette {
    dark: false,
    bg: hex(0xF6F7FB),
    surface: hex(0xFFFFFF),
    surface2: hex(0xEEF0F6),
    border: hex(0xDCDFE8),
    text: hex(0x1B1E28),
    text_weak: hex(0x6B7083),
    accent: hex(0x5B5BD6),
    accent_soft: hex(0xE4E4FB),
    danger: hex(0xD93A3A),
    success: hex(0x1E9E62),
    canvas: hex(0xE6E8F0),
    dir_frames: [hex(0xD5D9E6), hex(0xC9CEDE), hex(0xD9DCE8), hex(0xCDD2E0)],
    dir_header_text: hex(0x2B2F3D),
    rest: hex(0xB9BECD),
    categories: [
        hex(0xB3B8D4), // folder (unexpanded)
        hex(0x9B7BEA), // video
        hex(0xE879A8), // image
        hex(0xF2B35A), // audio
        hex(0xF29261), // archive
        hex(0x6BA6F2), // document
        hex(0x4FC1B3), // code
        hex(0x6CC780), // executable
        hex(0xEC7A7A), // disk image
        hex(0x8C97AD), // system
        hex(0xA9B3C6), // other
    ],
};

pub static DARK: Palette = Palette {
    dark: true,
    bg: hex(0x15161C),
    surface: hex(0x1E2029),
    surface2: hex(0x262935),
    border: hex(0x313544),
    text: hex(0xE8EAF2),
    text_weak: hex(0x989DB2),
    accent: hex(0x8B8CFF),
    accent_soft: hex(0x2E2F57),
    danger: hex(0xFF6B6B),
    success: hex(0x4FD69C),
    canvas: hex(0x101116),
    dir_frames: [hex(0x2A2D3A), hex(0x323646), hex(0x2D3040), hex(0x363A4B)],
    dir_header_text: hex(0xC9CCDA),
    rest: hex(0x4A4F62),
    categories: [
        hex(0x4C5274), // folder (unexpanded)
        hex(0x8566D6), // video
        hex(0xC85B8C), // image
        hex(0xCB9442), // audio
        hex(0xC9744A), // archive
        hex(0x4F86CF), // document
        hex(0x369E92), // code
        hex(0x4FA663), // executable
        hex(0xC75A5A), // disk image
        hex(0x5F6880), // system
        hex(0x737D93), // other
    ],
};

pub fn palette(ctx: &egui::Context) -> &'static Palette {
    match ctx.theme() {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// Installs fonts and visuals for both themes.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_visuals_of(Theme::Light, visuals(&LIGHT));
    ctx.set_visuals_of(Theme::Dark, visuals(&DARK));
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.window_margin = Margin::same(16);
        s.spacing.scroll.floating = true;
        s.interaction.selectable_labels = false;
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(14.0));
        s.text_styles.insert(Button, FontId::proportional(14.0));
        s.text_styles.insert(Small, FontId::proportional(12.0));
        s.text_styles.insert(Heading, FontId::new(22.0, FontFamily::Name(SEMIBOLD_FAMILY.into())));
        s.text_styles.insert(Monospace, FontId::monospace(13.0));
    });
}

fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface2;
    v.faint_bg_color = p.surface2;
    v.text_edit_bg_color = Some(p.surface);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow =
        Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if p.dark { 110 } else { 40 }) };
    v.popup_shadow =
        Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.dark { 90 } else { 30 }) };
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.override_text_color = None;
    v.warn_fg_color = hex(0xE0A030);
    v.error_fg_color = p.danger;

    let r = CornerRadius::same(7);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = p.surface2;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = r;

    w.hovered.bg_fill = p.surface2;
    w.hovered.weak_bg_fill = p.surface2;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.surface2;
    w.open.weak_bg_fill = p.surface2;
    w.open.corner_radius = r;
    v
}

fn install_fonts(ctx: &egui::Context) {
    let dir = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let load =
        |names: &[&str]| -> Option<Vec<u8>> { names.iter().find_map(|n| std::fs::read(format!("{dir}\\{n}")).ok()) };
    let mut fonts = FontDefinitions::empty();
    let mut prop: Vec<String> = Vec::new();
    let mut mono: Vec<String> = Vec::new();
    let mut semi: Vec<String> = Vec::new();
    let mut icons: Vec<String> = Vec::new();

    let add = |fonts: &mut FontDefinitions, key: &str, data: Vec<u8>, index: u32, tweak: FontTweak| {
        let mut fd = FontData::from_owned(data);
        fd.index = index;
        fd.tweak = tweak;
        fonts.font_data.insert(key.to_string(), Arc::new(fd));
    };

    if let Some(d) = load(&["segoeui.ttf", "arial.ttf", "tahoma.ttf"]) {
        add(&mut fonts, "ui", d, 0, FontTweak::default());
        prop.push("ui".into());
        mono.push("ui".into());
    }
    if let Some(d) = load(&["seguisb.ttf", "segoeuib.ttf"]) {
        add(&mut fonts, "ui-semibold", d, 0, FontTweak::default());
        semi.push("ui-semibold".into());
    }
    if let Some(d) = load(&["CascadiaMono.ttf", "consola.ttf", "cour.ttf"]) {
        add(&mut fonts, "mono", d, 0, FontTweak::default());
        mono.insert(0, "mono".into());
    }
    if let Some(d) = load(&["SegoeIcons.ttf", "segmdl2.ttf"]) {
        // Icon glyphs sit a bit high relative to Segoe UI text.
        let tweak = FontTweak { y_offset_factor: 0.10, ..Default::default() };
        add(&mut fonts, "icons", d, 0, tweak);
        icons.push("icons".into());
    }
    // Fallbacks for symbols and CJK file names.
    for (key, files, idx) in
        [("symbols", &["seguisym.ttf"][..], 0), ("cjk", &["msyh.ttc", "YuGothM.ttc", "malgun.ttf"][..], 0)]
    {
        if let Some(d) = load(files) {
            add(&mut fonts, key, d, idx, FontTweak::default());
            prop.push(key.into());
            mono.push(key.into());
        }
    }
    if prop.is_empty() {
        // No system fonts found (non-Windows build): keep egui defaults if available.
        return;
    }
    let mut semi_full = semi.clone();
    semi_full.extend(prop.iter().cloned());
    let mut icons_full = icons.clone();
    icons_full.extend(prop.iter().cloned());
    // Icons also resolve inside normal text, after the main font.
    let mut prop_full = prop.clone();
    prop_full.insert(1.min(prop_full.len()), "icons".into());
    prop_full.retain(|k| fonts.font_data.contains_key(k));
    fonts.families.insert(FontFamily::Proportional, prop_full);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts.families.insert(FontFamily::Name(SEMIBOLD_FAMILY.into()), semi_full);
    fonts.families.insert(FontFamily::Name(ICON_FAMILY.into()), icons_full);
    ctx.set_fonts(fonts);
}

/// Mixes two colors (t = 0 → a, 1 → b).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn lighten(c: Color32, t: f32) -> Color32 {
    mix(c, Color32::WHITE, t)
}
pub fn darken(c: Color32, t: f32) -> Color32 {
    mix(c, Color32::BLACK, t)
}

/// Readable text color on top of `bg`.
pub fn on_color(bg: Color32) -> Color32 {
    let lum = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if lum > 150.0 { Color32::from_rgb(0x1A, 0x1C, 0x24) } else { Color32::from_rgb(0xF7, 0xF8, 0xFC) }
}
