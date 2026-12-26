// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Small reusable pieces: buttons, bars, the gem and the jar.

use super::theme::{self, Palette};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui, Vec2,
    text::{LayoutJob, TextFormat},
};

pub fn icon_text(glyph: &str, size: f32) -> RichText {
    RichText::new(glyph).font(FontId::new(size, theme::icons()))
}

pub fn bold_text(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, theme::bold()))
}

/// An icon followed by a sentence in the normal font (for notes and warnings).
pub fn note(glyph: &str, text: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(glyph, 0.0, TextFormat { font_id: FontId::new(size + 1.0, theme::icons()), color, valign: Align::Center, ..Default::default() });
    job.append(text, 8.0, TextFormat { font_id: FontId::proportional(size), color, valign: Align::Center, ..Default::default() });
    job
}

/// An icon followed by a label, laid out as one string of text.
pub fn icon_label(glyph: &str, label: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let icon_format = TextFormat {
        font_id: FontId::new(size + 1.0, theme::icons()),
        color,
        valign: Align::Center,
        ..Default::default()
    };
    job.append(glyph, 0.0, icon_format);
    if !label.is_empty() {
        job.append(
            label,
            8.0,
            TextFormat {
                font_id: FontId::new(size, theme::bold()),
                color,
                valign: Align::Center,
                ..Default::default()
            },
        );
    }
    job
}

fn make_button(
    ui: &mut Ui,
    glyph: &str,
    label: &str,
    fg: Color32,
    fill: Color32,
    stroke: Stroke,
    min: Vec2,
) -> Response {
    ui.add(
        egui::Button::new(icon_label(glyph, label, 15.5, fg))
            .fill(fill)
            .stroke(stroke)
            .min_size(min)
            .corner_radius(CornerRadius::same(12)),
    )
}

pub fn primary(ui: &mut Ui, p: &Palette, glyph: &str, label: &str) -> Response {
    make_button(ui, glyph, label, p.on_accent, p.accent, Stroke::new(1.0, theme::mix(p.accent, p.text, 0.35)), Vec2::new(0.0, 40.0))
}

pub fn soft(ui: &mut Ui, p: &Palette, glyph: &str, label: &str) -> Response {
    make_button(ui, glyph, label, p.accent_text, p.accent_soft, Stroke::new(1.0, p.accent), Vec2::new(0.0, 40.0))
}

pub fn ghost(ui: &mut Ui, p: &Palette, glyph: &str, label: &str) -> Response {
    make_button(ui, glyph, label, p.text, p.raised, Stroke::new(1.0, p.edge), Vec2::new(0.0, 40.0))
}

pub fn danger(ui: &mut Ui, p: &Palette, glyph: &str, label: &str) -> Response {
    make_button(ui, glyph, label, p.danger, Color32::TRANSPARENT, Stroke::new(1.0, p.danger), Vec2::new(0.0, 40.0))
}

/// Square icon-only button with a tooltip (and an accessible name).
pub fn icon_button(ui: &mut Ui, p: &Palette, glyph: &str, tip: &str) -> Response {
    // Padding that never pushes the button past its 40 x 40 square.
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = Vec2::new(6.0, 6.0);
            make_button(ui, glyph, "", p.text, p.raised, Stroke::new(1.0, p.edge), Vec2::splat(40.0))
        })
        .inner;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    r.on_hover_text(tip)
}

/// A pill that toggles one of several options: outlined when off, accent when chosen.
pub fn choice(ui: &mut Ui, p: &Palette, content: impl Into<egui::WidgetText>, on: bool) -> Response {
    let (fill, stroke, fg) = if on { (p.accent_soft, Stroke::new(1.5, p.accent), p.accent_text) } else { (p.raised, Stroke::new(1.0, p.edge), p.text) };
    ui.add(egui::Button::new(content.into().color(fg)).fill(fill).stroke(stroke).min_size(Vec2::new(0.0, 32.0)).corner_radius(CornerRadius::same(10)))
}

pub fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    chip_with_icon(ui, "", text, fg, bg);
}

pub fn chip_with_icon(ui: &mut Ui, glyph: &str, text: &str, fg: Color32, bg: Color32) {
    // In a wrapping row a chip is a frame, which egui cannot move to the next line by itself;
    // measure it and start a new line when it would not fit.
    if ui.layout().main_wrap() {
        let galley = ui.painter().layout_job(icon_label(glyph, text, 13.0, fg));
        let needed = galley.size().x + 20.0 + ui.spacing().item_spacing.x;
        let left = ui.available_rect_before_wrap().width();
        let at_start = left >= ui.max_rect().width() - 1.0;
        if !at_start && left < needed {
            ui.end_row();
        }
    }
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.add(egui::Label::new(icon_label(glyph, text, 13.0, fg)).wrap_mode(egui::TextWrapMode::Extend));
        });
}

/// A rounded progress line that fills the available width.
pub fn progress_bar(ui: &mut Ui, fraction: f32, height: f32, fill: Color32, track: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let radius = CornerRadius::same((height / 2.0).ceil() as u8);
    ui.painter().rect_filled(rect, radius, track);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let w = (rect.width() * fraction).max(height);
        ui.painter().rect_filled(Rect::from_min_size(rect.min, Vec2::new(w, height)), radius, fill);
    }
    response
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// A faceted gem centred on `c`, about `r` pixels from the centre to the edge.
pub fn paint_gem(painter: &egui::Painter, c: Pos2, r: f32, color: Color32, opacity: f32) {
    let pt = |x: f32, y: f32| c + Vec2::new(x, y * 0.95) * r;
    let tint = |t: f32| {
        let m = if t >= 0.0 { mix(color, Color32::WHITE, t) } else { mix(color, Color32::BLACK, -t) };
        m.gamma_multiply(opacity)
    };
    let (a, b, cc, d, e) = (pt(-0.55, -0.55), pt(0.55, -0.55), pt(1.0, -0.12), pt(0.0, 1.0), pt(-1.0, -0.12));
    let (t1, t2) = (pt(-0.36, -0.12), pt(0.36, -0.12));
    let facets: [(&[Pos2], f32); 6] = [
        (&[a, b, t2, t1], 0.55),
        (&[a, t1, e], 0.25),
        (&[b, cc, t2], -0.08),
        (&[t1, t2, d], 0.0),
        (&[e, t1, d], -0.1),
        (&[t2, cc, d], -0.22),
    ];
    for (points, t) in facets {
        painter.add(Shape::convex_polygon(points.to_vec(), tint(t), Stroke::NONE));
    }
    painter.add(Shape::closed_line(
        vec![a, b, cc, d, e],
        Stroke::new((r * 0.07).max(0.6), tint(-0.3)),
    ));
}

pub struct JarAnim {
    /// 0..1 progress of the newest gem falling in.
    pub fall: Option<f32>,
    /// 0..1 progress of the level-up sparkle burst.
    pub burst: Option<f32>,
}

/// A glass jar that fills with gems. `count` gems (0..24) sit inside, five per row.
pub fn paint_jar(ui: &mut Ui, p: &Palette, size: Vec2, count: u64, tier: u64, anim: &JarAnim) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect.expand(size.x * 0.6));
    let color = theme::gem_color(tier);
    let rim_h = size.y * 0.12;
    let body = Rect::from_min_max(
        Pos2::new(rect.left() + size.x * 0.04, rect.top() + rim_h * 0.9),
        rect.max,
    );
    let glass = if p.dark { Color32::from_white_alpha(14) } else { Color32::from_black_alpha(10) };
    let radius = (size.x * 0.22).min(22.0) as u8;
    painter.rect_filled(body, CornerRadius::same(radius), glass);
    painter.rect_stroke(body, CornerRadius::same(radius), Stroke::new(1.5, p.border), egui::StrokeKind::Inside);
    let rim = Rect::from_min_max(
        Pos2::new(rect.left() + size.x * 0.18, rect.top()),
        Pos2::new(rect.right() - size.x * 0.18, rect.top() + rim_h * 1.6),
    );
    painter.rect_filled(rim, CornerRadius::same(4), p.raised);
    painter.rect_stroke(rim, CornerRadius::same(4), Stroke::new(1.5, p.border), egui::StrokeKind::Inside);

    let inner = body.shrink(size.x * 0.06);
    let cell = inner.width() / 5.0;
    let gem_r = cell * 0.46;
    let slot = |i: u64| {
        let (row, col) = ((i / 5) as f32, (i % 5) as f32);
        Pos2::new(inner.left() + cell * (col + 0.5), inner.bottom() - cell * (row + 0.5))
    };
    let falling = anim.fall.is_some() && count > 0;
    let settled = if falling { count - 1 } else { count };
    for i in 0..settled {
        paint_gem(&painter, slot(i), gem_r, color, 1.0);
    }
    if let (Some(t), true) = (anim.fall, falling) {
        let t = t.clamp(0.0, 1.0);
        let from = Pos2::new(slot(count - 1).x, rect.top() - size.y * 0.5);
        let to = slot(count - 1);
        let eased = t * t; // accelerate like something falling
        let pos = from + (to - from) * eased;
        paint_gem(&painter, pos, gem_r, color, 1.0);
    }
    if let Some(t) = anim.burst {
        let centre = rect.center_top() + Vec2::new(0.0, size.y * 0.35);
        for i in 0..14 {
            let angle = i as f32 * 2.399_963;
            let speed = 0.6 + (i % 4) as f32 * 0.25;
            let d = t * size.y * speed;
            let pos = centre + Vec2::angled(angle) * d + Vec2::new(0.0, t * t * size.y * 0.4);
            let fade = (1.0 - t).clamp(0.0, 1.0);
            paint_gem(&painter, pos, gem_r * 0.5 * (1.0 - 0.4 * t), theme::gem_color(tier + i), fade);
        }
    }
    response
}

/// Content centred horizontally with a maximum width.
pub fn centered_column<R>(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let avail = ui.available_rect_before_wrap();
    let width = avail.width().min(max_width);
    let x = avail.center().x - width / 2.0;
    let rect = Rect::from_min_size(Pos2::new(x, avail.top()), Vec2::new(width, avail.height()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)), |ui| {
        ui.set_width(width);
        add(ui)
    })
    .inner
}

/// A length of time for people: "45 s", "12 min", "3 h 25 min", and for long
/// totals the days of non-stop practice they add up to: "1008 h (42 days)".
pub fn duration(seconds: u64) -> String {
    use super::i18n::t;
    let (s, m, h) = (t("time.s"), t("time.min"), t("time.h"));
    if seconds < 60 {
        return format!("{seconds} {s}");
    }
    let minutes = (seconds + 30) / 60;
    if minutes < 60 {
        return format!("{minutes} {m}");
    }
    let hours = minutes / 60;
    if hours < 48 {
        let rest = minutes % 60;
        return if rest == 0 { format!("{hours} {h}") } else { format!("{hours} {h} {rest} {m}") };
    }
    let days = hours as f64 / 24.0;
    let days = if days < 10.0 { format!("{days:.1}") } else { format!("{days:.0}") };
    format!("{hours} {h} ({days} {})", t("time.days"))
}

/// A circular score: a track, an arc for `fraction` (0..=1) starting at the top, and centred text.
pub fn score_ring(ui: &mut Ui, diameter: f32, fraction: f32, color: Color32, track: Color32, text: &str, text_size: f32, text_color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    let centre = rect.center();
    let thickness = (diameter * 0.11).clamp(4.0, 12.0);
    let radius = diameter / 2.0 - thickness / 2.0;
    let painter = ui.painter();
    painter.circle_stroke(centre, radius, Stroke::new(thickness, track));
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction >= 0.999 {
        painter.circle_stroke(centre, radius, Stroke::new(thickness, color));
    } else if fraction > 0.0 {
        let steps = ((fraction * 90.0).ceil() as usize).max(2);
        let start = -std::f32::consts::FRAC_PI_2;
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = start + std::f32::consts::TAU * fraction * i as f32 / steps as f32;
                Pos2::new(centre.x + radius * a.cos(), centre.y + radius * a.sin())
            })
            .collect();
        painter.add(egui::epaint::PathShape::line(points, Stroke::new(thickness, color)));
        // Round the ends of the arc.
        for p in [&points_first(centre, radius, start), &points_first(centre, radius, start + std::f32::consts::TAU * fraction)] {
            painter.circle_filled(*p, thickness / 2.0, color);
        }
    }
    painter.text(centre, egui::Align2::CENTER_CENTER, text, egui::FontId::new(text_size, super::theme::bold()), text_color);
    response
}

fn points_first(centre: Pos2, radius: f32, angle: f32) -> Pos2 {
    Pos2::new(centre.x + radius * angle.cos(), centre.y + radius * angle.sin())
}

/// Call when something measured this frame changes what the same frame should look like.
/// The first pass is thrown away and laid out again straight away, so no half-right frame is
/// ever painted (this is what made cards jump while a window was being resized). If another pass
/// isn't allowed, a repaint follows instead.
pub fn relayout(ctx: &egui::Context, why: &'static str) {
    if ctx.current_pass_index() == 0 {
        ctx.request_discard(why);
    } else {
        ctx.request_repaint();
    }
}

/// A checkbox whose empty box can be seen. Plain buttons are drawn without an outline in this
/// theme, which is also how egui would draw an unchecked box, so it needs its own edge.
pub fn check(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>) -> Response {
    ui.scope(|ui| {
        let edge = ui.visuals().text_color().gamma_multiply(0.55);
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.5, edge);
        ui.checkbox(on, label)
    })
    .inner
}

/// A small line of scores (0 to 1, oldest first) with a dot on the latest one.
pub fn sparkline(ui: &mut Ui, values: &[f32], height: f32, line: Color32, track: Color32, rtl: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 10, track);
    let inner = rect.shrink2(egui::vec2(12.0, 10.0));
    if values.is_empty() || inner.width() <= 0.0 {
        return response;
    }
    let n = values.len();
    let point = |i: usize, v: f32| {
        let along = if n == 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
        let x = if rtl { inner.right() - along * inner.width() } else { inner.left() + along * inner.width() };
        egui::pos2(x, inner.bottom() - v.clamp(0.0, 1.0) * inner.height())
    };
    let points: Vec<Pos2> = values.iter().enumerate().map(|(i, v)| point(i, *v)).collect();
    if points.len() > 1 {
        painter.add(Shape::line(points.clone(), Stroke::new(2.0, line)));
    }
    for (i, p) in points.iter().enumerate() {
        let last = i + 1 == n;
        painter.circle_filled(*p, if last { 4.5 } else { 2.5 }, line);
    }
    response
}
