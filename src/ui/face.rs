//! One side of a flashcard drawn in its permanent colour (sky blue for the
//! front, butter yellow for the back). Used by the card viewer and the tests.

use super::content::{self, MediaCache, Render};
use super::i18n::t;
use super::theme::{self, Palette};
use eframe::egui::{
    self, Align, Align2, CornerRadius, FontId, Id, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    vec2,
};
use funki::core::html::{self, Block};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Parsed blocks of one piece of card HTML, rebuilt only when the HTML changes.
#[derive(Default)]
pub struct Blocks {
    key: Option<u64>,
    blocks: Vec<Block>,
}

impl Blocks {
    pub fn get(&mut self, source: &str) -> &[Block] {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();
        if self.key != Some(key) {
            self.blocks = html::to_blocks(source);
            self.key = Some(key);
        }
        &self.blocks
    }
}

/// Text size that suits the amount of text on a face.
pub fn font_size(blocks: &[Block], compact: bool) -> f32 {
    let chars: usize = blocks
        .iter()
        .map(|b| match b {
            Block::Text(spans) => spans.iter().map(|s| s.text.chars().count()).sum(),
            _ => 0,
        })
        .sum();
    let size = match chars {
        0..=30 => 34.0,
        31..=90 => 26.0,
        91..=260 => 21.0,
        _ => 18.0,
    };
    if compact { size * 0.88 } else { size }
}

/// Rough height of some content at a given width (the real height is measured once drawn).
pub fn estimate_content(blocks: &[Block], width: f32, compact: bool) -> f32 {
    let size = font_size(blocks, compact);
    let per_line = ((width - 44.0) / (size * 0.52)).max(8.0);
    blocks
        .iter()
        .map(|b| match b {
            Block::Text(spans) => {
                let chars: usize = spans.iter().map(|s| s.text.chars().count()).sum();
                (chars as f32 / per_line).ceil().max(1.0) * size * 1.45 + 10.0
            }
            Block::Image(_) | Block::Occluded { .. } => 200.0,
            Block::Audio(_) => 46.0,
            Block::Rule => 14.0,
        })
        .sum()
}

/// Height of a face that fits the wordiest of `sides` with room to spare, between `min` and `max`.
pub fn fit_height(sides: &[&[Block]], width: f32, compact: bool, min: f32, max: f32) -> f32 {
    let content = sides.iter().map(|b| estimate_content(b, width, compact)).fold(0.0, f32::max);
    // Room for the label above and the margins around, plus air so the card never feels tight.
    (content + 56.0 + if compact { 60.0 } else { 84.0 }).clamp(min, max.max(min))
}

pub struct Face<'a> {
    pub pal: &'a Palette,
    pub rtl: bool,
    pub front: bool,
    pub compact: bool,
    /// Shown in the corner, for example "Term".
    pub label: &'a str,
}

/// Draws the face in `rect`. Returns whether the card (not a button on it) was clicked.
pub fn draw(
    ui: &mut Ui,
    media: &mut MediaCache,
    face: &Face<'_>,
    blocks: &[Block],
    rect: Rect,
    id: Id,
    play: &mut Option<String>,
) -> bool {
    let pal = face.pal;
    let (fill, edge, label_color) =
        if face.front { (pal.front, pal.front_edge, pal.front_label) } else { (pal.back, pal.back_edge, pal.back_label) };
    let radius = CornerRadius::same(22);
    let response = ui.interact(rect, id.with("click"), Sense::click());
    ui.painter().rect_filled(rect, radius, fill);
    let width = if response.hovered() { 2.0 } else { 1.5 };
    ui.painter().rect_stroke(rect, radius, Stroke::new(width, edge), StrokeKind::Inside);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, face.label));

    let corner = if face.rtl { Align2::RIGHT_TOP } else { Align2::LEFT_TOP };
    let x = if face.rtl { rect.right() - 18.0 } else { rect.left() + 18.0 };
    ui.painter().text(egui::pos2(x, rect.top() + 14.0), corner, face.label, FontId::new(13.0, theme::bold()), label_color);

    let inner = Rect::from_min_max(rect.min + vec2(22.0, 40.0), rect.max - vec2(22.0, 16.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Center)));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let measured_id = id.with("height");
    let known: f32 = ui.data(|d| d.get_temp(measured_id)).unwrap_or(0.0);
    let pad = ((inner.height() - known) / 2.0).max(0.0);
    let size = font_size(blocks, face.compact);
    let (play_label, missing, unsupported, online) = (t("study.play"), t("media.missing"), t("media.unsupported"), t("media.online"));
    let mut render = Render { pal, media, play, missing_image: missing, unsupported_image: unsupported, online_image: online, play_label };
    let max_image = (inner.height() * 0.62).max(90.0);
    let measured = ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .auto_shrink([false, false])
        .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() })
        .show(&mut child, |ui| {
            ui.add_space(pad);
            let top = ui.cursor().top();
            content::show_blocks(ui, &mut render, blocks, size, max_image);
            ui.cursor().top() - top
        })
        .inner;
    if (measured - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(measured_id, measured));
        super::widgets::relayout(ui.ctx(), "face content height changed");
    }
    response.clicked()
}

/// Card content laid out in the flow of the page (answers, answer-key rows).
pub fn inline(ui: &mut Ui, media: &mut MediaCache, pal: &Palette, rtl: bool, blocks: &[Block], size: f32, max_image: f32, play: &mut Option<String>) {
    let (play_label, missing, unsupported, online) = (t("study.play"), t("media.missing"), t("media.unsupported"), t("media.online"));
    let mut render = Render { pal, media, play, missing_image: missing, unsupported_image: unsupported, online_image: online, play_label };
    super::App::flow(rtl, ui, |ui| content::show_blocks(ui, &mut render, blocks, size, max_image));
}

/// A small tinted box with the content of one side, for the answer key.
#[allow(clippy::too_many_arguments)]
pub fn pill(ui: &mut Ui, media: &mut MediaCache, pal: &Palette, rtl: bool, blocks: &[Block], front: bool, label: &str, play: &mut Option<String>) {
    let (fill, edge, label_color) = if front { (pal.front, pal.front_edge, pal.front_label) } else { (pal.back, pal.back_edge, pal.back_label) };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            super::App::flow(rtl, ui, |ui| {
                ui.label(super::widgets::bold_text(label, 11.5).color(label_color));
                inline(ui, media, pal, rtl, blocks, 15.0, 120.0, play);
            });
        });
}
