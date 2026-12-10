//! Small, consistent UI building blocks: buttons, chips, cards, hand-painted icons, progress bars,
//! the reward gem / sparkle / bucket, and `block` (wrapped text that is correct for Persian).
//! Everything is painted by hand so it follows the active palette exactly and animates smoothly.

use crate::rtl;
use crate::theme::Palette;
use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Shadow, Shape, Stroke, TextWrapMode, Ui,
};

/// Below this width the sidebar collapses to an icon rail.
pub const COMPACT_WIDTH: f32 = 880.0;
/// Below this width two-pane screens show one pane at a time.
pub const NARROW_WIDTH: f32 = 760.0;

/// "05 Dec 2026, 18:30" in the user's local time zone.
pub fn fmt_date(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&chrono::Local).format("%d %b %Y, %H:%M").to_string()).unwrap_or_default()
}

pub fn screen_width(ctx: &egui::Context) -> f32 {
    ctx.screen_rect().width()
}

// ------------------------------------------------------------------------------------------
// text
// ------------------------------------------------------------------------------------------

/// Visual form of one line of user content (deck names, card previews...). Identity for non-RTL text.
pub fn vis(s: &str) -> String {
    rtl::visual_line(s)
}

/// Wrapped, optionally centred paragraph of *logical* text. Left-to-right text uses a normal label;
/// text with Persian/Arabic/Hebrew is wrapped first and reordered per line (the only correct order).
pub fn block(ui: &mut Ui, text: &str, size: f32, color: Color32, center: bool) {
    if !rtl::has_rtl(text) {
        let mut label = Label::new(RichText::new(text).size(size).color(color)).wrap_mode(TextWrapMode::Wrap);
        if center {
            label = label.halign(Align::Center);
        }
        ui.add(label);
        return;
    }
    let font = FontId::proportional(size);
    let max_w = ui.available_width().max(40.0);
    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            ui.add_space(size * 0.6);
            continue;
        }
        let lines = rtl::wrap_logical(paragraph, max_w, &|t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), color).size().x);
        for line in lines {
            let (visual, is_rtl) = rtl::visual_line_dir(&line);
            let align = if center {
                Align::Center
            } else if is_rtl {
                Align::Max
            } else {
                Align::Min
            };
            ui.with_layout(Layout::top_down(align), |ui| {
                ui.add(Label::new(RichText::new(visual).size(size).color(color)).wrap_mode(TextWrapMode::Extend));
            });
        }
    }
}

pub fn field_label(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.5).strong().color(p.text_dim));
}

pub fn page_title(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(28.0).strong().color(p.text));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).size(14.0).color(p.text_dim));
    }
}

// ------------------------------------------------------------------------------------------
// icons (painted, so there are no missing-glyph boxes in any font)
// ------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Decks,
    Stats,
    Notes,
    Settings,
    Close,
    Back,
    Fullscreen,
    Play,
    Plus,
    Undo,
    Test,
    Check,
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let stroke = Stroke::new(1.7_f32, color);
    let pt = |dx: f32, dy: f32| Pos2::new(c.x + dx * r, c.y + dy * r);
    match icon {
        Icon::Decks => {
            painter.add(Shape::closed_line(vec![pt(-0.55, -0.35), pt(0.8, -0.35), pt(0.8, 0.75), pt(-0.55, 0.75)], stroke));
            painter.add(Shape::line(vec![pt(-0.8, 0.45), pt(-0.8, -0.65), pt(0.5, -0.65)], stroke));
        }
        Icon::Stats => {
            for (x, top) in [(-0.6, 0.1), (0.0, -0.7), (0.6, -0.3)] {
                painter.rect_filled(Rect::from_min_max(pt(x - 0.22, top), pt(x + 0.22, 0.75)), CornerRadius::same(2), color);
            }
        }
        Icon::Notes => {
            painter.add(Shape::closed_line(vec![pt(-0.65, -0.8), pt(0.65, -0.8), pt(0.65, 0.8), pt(-0.65, 0.8)], stroke));
            for y in [-0.35, 0.0, 0.35] {
                painter.line_segment([pt(-0.35, y), pt(0.35, y)], stroke);
            }
        }
        Icon::Settings => {
            for (y, knob) in [(-0.5, -0.3), (0.0, 0.4), (0.5, -0.1)] {
                painter.line_segment([pt(-0.8, y), pt(0.8, y)], stroke);
                painter.circle_filled(pt(knob, y), r * 0.2, color);
            }
        }
        Icon::Close => {
            painter.line_segment([pt(-0.6, -0.6), pt(0.6, 0.6)], stroke);
            painter.line_segment([pt(-0.6, 0.6), pt(0.6, -0.6)], stroke);
        }
        Icon::Back => {
            painter.add(Shape::line(vec![pt(0.35, -0.7), pt(-0.35, 0.0), pt(0.35, 0.7)], stroke));
        }
        Icon::Fullscreen => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                painter.add(Shape::line(vec![pt(sx * 0.75, sy * 0.25), pt(sx * 0.75, sy * 0.75), pt(sx * 0.25, sy * 0.75)], stroke));
            }
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(vec![pt(-0.4, -0.65), pt(0.7, 0.0), pt(-0.4, 0.65)], color, Stroke::NONE));
        }
        Icon::Plus => {
            painter.line_segment([pt(-0.65, 0.0), pt(0.65, 0.0)], stroke);
            painter.line_segment([pt(0.0, -0.65), pt(0.0, 0.65)], stroke);
        }
        Icon::Test => {
            painter.add(Shape::closed_line(vec![pt(-0.65, -0.8), pt(0.65, -0.8), pt(0.65, 0.8), pt(-0.65, 0.8)], stroke));
            painter.add(Shape::line(vec![pt(-0.35, -0.05), pt(-0.1, 0.25), pt(0.4, -0.4)], stroke));
            painter.line_segment([pt(-0.35, 0.5), pt(0.35, 0.5)], stroke);
        }
        Icon::Check => {
            painter.add(Shape::line(vec![pt(-0.7, 0.05), pt(-0.2, 0.55), pt(0.75, -0.55)], Stroke::new(2.2_f32, color)));
        }
        Icon::Undo => {
            painter.add(Shape::line(vec![pt(-0.1, -0.65), pt(-0.7, -0.15), pt(-0.1, 0.35)], stroke));
            painter.add(Shape::line(vec![pt(-0.7, -0.15), pt(0.2, -0.15), pt(0.7, 0.1), pt(0.6, 0.6)], stroke));
        }
    }
}

/// Square icon button with hover feedback.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: Icon, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
        ui.painter().rect_filled(rect, CornerRadius::same(10), p.surface_hover.gamma_multiply(t));
        paint_icon(ui.painter(), rect.shrink(9.0), icon, p.text_dim.lerp_to_gamma(p.text, t));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tooltip)
}

// ------------------------------------------------------------------------------------------
// rewards: gem, sparkle, bucket
// ------------------------------------------------------------------------------------------

pub fn paint_gem(painter: &Painter, center: Pos2, r: f32, color: Color32, alpha: f32) {
    let col = |c: Color32| c.gamma_multiply(alpha);
    let top = Pos2::new(center.x, center.y - r);
    let right = Pos2::new(center.x + r * 0.9, center.y - r * 0.25);
    let bottom = Pos2::new(center.x, center.y + r);
    let left = Pos2::new(center.x - r * 0.9, center.y - r * 0.25);
    painter.add(Shape::convex_polygon(vec![top, right, bottom, left], col(color), Stroke::new(1.0_f32, col(color.lerp_to_gamma(Color32::WHITE, 0.55)))));
    // facets
    let shine = col(color.lerp_to_gamma(Color32::WHITE, 0.6));
    painter.add(Shape::convex_polygon(vec![top, Pos2::new(center.x - r * 0.3, center.y - r * 0.25), Pos2::new(center.x, center.y + r * 0.35), Pos2::new(center.x + r * 0.3, center.y - r * 0.25)], shine.gamma_multiply(0.45), Stroke::NONE));
    painter.line_segment([left, right], Stroke::new(1.0_f32, shine.gamma_multiply(0.8)));
}

pub fn paint_sparkle(painter: &Painter, center: Pos2, r: f32, color: Color32, alpha: f32) {
    let col = color.gamma_multiply(alpha);
    let v = vec![Pos2::new(center.x, center.y - r), Pos2::new(center.x + r * 0.28, center.y), Pos2::new(center.x, center.y + r), Pos2::new(center.x - r * 0.28, center.y)];
    let h = vec![Pos2::new(center.x - r, center.y), Pos2::new(center.x, center.y - r * 0.28), Pos2::new(center.x + r, center.y), Pos2::new(center.x, center.y + r * 0.28)];
    painter.add(Shape::convex_polygon(v, col, Stroke::NONE));
    painter.add(Shape::convex_polygon(h, col, Stroke::NONE));
}

/// A little jar that fills with gems. `fill` is 0..=1.
pub fn paint_bucket(painter: &Painter, rect: Rect, fill: f32, p: &Palette) {
    let (x0, x1) = (rect.left(), rect.right());
    let (y0, y1) = (rect.top() + rect.height() * 0.12, rect.bottom());
    let inset = rect.width() * 0.16;
    let left_at = |y: f32| x0 + inset * ((y - y0) / (y1 - y0));
    let right_at = |y: f32| x1 - inset * ((y - y0) / (y1 - y0));
    let fill = fill.clamp(0.0, 1.0);
    if fill > 0.0 {
        let yf = y1 - fill * (y1 - y0);
        painter.add(Shape::convex_polygon(
            vec![Pos2::new(left_at(yf), yf), Pos2::new(right_at(yf), yf), Pos2::new(right_at(y1), y1), Pos2::new(left_at(y1), y1)],
            p.gem.gamma_multiply(0.55),
            Stroke::NONE,
        ));
    }
    let outline = Stroke::new(1.8_f32, p.text_dim);
    painter.add(Shape::line(vec![Pos2::new(x0, y0), Pos2::new(left_at(y1), y1), Pos2::new(right_at(y1), y1), Pos2::new(x1, y0)], outline));
    painter.line_segment([Pos2::new(x0 - 2.0, y0), Pos2::new(x1 + 2.0, y0)], outline);
    painter.line_segment([Pos2::new(x0 + 2.0, rect.top() + rect.height() * 0.02), Pos2::new(x1 - 2.0, rect.top() + rect.height() * 0.02)], Stroke::new(1.4_f32, p.text_dim.gamma_multiply(0.6)));
}

// ------------------------------------------------------------------------------------------
// progress bar
// ------------------------------------------------------------------------------------------

/// Stacked bar: each `(fraction, colour)` segment is drawn after the previous one (fractions are
/// cumulative shares of the whole bar and may overlap, the last one wins).
pub fn bar(ui: &mut Ui, p: &Palette, width: f32, height: f32, segments: &[(f32, Color32)]) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let radius = CornerRadius::same((height / 2.0).min(127.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, p.border.gamma_multiply(0.7));
    // widest first so the narrower (more advanced) segment shows on top
    let mut segs: Vec<(f32, Color32)> = segments.iter().map(|&(f, c)| (f.clamp(0.0, 1.0), c)).collect();
    segs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (f, color) in segs {
        if f > 0.0 {
            let w = (rect.width() * f).max(height.min(rect.width()));
            painter.rect_filled(Rect::from_min_size(rect.min, vec2(w, height)), radius, color);
        }
    }
    rect
}

// ------------------------------------------------------------------------------------------
// buttons, chips, cards
// ------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn button(ui: &mut Ui, p: &Palette, kind: Kind, text: &str) -> Response {
    button_ex(ui, p, kind, text, true, 0.0)
}

pub fn button_ex(ui: &mut Ui, p: &Palette, kind: Kind, text: &str, enabled: bool, min_width: f32) -> Response {
    let alpha = if enabled { 1.0 } else { 0.45 };
    let text_color = match kind {
        Kind::Primary => p.accent_text,
        Kind::Danger => Color32::WHITE,
        Kind::Secondary => p.text,
        Kind::Ghost => p.text_dim,
    }
    .gamma_multiply(alpha);
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(14.5), text_color);
    let size = vec2((galley.size().x + 34.0).max(min_width), 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });

    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.12);
        let (fill, border) = match kind {
            Kind::Primary => {
                let c = p.accent.lerp_to_gamma(p.accent_hover, t);
                (c, c)
            }
            Kind::Danger => {
                let c = p.danger.lerp_to_gamma(p.danger.gamma_multiply(0.82), t);
                (c, c)
            }
            Kind::Secondary => (p.surface.lerp_to_gamma(p.surface_hover, t), p.border.lerp_to_gamma(p.border_strong, t)),
            Kind::Ghost => (p.surface_hover.gamma_multiply(t), p.surface_hover.gamma_multiply(t)),
        };
        let text_pos = rect.center() - galley.size() / 2.0;
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(10), border.gamma_multiply(alpha));
        painter.rect_filled(rect.shrink(1.0), CornerRadius::same(9), fill.gamma_multiply(alpha));
        painter.galley(text_pos, galley, text_color);
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Small rounded label such as "Due 3".
pub fn chip(ui: &mut Ui, color: Color32, text: &str) {
    Frame::new()
        .fill(color.gamma_multiply(0.16))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.5).strong().color(color));
        });
}

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(18))
        .shadow(Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.dark { 60 } else { 12 }) })
}

/// A titled card; `add` fills it.
pub fn section(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui)) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).size(16.5).strong().color(p.text));
        ui.add_space(8.0);
        add(ui);
    });
    ui.add_space(14.0);
}

/// `body` is logical text (wrapped with `block`).
pub fn empty_state(ui: &mut Ui, p: &Palette, title: &str, body: &str) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).size(20.0).strong().color(p.text));
            ui.add_space(4.0);
            block(ui, body, 14.0, p.text_dim, true);
        });
        ui.add_space(18.0);
    });
}

/// Sidebar entry. In compact mode only the icon is shown.
pub fn nav_item(ui: &mut Ui, p: &Palette, icon: Icon, text: &str, selected: bool, badge: Option<usize>, compact: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, CornerRadius::same(10), p.accent_soft);
            let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 11.0), vec2(3.0, rect.height() - 22.0));
            painter.rect_filled(bar, CornerRadius::same(2), p.accent);
        } else if t > 0.0 {
            painter.rect_filled(rect, CornerRadius::same(10), p.surface_hover.gamma_multiply(t));
        }
        let color = if selected { p.accent } else { p.text_dim.lerp_to_gamma(p.text, t) };
        let icon_center = if compact { rect.center() } else { rect.left_center() + vec2(26.0, 0.0) };
        paint_icon(painter, Rect::from_center_size(icon_center, vec2(22.0, 22.0)), icon, color);
        if !compact {
            let text_color = if selected { p.text } else { color };
            painter.text(rect.left_center() + vec2(48.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(15.5), text_color);
        }
        if let Some(n) = badge {
            let g = painter.layout_no_wrap(n.to_string(), FontId::proportional(11.0), p.accent_text);
            let w = g.size().x + 12.0;
            let center = if compact { rect.right_top() + vec2(-8.0, 9.0) } else { rect.right_center() - vec2(w / 2.0 + 10.0, 0.0) };
            let br = Rect::from_center_size(center, vec2(w, 18.0));
            painter.rect_filled(br, CornerRadius::same(9), p.accent);
            painter.galley(br.center() - g.size() / 2.0, g, p.accent_text);
        }
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if compact {
        resp.on_hover_text(text)
    } else {
        resp
    }
}
