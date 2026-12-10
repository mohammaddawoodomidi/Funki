//! Funki's look: six *soft* colour schemes (Lavender, Mint, Sky, Peach, Rose, Sand), each with a
//! dark and a light variant. Backgrounds are gently tinted (never pure black or white) and accents
//! are pastel. Both variants are installed as complete egui styles; the active one follows the
//! user's choice (System / Light / Dark) and is fetched with [`pal`].

use crate::settings::{PaletteId, ThemeMode};
use eframe::egui::{
    self, vec2, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle, Theme, ThemePreference,
    Visuals,
};
use std::sync::atomic::{AtomicU8, Ordering};
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub input: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub warn: Color32,
    pub danger: Color32,
    /// Reward gem and sparkle colours.
    pub gem: Color32,
    pub sparkle: Color32,
    /// Fixed soft colours that identify the two sides of a flashcard everywhere in the app
    /// (front = periwinkle blue, back = apricot). They do not change with the colour scheme.
    pub front: Color32,
    pub back: Color32,
}

fn rgb(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// (accent, background, sidebar, surface, hover, border)
type Base = ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8));

fn base(dark: bool, id: PaletteId) -> Base {
    use PaletteId::*;
    if dark {
        match id {
            Lavender => ((167, 139, 250), (24, 22, 36), (30, 27, 44), (38, 35, 56), (49, 45, 72), (66, 61, 94)),
            Mint => ((110, 206, 170), (18, 28, 27), (22, 35, 33), (30, 45, 43), (40, 60, 57), (56, 80, 76)),
            Sky => ((124, 185, 240), (18, 25, 36), (22, 31, 45), (30, 41, 58), (40, 54, 76), (56, 72, 98)),
            Peach => ((244, 164, 128), (33, 24, 22), (40, 29, 26), (51, 38, 34), (66, 50, 44), (88, 68, 60)),
            Rose => ((240, 142, 172), (34, 22, 28), (41, 27, 34), (53, 36, 45), (68, 48, 60), (90, 64, 80)),
            Sand => ((214, 180, 110), (28, 26, 22), (34, 31, 26), (44, 40, 33), (57, 52, 43), (78, 71, 58)),
        }
    } else {
        match id {
            Lavender => ((126, 104, 222), (246, 243, 252), (252, 250, 255), (253, 252, 255), (240, 236, 250), (226, 220, 243)),
            Mint => ((46, 160, 126), (239, 248, 245), (247, 252, 250), (251, 254, 253), (232, 245, 240), (208, 232, 224)),
            Sky => ((59, 130, 214), (240, 246, 253), (248, 251, 255), (252, 254, 255), (232, 241, 252), (210, 226, 246)),
            Peach => ((222, 115, 70), (254, 246, 240), (255, 251, 247), (255, 253, 251), (252, 239, 229), (244, 224, 210)),
            Rose => ((214, 84, 128), (253, 243, 247), (255, 250, 252), (255, 253, 254), (251, 236, 242), (243, 214, 226)),
            Sand => ((170, 125, 40), (250, 246, 238), (254, 251, 245), (255, 253, 249), (245, 239, 227), (233, 224, 205)),
        }
    }
}

impl Palette {
    pub fn new(dark: bool, id: PaletteId) -> Self {
        let (accent, bg, sidebar, surface, hover, border) = base(dark, id);
        let (accent, bg, sidebar, surface, hover, border) = (rgb(accent), rgb(bg), rgb(sidebar), rgb(surface), rgb(hover), rgb(border));
        if dark {
            let text = Color32::from_rgb(234, 235, 243);
            Palette {
                dark,
                bg,
                sidebar,
                surface,
                surface_hover: hover,
                input: bg.lerp_to_gamma(Color32::BLACK, 0.22),
                border,
                border_strong: border.lerp_to_gamma(text, 0.28),
                text,
                text_dim: Color32::from_rgb(158, 161, 184),
                accent,
                accent_hover: accent.lerp_to_gamma(Color32::WHITE, 0.18),
                accent_text: Color32::from_rgb(26, 24, 38), // dark text on a pastel button
                accent_soft: accent.gamma_multiply(0.22),
                success: Color32::from_rgb(122, 214, 172),
                warn: Color32::from_rgb(240, 198, 112),
                danger: Color32::from_rgb(240, 132, 144),
                gem: Color32::from_rgb(126, 206, 255),
                sparkle: Color32::from_rgb(255, 216, 110),
                front: Color32::from_rgb(140, 178, 238),
                back: Color32::from_rgb(236, 176, 132),
            }
        } else {
            let text = Color32::from_rgb(40, 38, 54);
            Palette {
                dark,
                bg,
                sidebar,
                surface,
                surface_hover: hover,
                input: surface.lerp_to_gamma(bg, 0.5),
                border,
                border_strong: border.lerp_to_gamma(text, 0.25),
                text,
                text_dim: Color32::from_rgb(112, 110, 136),
                accent,
                accent_hover: accent.lerp_to_gamma(Color32::BLACK, 0.12),
                accent_text: Color32::WHITE,
                accent_soft: accent.gamma_multiply(0.16),
                success: Color32::from_rgb(40, 140, 100),
                warn: Color32::from_rgb(190, 118, 20),
                danger: Color32::from_rgb(205, 60, 80),
                gem: Color32::from_rgb(52, 150, 222),
                sparkle: Color32::from_rgb(224, 164, 36),
                front: Color32::from_rgb(74, 112, 190),
                back: Color32::from_rgb(190, 108, 52),
            }
        }
    }

    /// Colour of one side of a card.
    pub fn side(&self, front: bool) -> Color32 {
        if front {
            self.front
        } else {
            self.back
        }
    }

    /// Card face background: the surface colour with a faint tint of the side colour.
    pub fn face_fill(&self, front: bool) -> Color32 {
        self.surface.lerp_to_gamma(self.side(front), if self.dark { 0.10 } else { 0.08 })
    }

    pub fn of(theme: Theme, id: PaletteId) -> Self {
        Self::new(theme == Theme::Dark, id)
    }

    /// A soft per-deck tint (stable for a given deck id) used for card accents.
    pub fn deck_tint(&self, id: Uuid) -> Color32 {
        const DARK: [(u8, u8, u8); 8] =
            [(167, 139, 250), (110, 206, 170), (124, 185, 240), (244, 164, 128), (240, 142, 172), (214, 180, 110), (150, 210, 230), (200, 160, 235)];
        const LIGHT: [(u8, u8, u8); 8] =
            [(126, 104, 222), (46, 160, 126), (59, 130, 214), (222, 115, 70), (214, 84, 128), (170, 125, 40), (40, 150, 175), (150, 100, 200)];
        let idx = (id.as_bytes()[0] as usize + id.as_bytes()[1] as usize) % 8;
        rgb(if self.dark { DARK[idx] } else { LIGHT[idx] })
    }
}

static PALETTE: AtomicU8 = AtomicU8::new(0);

/// Palette of the theme egui is drawing with right now.
pub fn pal(ctx: &egui::Context) -> Palette {
    Palette::of(ctx.theme(), PaletteId::from_index(PALETTE.load(Ordering::Relaxed)))
}

pub fn preference(mode: ThemeMode) -> ThemePreference {
    match mode {
        ThemeMode::System => ThemePreference::System,
        ThemeMode::Light => ThemePreference::Light,
        ThemeMode::Dark => ThemePreference::Dark,
    }
}

/// Install both styles and choose which one is active. Cheap; call again when the user changes
/// the theme or colour scheme in Settings.
pub fn install(ctx: &egui::Context, mode: ThemeMode, id: PaletteId) {
    PALETTE.store(id.index(), Ordering::Relaxed);
    ctx.set_style_of(Theme::Dark, build_style(&Palette::new(true, id)));
    ctx.set_style_of(Theme::Light, build_style(&Palette::new(false, id)));
    ctx.set_theme(preference(mode));
}

fn build_style(p: &Palette) -> Style {
    let mut style = Style::default();

    style.text_styles = [
        (TextStyle::Heading, FontId::new(28.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
    ]
    .into();

    style.spacing.item_spacing = vec2(10.0, 8.0);
    style.spacing.button_padding = vec2(14.0, 7.0);
    style.spacing.interact_size = vec2(40.0, 32.0);
    style.spacing.window_margin = Margin::same(22);
    style.spacing.menu_margin = Margin::same(8);
    // Thin floating scroll bars without a dark track behind them.
    let mut scroll = egui::style::ScrollStyle::floating();
    scroll.bar_width = 8.0;
    scroll.dormant_background_opacity = 0.0;
    scroll.active_background_opacity = 0.0;
    scroll.interact_background_opacity = 0.0;
    style.spacing.scroll = scroll;
    style.interaction.selectable_labels = false; // labels behave like UI, not like a text document

    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.input; // text-edit background
    v.faint_bg_color = p.surface_hover;
    v.code_bg_color = p.input;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(18);
    v.menu_corner_radius = CornerRadius::same(12);
    let shadow_alpha = if p.dark { 130 } else { 40 };
    v.window_shadow = Shadow { offset: [0, 14], blur: 36, spread: 0, color: Color32::from_black_alpha(shadow_alpha) };
    v.popup_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(shadow_alpha) };
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.hyperlink_color = p.accent;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.inactive.bg_fill = p.surface_hover;
    w.inactive.weak_bg_fill = p.surface_hover;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.hovered.bg_fill = p.surface_hover;
    w.hovered.weak_bg_fill = p.surface_hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.open.bg_fill = p.surface_hover;
    w.open.weak_bg_fill = p.surface_hover;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text);

    for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = CornerRadius::same(10);
    }
    style.visuals = v;
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_palette_builds_in_both_variants_with_readable_text() {
        for id in PaletteId::ALL {
            for dark in [true, false] {
                let p = Palette::new(dark, id);
                let _ = build_style(&p);
                let lum = |c: Color32| 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
                assert!((lum(p.text) - lum(p.bg)).abs() > 120.0, "text/background contrast too low for {id:?} dark={dark}");
                assert!((lum(p.accent_text) - lum(p.accent)).abs() > 80.0, "button text contrast too low for {id:?} dark={dark}");
                for side in [p.front, p.back] {
                    assert!((lum(side) - lum(p.surface)).abs() > 90.0, "card side colour too faint for {id:?} dark={dark}");
                }
            }
        }
    }

    #[test]
    fn palette_ids_round_trip_and_tints_are_stable() {
        for id in PaletteId::ALL {
            assert_eq!(PaletteId::from_index(id.index()), id);
        }
        assert_eq!(PaletteId::from_index(200), PaletteId::Lavender);
        let p = Palette::new(true, PaletteId::Mint);
        let id = Uuid::new_v4();
        assert_eq!(p.deck_tint(id), p.deck_tint(id));
    }
}
