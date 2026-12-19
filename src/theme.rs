//! A macOS look for egui, on Material 3's color roles. A tonal scheme is derived
//! from the macOS accent color for both the light and the dark system appearance
//! (eframe follows the system's choice): true grays for surfaces, the accent only
//! for actions and selection, and the text in SF Pro when the system has it.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Rgba, Shadow, Stroke, TextStyle, Theme, Vec2,
    epaint::text::{Blob, FontTweak, VariationCoords},
    style::ScrollStyle,
};
use std::sync::Arc;

/// The color roles of a Material 3 scheme that this app uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scheme {
    pub dark: bool,
    pub primary: Color32,
    pub on_primary: Color32,
    pub secondary_container: Color32,
    pub surface: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub scrim: Color32,
    /// Card borders, separators and table rules: a translucent line that reads
    /// the same on every surface.
    pub hairline: Color32,
}

/// macOS accent colors (System Settings > Appearance), by `AppleAccentColor`.
const BLUE: Color32 = Color32::from_rgb(0x00, 0x7a, 0xff);
const ACCENTS: [(i32, Color32); 8] = [
    (-1, Color32::from_rgb(0x8c, 0x8c, 0x8c)), // graphite
    (0, Color32::from_rgb(0xff, 0x52, 0x57)),  // red
    (1, Color32::from_rgb(0xf7, 0x82, 0x1b)),  // orange
    (2, Color32::from_rgb(0xff, 0xc6, 0x00)),  // yellow
    (3, Color32::from_rgb(0x62, 0xba, 0x46)),  // green
    (4, BLUE),
    (5, Color32::from_rgb(0xa5, 0x50, 0xa7)), // purple
    (6, Color32::from_rgb(0xf7, 0x4f, 0x9e)), // pink
];

/// The accent color set in macOS, or blue (the "multicolor" default, and other systems).
// shortcut: read once at start; a change in System Settings shows after a relaunch.
pub fn system_accent() -> Color32 {
    let out = std::process::Command::new("defaults").args(["read", "-g", "AppleAccentColor"]).output();
    let value = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    accent_from_defaults(value.as_deref())
}

fn accent_from_defaults(value: Option<&str>) -> Color32 {
    let n = value.and_then(|v| v.parse::<i32>().ok());
    ACCENTS.iter().find(|(k, _)| Some(*k) == n).map_or(BLUE, |(_, c)| *c)
}

impl Scheme {
    pub fn new(seed: Color32, dark: bool) -> Self {
        let (_, c, h) = oklch(seed);
        // Graphite stays gray: the primary keeps the seed's own chroma.
        let primary = |t| tone(t, h, c.min(0.19));
        // Surfaces are macOS grays: a tint of the accent this faint reads as warmth, not color.
        let neutral = |t| tone(t, h, (c / 40.0).min(0.004));
        let variant = |t| tone(t, h, (c / 20.0).min(0.008));
        let red = |t| tone(t, 27.0, 0.22);
        let amber = |t| tone(t, 70.0, 0.17);
        // Material's tone pairs: tone 40 on light surfaces, tone 80 on dark ones.
        let pick = |light: f32, dark_t: f32| if dark { dark_t } else { light };
        Self {
            dark,
            primary: primary(pick(40.0, 80.0)),
            on_primary: primary(pick(100.0, 20.0)),
            // Selection is a gray highlight, as in a macOS sidebar; the accent marks its icon.
            secondary_container: neutral(pick(89.0, 26.0)),
            // Content, cards, sidebar, dialogs and tracks, from back to front.
            surface: neutral(pick(97.0, 9.0)),
            surface_container_low: neutral(pick(100.0, 13.0)),
            surface_container: neutral(pick(94.0, 14.0)),
            surface_container_high: neutral(pick(100.0, 18.0)),
            surface_container_highest: neutral(pick(91.0, 22.0)),
            on_surface: neutral(pick(10.0, 92.0)),
            on_surface_variant: variant(pick(42.0, 74.0)),
            outline: variant(pick(62.0, 50.0)),
            outline_variant: variant(pick(88.0, 24.0)),
            // Close to Apple's system colors, toned to stay readable as text.
            warning: amber(pick(47.0, 80.0)),
            error: red(pick(46.0, 70.0)),
            scrim: Color32::from_black_alpha(if dark { 140 } else { 90 }),
            hairline: if dark { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(20) },
        }
    }

    /// The scheme of the current appearance, as `install` stored it.
    pub fn of(ui: &egui::Ui) -> Self {
        let dark = ui.visuals().dark_mode;
        ui.ctx().data(|d| d.get_temp::<[Scheme; 2]>(egui::Id::NULL)).map_or_else(|| Self::new(BLUE, dark), |s| s[dark as usize])
    }
}

/// Puts the Material look on every widget, for both appearances, and loads the fonts.
pub fn install(ctx: &egui::Context) {
    install_with(ctx, system_accent());
}

pub fn install_with(ctx: &egui::Context, seed: Color32) {
    let schemes = [Scheme::new(seed, false), Scheme::new(seed, true)];
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, schemes));
    install_fonts(ctx);
    for (theme, s) in [(Theme::Light, schemes[0]), (Theme::Dark, schemes[1])] {
        ctx.style_mut_of(theme, |style| apply(style, &s));
    }
}

/// Ocho matices con orden fijo, validados por pares vecinos para daltonismo. Claro y oscuro se eligieron por separado.
const HUES: [[u32; 8]; 2] = [
    [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647],
    [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263],
];

impl Scheme {
    /// Color de un cuadro del mapa; sin matiz es gris, para lo que es de macOS.
    pub fn hue(&self, slot: Option<u8>) -> Color32 {
        let Some(slot) = slot else { return self.outline };
        let [_, r, g, b] = HUES[self.dark as usize][slot as usize % 8].to_be_bytes();
        Color32::from_rgb(r, g, b)
    }
}

/// Blanco o negro, el que mejor se lea encima. Siempre supera 4.5:1.
pub fn ink(fill: Color32) -> Color32 {
    if contrast(fill, Color32::WHITE) > contrast(fill, Color32::BLACK) { Color32::WHITE } else { Color32::BLACK }
}

/// WCAG contrast ratio between two opaque colors.
fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let l = Rgba::from(c);
        0.2126 * l.r() + 0.7152 * l.g() + 0.0722 * l.b()
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    for name in ["medium", "semibold"] {
        fonts.families.insert(FontFamily::Name(name.into()), proportional.clone());
    }
    // Not bundled: SF Pro is read from the system, so other systems keep egui's fonts.
    if let Some(blob) = system_font("SFNS.ttf") {
        for (name, family, weight) in [
            ("sf", FontFamily::Proportional, 400.0),
            ("sf-medium", FontFamily::Name("medium".into()), 510.0),
            ("sf-semibold", FontFamily::Name("semibold".into()), 590.0),
        ] {
            let tweak = FontTweak { coords: VariationCoords::new([(b"wght", weight)]), ..Default::default() };
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_blob(blob.clone(), 0).tweak(tweak)));
            fonts.families.entry(family).or_default().insert(0, name.into());
        }
    }
    // Hay carpetas con nombres en chino o japonés: sin esta fuente saldrían cuadros vacíos.
    if let Some(blob) = system_font("Hiragino Sans GB.ttc") {
        fonts.font_data.insert("cjk".into(), Arc::new(FontData::from_blob(blob, 0)));
        for list in fonts.families.values_mut() {
            list.push("cjk".into());
        }
    }
    ctx.set_fonts(fonts);
}

/// Se mapea en vez de leerse: son decenas de MB y solo se usan unas pocas letras.
fn system_font(name: &str) -> Option<Blob> {
    let file = std::fs::File::open(std::path::Path::new("/System/Library/Fonts").join(name)).ok()?;
    // SAFETY: el volumen de sistema está sellado; nadie puede cambiar el archivo mientras está mapeado.
    Some(Arc::new(unsafe { memmap2::Mmap::map(&file) }.ok()?))
}

/// `over` painted at `alpha` on `base`: Material's state layers.
pub fn layer(base: Color32, over: Color32, alpha: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * alpha).round() as u8;
    Color32::from_rgb(mix(base.r(), over.r()), mix(base.g(), over.g()), mix(base.b(), over.b()))
}

fn apply(style: &mut egui::Style, s: &Scheme) {
    style.text_styles = [
        (TextStyle::Heading, semibold(20.0)),
        (TextStyle::Body, FontId::proportional(13.0)),
        (TextStyle::Button, medium(13.0)),
        (TextStyle::Small, FontId::proportional(11.0)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();
    style.animation_time = 0.18;

    let sp = &mut style.spacing;
    sp.item_spacing = Vec2::new(8.0, 6.0);
    sp.button_padding = Vec2::new(12.0, 5.0);
    sp.interact_size = Vec2::new(40.0, 28.0);
    sp.window_margin = Margin::same(24);
    sp.menu_margin = Margin::same(6);
    sp.indent = 16.0;
    sp.scroll = ScrollStyle::floating();

    let v = &mut style.visuals;
    v.dark_mode = s.dark;
    v.panel_fill = s.surface;
    v.window_fill = s.surface_container_high;
    v.window_stroke = Stroke::NONE;
    v.window_corner_radius = CornerRadius::same(14);
    let shadow = Color32::from_black_alpha(if s.dark { 130 } else { 46 });
    v.window_shadow = Shadow { offset: [0, 12], blur: 36, spread: 0, color: shadow };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: shadow };
    v.menu_corner_radius = CornerRadius::same(8);
    v.faint_bg_color = s.surface_container_low;
    v.extreme_bg_color = s.surface_container_highest;
    v.text_edit_bg_color = Some(s.surface_container_highest);
    v.hyperlink_color = s.primary;
    v.warn_fg_color = s.warning;
    v.error_fg_color = s.error;
    v.weak_text_color = Some(s.on_surface_variant);
    v.override_text_color = None;
    // Selected text takes the accent, as on macOS.
    v.selection.bg_fill = layer(s.surface, s.primary, if s.dark { 0.35 } else { 0.22 });
    v.selection.stroke = Stroke::new(1.0, s.on_surface);
    v.text_cursor.stroke = Stroke::new(2.0, s.primary);
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;

    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = s.surface;
    w.noninteractive.weak_bg_fill = s.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, s.outline_variant);
    w.noninteractive.fg_stroke = Stroke::new(1.0, s.on_surface);
    w.noninteractive.corner_radius = radius;
    let rest = s.surface_container_high;
    for (state, alpha) in [(&mut w.inactive, 0.0), (&mut w.hovered, 0.08), (&mut w.active, 0.12), (&mut w.open, 0.08)] {
        state.weak_bg_fill = layer(rest, s.on_surface, alpha);
        state.bg_fill = layer(s.surface_container_highest, s.on_surface, alpha);
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.5, s.on_surface);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    // Keyboard focus and text fields in use show the accent, as on macOS.
    w.active.bg_stroke = Stroke::new(1.5, s.primary);
    w.hovered.bg_stroke = Stroke::new(1.0, s.outline_variant);
}

/// Material "tone" (CIE L*, 0 to 100) at an OKLCH hue and chroma; the chroma is
/// reduced until the color fits in sRGB.
fn tone(t: f32, hue: f32, chroma: f32) -> Color32 {
    let y = if t > 8.0 { ((t + 16.0) / 116.0).powi(3) } else { t / 903.3 };
    let l = y.cbrt();
    let rgb = |c: f32| {
        let (a, b) = (c * hue.to_radians().cos(), c * hue.to_radians().sin());
        linear_from_oklab(l, a, b)
    };
    let fits = |c: f32| rgb(c).iter().all(|v| (-1e-4..=1.0 + 1e-4).contains(v));
    let (mut lo, mut hi) = (0.0, chroma);
    if fits(hi) {
        lo = hi;
    } else {
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) { lo = mid } else { hi = mid }
        }
    }
    let [r, g, b] = rgb(lo).map(|v| v.clamp(0.0, 1.0));
    Color32::from(Rgba::from_rgb(r, g, b))
}

/// sRGB color to OKLCH (lightness, chroma, hue in degrees).
fn oklch(c: Color32) -> (f32, f32, f32) {
    let lin = Rgba::from(c);
    let (r, g, b) = (lin.r(), lin.g(), lin.b());
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let ok_l = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let ok_a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let ok_b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (ok_l, ok_a.hypot(ok_b), ok_b.atan2(ok_a).to_degrees().rem_euclid(360.0))
}

fn linear_from_oklab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_texto_se_lee_sobre_cualquier_cuadro() {
        for dark in [false, true] {
            let s = Scheme::new(BLUE, dark);
            assert!(contrast(s.on_surface, s.surface) >= 4.5 && contrast(s.on_surface_variant, s.surface_container_low) >= 4.5);
            assert!(contrast(s.warning, s.surface_container_low) >= 4.5, "{}", contrast(s.warning, s.surface_container_low));
            for slot in (0..8).map(Some).chain([None]) {
                for alpha in [0.3, 0.55, 1.0] {
                    let fill = layer(s.surface, s.hue(slot), alpha);
                    assert!(contrast(fill, ink(fill)) >= 4.5);
                }
            }
        }
    }
}
