// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Soft pastel palettes, fonts and egui styling.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle, Visuals,
};
use funki::core::model::Accent;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    /// Outline of buttons, boxes and sliders: at least 3:1 against every background.
    pub edge: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub pass: Color32,
    pub pass_soft: Color32,
    pub repeat: Color32,
    pub repeat_soft: Color32,
    pub danger: Color32,
    pub shadow: Color32,
    /// Fixed across accents and decks: the front of every card is soft sky blue ...
    pub front: Color32,
    pub front_edge: Color32,
    pub front_label: Color32,
    /// ... and the back is soft butter yellow.
    pub back: Color32,
    pub back_edge: Color32,
    pub back_label: Color32,
}

pub fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h.rem_euclid(360.0) / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// The soft fill and the outline of a deck's colour (`tint` is 1 to `TINTS`; anything else gives
/// the plain surface). Hues are a golden angle apart, so decks next to each other in the list
/// differ clearly. Light and dark themes each get tones that keep the usual text readable.
pub fn deck_tint(p: &Palette, tint: u8) -> (Color32, Color32) {
    if !(1..=funki::core::model::TINTS).contains(&tint) {
        return (p.surface, p.border);
    }
    let hue = (f32::from(tint - 1) * 137.508 + 20.0) % 360.0;
    if p.dark { (hsl(hue, 0.32, 0.17), hsl(hue, 0.30, 0.30)) } else { (hsl(hue, 0.80, 0.965), hsl(hue, 0.42, 0.82)) }
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn hue(accent: Accent) -> f32 {
    match accent {
        Accent::Lavender => 262.0,
        Accent::Sky => 205.0,
        Accent::Mint => 160.0,
        Accent::Peach => 22.0,
        Accent::Rose => 342.0,
        Accent::Periwinkle => 232.0,
        Accent::Aqua => 186.0,
        Accent::Sage => 112.0,
        Accent::Lemon => 50.0,
        Accent::Coral => 8.0,
        Accent::Orchid => 300.0,
    }
}

/// Darken (light mode) or lighten (dark mode) a colour until `fg` reads on it.
fn ensure_contrast(h: f32, s: f32, mut l: f32, fg: Color32, dark: bool, target: f32) -> Color32 {
    let mut c = hsl(h, s, l);
    while contrast(c, fg) < target && (0.05..0.97).contains(&l) {
        l += if dark { 0.01 } else { -0.01 };
        c = hsl(h, s, l);
    }
    c
}

/// The two permanent card colours: (front fill, front edge, front label, back fill, back edge, back label).
fn face_colors(dark: bool) -> [Color32; 6] {
    const SKY: f32 = 205.0;
    const BUTTER: f32 = 46.0;
    if dark {
        let (front, back) = (hsl(SKY, 0.34, 0.20), hsl(BUTTER, 0.32, 0.19));
        [
            front,
            hsl(SKY, 0.35, 0.38),
            ensure_contrast(SKY, 0.75, 0.72, front, true, 5.5),
            back,
            hsl(BUTTER, 0.35, 0.36),
            ensure_contrast(BUTTER, 0.80, 0.72, back, true, 5.5),
        ]
    } else {
        let (front, back) = (hsl(SKY, 0.85, 0.955), hsl(BUTTER, 0.95, 0.925));
        [
            front,
            hsl(SKY, 0.55, 0.72),
            ensure_contrast(SKY, 0.70, 0.45, front, false, 5.5),
            back,
            hsl(BUTTER - 2.0, 0.65, 0.62),
            ensure_contrast(36.0, 0.80, 0.40, back, false, 5.5),
        ]
    }
}

/// `a` moved `t` of the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn palette(accent: Accent, dark: bool) -> Palette {
    let mut p = base_palette(accent, dark);
    // The outline is the text colour faded just enough to still stand out from every surface.
    let mut t = 0.30;
    while t < 1.0 {
        let edge = mix(p.bg, p.text, t);
        if [p.bg, p.surface, p.raised, p.accent_soft].iter().all(|&b| contrast(edge, b) >= 3.2) {
            p.edge = edge;
            break;
        }
        t += 0.02;
    }
    p
}

fn base_palette(accent: Accent, dark: bool) -> Palette {
    let [front, front_edge, front_label, back, back_edge, back_label] = face_colors(dark);
    let h = hue(accent);
    if dark {
        let bg = hsl(h, 0.22, 0.105);
        let text = hsl(h, 0.25, 0.92);
        let raised = hsl(h, 0.18, 0.185);
        Palette {
            dark,
            bg,
            surface: hsl(h, 0.20, 0.145),
            raised,
            border: hsl(h, 0.15, 0.26),
            edge: Color32::TRANSPARENT,
            text,
            muted: hsl(h, 0.12, 0.68),
            // Pastel fill with dark text on top.
            accent: ensure_contrast(h, 0.62, 0.70, bg, true, 7.0),
            on_accent: bg,
            accent_soft: hsl(h, 0.30, 0.23),
            accent_text: ensure_contrast(h, 0.70, 0.76, raised, true, 7.0),
            pass: hsl(152.0, 0.50, 0.68),
            pass_soft: hsl(152.0, 0.26, 0.20),
            repeat: hsl(28.0, 0.85, 0.72),
            repeat_soft: hsl(28.0, 0.34, 0.21),
            danger: hsl(2.0, 0.85, 0.74),
            shadow: Color32::from_black_alpha(110),
            front, front_edge, front_label, back, back_edge, back_label,
        }
    } else {
        let white = Color32::WHITE;
        let bg = hsl(h, 0.45, 0.965);
        let surface = hsl(h, 0.40, 0.99);
        Palette {
            dark,
            bg,
            surface,
            raised: hsl(h, 0.38, 0.935),
            border: hsl(h, 0.28, 0.875),
            edge: Color32::TRANSPARENT,
            text: hsl(h, 0.30, 0.17),
            muted: hsl(h, 0.14, 0.38),
            accent: ensure_contrast(h, 0.52, 0.62, white, false, 4.6),
            on_accent: white,
            accent_soft: hsl(h, 0.72, 0.925),
            accent_text: ensure_contrast(h, 0.55, 0.50, hsl(h, 0.72, 0.925), false, 6.0),
            pass: hsl(152.0, 0.55, 0.26),
            pass_soft: hsl(150.0, 0.50, 0.89),
            repeat: hsl(24.0, 0.75, 0.32),
            repeat_soft: hsl(34.0, 0.90, 0.90),
            danger: hsl(2.0, 0.65, 0.42),
            shadow: Color32::from_black_alpha(26),
            front, front_edge, front_label, back, back_edge, back_label,
        }
    }
}

/// Colour of the n-th gem tier (one tier per filled jar).
pub fn gem_color(tier: u64) -> Color32 {
    const HUES: [(f32, f32, f32); 6] = [
        (265.0, 0.62, 0.70),
        (213.0, 0.74, 0.66),
        (150.0, 0.55, 0.56),
        (38.0, 0.88, 0.60),
        (350.0, 0.72, 0.66),
        (186.0, 0.68, 0.56),
    ];
    let (h, s, l) = HUES[(tier % 6) as usize];
    hsl(h, s, l)
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
/// The fonts built into the program (also used to draw text inside SVG pictures).
pub static INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.otf");
pub static INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-Bold.otf");
pub static VAZIR_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Vazirmatn-Regular.ttf");
pub static VAZIR_BOLD: &[u8] = include_bytes!("../../assets/fonts/Vazirmatn-Bold.ttf");

/// The rounded face used for the credit at the bottom of the side bar.
pub fn footer() -> FontFamily {
    FontFamily::Name("footer".into())
}

pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn install_fonts(ctx: &egui::Context, extras: &[(String, Arc<FontData>)]) {
    let mut fonts = FontDefinitions::default();
    let extra_names: Vec<String> = extras.iter().map(|(n, d)| { fonts.font_data.insert(n.clone(), d.clone()); n.clone() }).collect();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", INTER_REGULAR);
    add("inter-bold", INTER_BOLD);
    // Persian / Arabic script. The text shaper joins letters and handles right-to-left runs.
    add("vazir", VAZIR_REGULAR);
    add("vazir-bold", VAZIR_BOLD);
    add("icons", include_bytes!("../../assets/fonts/funki-icons.ttf"));
    add("nunito-bold", include_bytes!("../../assets/fonts/Nunito-Bold.ttf"));

    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let with_defaults = |first: &[&str], rest: &[String]| -> Vec<String> {
        first.iter().map(|s| (*s).to_owned()).chain(rest.iter().cloned()).collect()
    };
    // Installed system fonts come last: they only fill gaps.
    let tail = |mut v: Vec<String>| { v.extend(extra_names.iter().cloned()); v };
    fonts.families.insert(FontFamily::Proportional, tail(with_defaults(&["inter", "vazir"], &defaults)));
    fonts.families.insert(FontFamily::Monospace, tail(with_defaults(&[], &mono).into_iter().chain(["vazir".to_owned()]).collect()));
    fonts.families.insert(bold(), tail(with_defaults(&["inter-bold", "vazir-bold"], &defaults)));
    fonts.families.insert(icons(), vec!["icons".to_owned()]);
    fonts.families.insert(footer(), tail(with_defaults(&["nunito-bold"], &defaults)));
    ctx.set_fonts(fonts);
}

/// What the size setting's 100% means: the interface is drawn at 95% of its design size, which
/// is what the app used to call 95%. The setting still reads 100% by default.
pub const BASE_SCALE: f32 = 0.95;

pub fn apply(ctx: &egui::Context, p: &Palette, zoom: f32) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.raised; // text boxes
    v.faint_bg_color = p.raised;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(18);
    v.menu_corner_radius = CornerRadius::same(12);
    v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: p.shadow };
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent_text;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.5, p.accent);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);
    let radius = CornerRadius::same(10);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (state, fill, stroke) in [
        (&mut w.inactive, p.raised, p.edge),
        (&mut w.hovered, p.accent_soft, p.accent),
        (&mut w.active, p.accent_soft, p.accent),
        (&mut w.open, p.accent_soft, p.accent),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, p.text);
    }
    for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    // Boxes, rails and drop-downs get a clear outline; the rail and check boxes a slightly deeper fill.
    w.inactive.bg_fill = mix(p.raised, p.edge, 0.22);
    w.hovered.bg_fill = mix(p.accent_soft, p.edge, 0.15);
    w.active.bg_fill = mix(p.accent_soft, p.edge, 0.25);
    ctx.set_visuals(v);

    // Mouse-wheel notches move about three times as far as egui's default.
    ctx.options_mut(|o| o.input_options.line_scroll_speed = 140.0);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(14.0, 9.0);
        s.spacing.window_margin = Margin::same(20);
        s.spacing.interact_size.y = 36.0;
        s.spacing.icon_width = 20.0;
        s.spacing.icon_width_inner = 11.0;
        s.spacing.icon_spacing = 8.0;
        // Solid bars reserve their own lane, so nothing is ever hidden underneath them.
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 10.0;
        s.spacing.scroll.bar_inner_margin = 6.0;
        s.spacing.scroll.bar_outer_margin = 2.0;
        s.spacing.scroll.handle_min_length = 28.0;
        s.scroll_animation = egui::style::ScrollAnimation::duration(0.06);
        // The first layout pass of a window or dialog uses this size; the default
        // (600 x 400) would cut tall dialogs short.
        s.spacing.default_area_size = egui::vec2(600.0, 4000.0);
        s.text_styles = [
            (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(15.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(15.5, bold())),
            (TextStyle::Heading, FontId::new(28.0, bold())),
            (TextStyle::Monospace, FontId::new(14.5, FontFamily::Monospace)),
        ]
        .into();
    });
    ctx.set_zoom_factor(zoom * BASE_SCALE);
}

/// Scroll bars for text that is centred in a card. The lane is always reserved (so the text never
/// shifts or re-wraps when a bar appears, which would make the layout flip back and forth), a
/// matching margin on the other side keeps the text centred, and the bar never widens over it.
pub fn card_scroll_style() -> egui::style::ScrollStyle {
    let mut st = egui::style::ScrollStyle::thin();
    st.bar_width = 8.0;
    st.floating_allocated_width = 8.0;
    st.floating_width = 8.0;
    st.content_margin = Margin { left: 8, right: 0, top: 0, bottom: 0 };
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_colours_keep_text_readable_and_differ() {
        for accent in Accent::ALL {
            for dark in [false, true] {
                let p = palette(accent, dark);
                let mut fills = Vec::new();
                for tint in 1..=funki::core::model::TINTS {
                    let (fill, line) = deck_tint(&p, tint);
                    for (name, fg, min) in [("text", p.text, 7.0), ("muted", p.muted, 4.5), ("accent text", p.accent_text, 4.5)] {
                        let ratio = contrast(fg, fill);
                        assert!(ratio >= min, "{name} on deck colour {tint} ({accent:?} dark={dark}): {ratio:.2}");
                    }
                    assert!(contrast(p.on_accent, p.accent) >= 4.5);
                    assert!(fill != line && fill != p.bg, "the card must stand out from the page");
                    fills.push(fill);
                }
                fills.sort_by_key(|c| (c.r(), c.g(), c.b()));
                fills.dedup();
                assert_eq!(fills.len(), funki::core::model::TINTS as usize, "all colours differ");
            }
        }
        assert_eq!(deck_tint(&palette(Accent::ALL[0], false), 0).0, palette(Accent::ALL[0], false).surface);
    }

    #[test]
    fn every_palette_is_readable() {
        for accent in Accent::ALL {
            for dark in [false, true] {
                let p = palette(accent, dark);
                let name = format!("{accent:?} dark={dark}");
                let checks = [
                    ("text on bg", p.text, p.bg, 7.0),
                    ("text on surface", p.text, p.surface, 7.0),
                    ("muted on bg", p.muted, p.bg, 4.5),
                    ("muted on surface", p.muted, p.surface, 4.5),
                    ("label on accent button", p.on_accent, p.accent, 4.5),
                    ("accent text on soft", p.accent_text, p.accent_soft, 4.5),
                    ("pass on soft", p.pass, p.pass_soft, 4.5),
                    ("repeat on soft", p.repeat, p.repeat_soft, 4.5),
                    ("danger on surface", p.danger, p.surface, 4.5),
                    ("text on raised", p.text, p.raised, 7.0),
                    ("outline on bg", p.edge, p.bg, 3.0),
                    ("outline on surface", p.edge, p.surface, 3.0),
                    ("outline on raised", p.edge, p.raised, 3.0),
                    ("outline on accent soft", p.edge, p.accent_soft, 3.0),
                    ("text on accent soft", p.text, p.accent_soft, 7.0),
                    ("text on front", p.text, p.front, 7.0),
                    ("text on back", p.text, p.back, 7.0),
                    ("muted on front", p.muted, p.front, 4.5),
                    ("muted on back", p.muted, p.back, 4.5),
                    ("front label", p.front_label, p.front, 4.5),
                    ("back label", p.back_label, p.back, 4.5),
                ];
                assert!(contrast(p.front, p.back) < 1.3, "{name}: the two card colours should be equally soft");
                assert_ne!(p.front, p.back);
                for (what, fg, bg, min) in checks {
                    let c = contrast(fg, bg);
                    assert!(c >= min, "{name}: {what} contrast {c:.2} < {min}");
                }
            }
        }
    }
}
