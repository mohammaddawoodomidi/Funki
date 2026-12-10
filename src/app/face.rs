//! Drawing the text / images / sound buttons of one card side, shared by the study screen and the
//! test screen. Sound buttons do not handle clicks themselves: they only report where they are, and
//! the caller decides (one overlay per card keeps "click anywhere to flip" reliable on cards that
//! contain pictures and audio).

use super::widgets::{self, Icon};
use crate::i18n::{tr, trf};
use crate::media::{split_media, MediaCache, Seg};
use crate::theme::Palette;
use eframe::egui::{self, vec2, Color32, CornerRadius, FontId, Rect, RichText, Ui};
use std::path::Path;

/// (button rectangle, sound file name) for every sound button drawn.
pub type SoundSpots = Vec<(Rect, String)>;

pub fn est_height(text: &str, size: f32, width: f32) -> f32 {
    let mut h = 0.0;
    for seg in split_media(text) {
        h += match seg {
            Seg::Text(t) => {
                let chars_per_line = (width / (size * 0.55)).max(8.0);
                t.split('\n').filter(|l| !l.trim().is_empty()).map(|l| (l.chars().count() as f32 / chars_per_line).ceil().max(1.0)).sum::<f32>() * size * 1.4
            }
            Seg::Image(_) => 250.0,
            Seg::Sound(_) => 44.0,
        };
    }
    h
}

pub fn size_for(text: &str, big: f32, small: f32) -> f32 {
    let n = text.chars().count();
    if n > 240 {
        small
    } else if n > 90 {
        (big + small) / 2.0
    } else {
        big
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_face(ui: &mut Ui, p: &Palette, cache: &mut MediaCache, dir: Option<&Path>, text: &str, size: f32, color: Color32, sounds: &mut SoundSpots) {
    let avail_w = ui.available_width();
    for seg in split_media(text) {
        match seg {
            Seg::Text(t) => {
                let t = t.trim_matches('\n');
                if !t.trim().is_empty() {
                    widgets::block(ui, t, size, color, true);
                }
            }
            Seg::Image(name) => {
                let tex = match dir {
                    Some(d) => cache.texture(ui.ctx(), d, name),
                    None => None,
                };
                match tex {
                    Some(t) => {
                        ui.add(egui::Image::new(t).max_size(vec2(avail_w, 320.0)).corner_radius(CornerRadius::same(12)));
                    }
                    None => {
                        ui.label(RichText::new(trf("[image not found: {name}]", &[("name", name.to_string())])).size(13.0).color(p.text_dim));
                    }
                }
            }
            Seg::Sound(name) => {
                let label = tr("Play sound");
                let galley = ui.painter().layout_no_wrap(label, FontId::proportional(14.0), p.text);
                let size = vec2(galley.size().x + 56.0, 34.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let hovered = ui.rect_contains_pointer(rect);
                ui.painter().rect_filled(rect, CornerRadius::same(17), p.accent_soft.gamma_multiply(if hovered { 2.0 } else { 1.0 }));
                widgets::paint_icon(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(16.0, 16.0)), Icon::Play, p.accent);
                ui.painter().galley(rect.left_center() + vec2(38.0, -galley.size().y / 2.0), galley, p.text);
                if hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                sounds.push((rect, name.to_string()));
            }
        }
    }
}
