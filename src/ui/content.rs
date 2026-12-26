// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Showing card content: formatted text, pictures and sound buttons.

use super::theme::{self, Palette};
use super::widgets;
use eframe::egui::{
    self, Align, Color32, ColorImage, FontId, Sense, Stroke, TextureHandle, TextureOptions, Ui,
    text::{LayoutJob, TextFormat},
};
use funki::core::html::{Block, Shape, ShapeKind, Span};
use funki::core::media;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

const MAX_TEXTURES: usize = 48;
/// Memory the decoded pictures may use together. A few large photos would otherwise add up to
/// hundreds of megabytes; the least recently shown are let go first and reloaded if needed.
const TEXTURE_BUDGET: usize = 96 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 40 * 1024 * 1024;
/// Largest picture we decode, in pixels. A small file can hold a huge image.
pub const MAX_IMAGE_PIXELS: u64 = 64_000_000;
const MAX_IMAGE_SIDE: u32 = 1600;
const MAX_DECODERS: usize = 3;

enum Slot {
    Loading,
    Ready { texture: TextureHandle, original: [u32; 2], used: u64 },
    Failed(Failure),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Failure {
    Missing,
    Unsupported,
    TooLarge,
    Online,
}

struct Decoded {
    name: String,
    result: Result<(ColorImage, [u32; 2]), Failure>,
}

pub struct MediaCache {
    dir: PathBuf,
    slots: HashMap<String, Slot>,
    queue: Vec<String>,
    inflight: usize,
    tx: Sender<Decoded>,
    rx: Receiver<Decoded>,
    frame: u64,
    /// Loose file-name lookup, built on first miss and dropped when the library changes.
    listing: std::cell::RefCell<Option<HashMap<String, Vec<String>>>>,
    /// Fonts for scripts the bundled ones lack; see `fonts.rs`.
    pub fonts: super::fonts::Fallbacks,
}

fn decode_file(path: &std::path::Path) -> Result<(ColorImage, [u32; 2]), Failure> {
    if std::fs::metadata(path).map_or(0, |m| m.len()) > MAX_IMAGE_BYTES {
        return Err(Failure::TooLarge);
    }
    // Vector pictures are drawn into a bitmap first.
    let mut head = [0u8; 1024];
    let read = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).map_err(|_| Failure::Missing)?;
    if super::svg::looks_like_svg(path, &head[..read]) {
        let bytes = std::fs::read(path).map_err(|_| Failure::Missing)?;
        return super::svg::render(&bytes, MAX_IMAGE_PIXELS).map_err(|e| match e {
            super::svg::Error::TooLarge => Failure::TooLarge,
            super::svg::Error::Unsupported => Failure::Unsupported,
        });
    }
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|_| Failure::Missing)?;
    // Check the dimensions before allocating anything for the pixels.
    let (w, h) = reader.into_dimensions().map_err(|_| Failure::Unsupported)?;
    if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
        return Err(Failure::TooLarge);
    }
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|_| Failure::Missing)?;
    let mut img = reader.decode().map_err(|_| Failure::Unsupported)?;
    if img.width().max(img.height()) > MAX_IMAGE_SIDE {
        img = img.thumbnail(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok((ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), [w, h]))
}

impl MediaCache {
    pub fn new(dir: PathBuf) -> Self {
        let (tx, rx) = channel();
        Self { dir, slots: HashMap::new(), queue: Vec::new(), inflight: 0, tx, rx, frame: 0, listing: Default::default(), fonts: super::fonts::Fallbacks::new() }
    }

    pub fn path(&self, name: &str) -> Option<PathBuf> {
        if let Some(clean) = media::sanitize_name(name) {
            let path = self.dir.join(clean);
            if path.is_file() {
                return Some(path);
            }
        }
        // Spelled differently from the stored file (escapes, accents, capitals)?
        let mut listing = self.listing.borrow_mut();
        let map = listing.get_or_insert_with(|| {
            let mut map: HashMap<String, Vec<String>> = HashMap::new();
            if let Ok(entries) = std::fs::read_dir(&self.dir) {
                for e in entries.flatten() {
                    if let Some(n) = e.file_name().to_str() {
                        map.entry(media::fold_key(n)).or_default().push(n.to_owned());
                    }
                }
            }
            map
        });
        match map.get(&media::fold_key(name)).map(Vec::as_slice) {
            Some([only]) => Some(self.dir.join(only)),
            _ => None,
        }
    }

    /// Forget decoded pictures (after the library changed).
    pub fn clear(&mut self) {
        *self.listing.borrow_mut() = None;
        self.slots.clear();
        self.queue.clear();
    }

    /// Receive pictures decoded in the background and start more. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok(done) = self.rx.try_recv() {
            self.inflight = self.inflight.saturating_sub(1);
            // The cache may have been cleared while this was decoding.
            if !matches!(self.slots.get(&done.name), Some(Slot::Loading)) {
                continue;
            }
            let slot = match done.result {
                Ok((image, original)) => Slot::Ready {
                    texture: ctx.load_texture(format!("media:{}", done.name), image, TextureOptions::LINEAR),
                    original,
                    used: self.frame,
                },
                Err(why) => Slot::Failed(why),
            };
            self.slots.insert(done.name, slot);
            ctx.request_repaint();
        }
        while self.inflight < MAX_DECODERS {
            let Some(name) = self.queue.pop() else { break };
            let Some(path) = self.path(&name) else {
                self.slots.insert(name, Slot::Failed(Failure::Missing));
                continue;
            };
            self.inflight += 1;
            let tx = self.tx.clone();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let result = decode_file(&path);
                let _ = tx.send(Decoded { name, result });
                repaint.request_repaint();
            });
        }
        if self.fonts.poll(ctx) {
            self.fonts.settle(ctx);
        }
    }

    fn texture_bytes(&self) -> usize {
        self.slots
            .values()
            .map(|s| match s {
                Slot::Ready { texture, .. } => {
                    let [w, h] = texture.resolution();
                    w * h * 4
                }
                _ => 0,
            })
            .sum()
    }

    /// Lets go of the least recently shown pictures until there is room for another one.
    fn evict_if_full(&mut self) {
        let mut bytes = self.texture_bytes();
        // Pictures that failed to load cost almost nothing, but they must not pile up either.
        if self.slots.len() >= MAX_TEXTURES * 4 {
            self.slots.retain(|_, v| !matches!(v, Slot::Failed(_)));
        }
        while self.slots.len() >= MAX_TEXTURES || bytes > TEXTURE_BUDGET {
            let oldest = self
                .slots
                .iter()
                .filter_map(|(k, v)| match v {
                    // Whatever was on screen a moment ago stays, or pictures would flash and reload.
                    Slot::Ready { used, .. } if used + 2 < self.frame => Some((*used, k.clone())),
                    _ => None,
                })
                .min();
            let Some((_, key)) = oldest else { break };
            if let Some(Slot::Ready { texture, .. }) = self.slots.remove(&key) {
                let [w, h] = texture.resolution();
                bytes = bytes.saturating_sub(w * h * 4);
            }
        }
    }

    fn load(&mut self, name: &str) -> &Slot {
        if !self.slots.contains_key(name) {
            self.evict_if_full();
            if funki::core::html::is_remote(name) {
                self.slots.insert(name.to_owned(), Slot::Failed(Failure::Online));
            } else {
                self.slots.insert(name.to_owned(), Slot::Loading);
                self.queue.push(name.to_owned());
            }
        }
        let frame = self.frame;
        if let Some(Slot::Ready { used, .. }) = self.slots.get_mut(name) {
            *used = frame;
        }
        &self.slots[name]
    }
}

pub struct Render<'a> {
    pub pal: &'a Palette,
    pub media: &'a mut MediaCache,
    /// Set when the person pressed a sound button.
    pub play: &'a mut Option<String>,
    /// Labels for messages inside the content.
    pub missing_image: &'a str,
    pub unsupported_image: &'a str,
    pub online_image: &'a str,
    pub play_label: &'a str,
    /// Button on the answer side of an occlusion card.
    pub toggle_masks: &'a str,
}

fn job_for(spans: &[Span], size: f32, color: Color32, pal: &Palette, width: f32, align: Align) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.halign = align;
    for s in spans {
        let family = if s.style.bold { theme::bold() } else if s.style.code { egui::FontFamily::Monospace } else { egui::FontFamily::Proportional };
        let font_size = if s.style.small { size * 0.8 } else { size };
        let underline = if s.style.underline { Stroke::new(1.5, color) } else { Stroke::NONE };
        let strike = if s.style.strike { Stroke::new(1.5, color) } else { Stroke::NONE };
        job.append(
            &s.text,
            0.0,
            TextFormat {
                font_id: FontId::new(font_size, family),
                color: if s.style.cloze { pal.accent_text } else { color },
                italics: s.style.italic,
                underline,
                strikethrough: strike,
                background: if s.style.code { pal.raised } else if s.style.cloze { pal.accent_soft } else { Color32::TRANSPARENT },
                ..Default::default()
            },
        );
    }
    job
}

/// Draw the blocks centred in the available width. `max_image` caps picture height.
pub fn show_blocks(ui: &mut Ui, r: &mut Render<'_>, blocks: &[Block], size: f32, max_image: f32) {
    let width = ui.available_width();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            ui.add_space(size * 0.5);
        }
        match block {
            Block::Text(spans) => {
                let ctx = ui.ctx().clone();
                for sp in spans {
                    r.media.fonts.scan(&ctx, &sp.text);
                }
                let job = job_for(spans, size, r.pal.text, r.pal, width, Align::Center);
                ui.add(egui::Label::new(job).selectable(false));
            }
            Block::Rule => {
                ui.add(egui::Separator::default().horizontal().spacing(size * 0.5));
            }
            Block::Image(name) => show_image(ui, r, name, width, max_image, None),
            Block::Occluded { src, shapes, active, reveal } => {
                show_image(ui, r, src, width, max_image, Some((shapes.as_slice(), *active, *reveal)));
            }
            Block::Reveal { label, body } => {
                use std::hash::{DefaultHasher, Hash, Hasher};
                // Keyed by what it holds, so the next card starts closed.
                let mut h = DefaultHasher::new();
                label.hash(&mut h);
                let mut dump = format!("{body:?}");
                dump.truncate(dump.floor_char_boundary(512));
                dump.hash(&mut h);
                let key = egui::Id::unique("reveal-open").with(h.finish());
                let open = ui.memory(|m| m.data.get_temp::<bool>(key)).unwrap_or(false);
                let shown = if label.trim().is_empty() { super::i18n::t("media.reveal") } else { label.as_str() };
                let glyph = if open { super::icons::CHEVRON_DOWN } else { super::icons::EYE };
                ui.horizontal(|ui| {
                    ui.add_space(((width - 190.0) / 2.0).max(0.0));
                    if widgets::soft(ui, r.pal, glyph, &truncate(shown, 28)).clicked() {
                        ui.memory_mut(|m| m.data.insert_temp(key, !open));
                    }
                });
                if open {
                    ui.add_space(size * 0.4);
                    show_blocks(ui, r, body, size, max_image);
                }
            }
            Block::Audio(name) => {
                let available = r.media.path(name).is_some();
                ui.horizontal(|ui| {
                    ui.add_space(((width - 190.0) / 2.0).max(0.0));
                    let label = format!("{}  {}", r.play_label, truncate(name, 18));
                    let button = widgets::soft(ui, r.pal, super::icons::VOLUME_2, &label);
                    if button.clicked() && available {
                        *r.play = Some(name.clone());
                    }
                    if !available {
                        button.on_hover_text(r.missing_image);
                    }
                });
            }
        }
    }
}

fn truncate(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        return name.to_owned();
    }
    let head: String = name.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

type Occlusion<'a> = Option<(&'a [Shape], u32, bool)>;

fn show_image(ui: &mut Ui, r: &mut Render<'_>, name: &str, width: f32, max_height: f32, occlusion: Occlusion<'_>) {
    match r.media.load(name) {
        Slot::Ready { texture, original, .. } => {
            let size = texture.resolution_vec2();
            let scale = (width / size.x).min(max_height / size.y).min(1.0).max(0.01);
            let shown = size * scale;
            let (texture_id, original) = (texture.id(), *original);
            let rect = ui
                .horizontal(|ui| {
                    ui.add_space(((width - shown.x) / 2.0).max(0.0));
                    ui.add(egui::Image::new((texture_id, shown)).corner_radius(10).sense(Sense::hover())).rect
                })
                .inner;
            if let Some((shapes, active, reveal)) = occlusion {
                // The question side always starts with the masks on; the answer side can switch them off.
                let key = egui::Id::unique("occlusion-masks-off").with(name).with(active).with(shapes.len());
                let off = reveal && ui.memory(|m| m.data.get_temp::<bool>(key)).unwrap_or(false);
                if !reveal {
                    ui.memory_mut(|m| m.data.insert_temp(key, false));
                }
                if !off {
                    paint_masks(ui, rect, original, shapes, active, reveal);
                }
                if reveal {
                    ui.add_space(6.0);
                    let label = r.toggle_masks;
                    ui.horizontal(|ui| {
                        ui.add_space(((width - 190.0) / 2.0).max(0.0));
                        if widgets::soft(ui, r.pal, super::icons::EYE, label).clicked() {
                            ui.memory_mut(|m| m.data.insert_temp(key, !off));
                        }
                    });
                }
            }
        }
        Slot::Loading => {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width.min(240.0), 80.0), Sense::hover());
            ui.painter().rect_filled(rect, 10, r.pal.raised);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        Slot::Failed(why) => {
            let text = match why {
                Failure::Online => r.online_image,
                Failure::Unsupported => r.unsupported_image,
                Failure::Missing | Failure::TooLarge => r.missing_image,
            };
            ui.label(super::widgets::note(super::icons::IMAGE, &truncate(name, 28), 13.0, r.pal.muted));
            ui.label(egui::RichText::new(text).color(r.pal.muted).size(13.0));
        }
    }
}

/// Draw image-occlusion masks over a picture. Hidden shapes are opaque pastel
/// patches; on the answer side the shape being asked about is outlined instead.
fn paint_masks(ui: &Ui, rect: egui::Rect, original: [u32; 2], shapes: &[Shape], active: u32, reveal: bool) {
    const HIDDEN: Color32 = Color32::from_rgb(255, 196, 170);
    const OTHER: Color32 = Color32::from_rgb(255, 230, 150);
    const OUTLINE: Color32 = Color32::from_rgb(235, 110, 80);
    let painter = ui.painter_at(rect);
    // Older Anki stored pixels; newer stores fractions.
    let biggest = shapes
        .iter()
        .flat_map(|s| match &s.kind {
            ShapeKind::Rect { left, top, width, height } => vec![*left, *top, *width, *height],
            ShapeKind::Ellipse { left, top, rx, ry } => vec![*left, *top, *rx, *ry],
            ShapeKind::Polygon(p) => p.iter().flat_map(|(x, y)| [*x, *y]).collect(),
        })
        .fold(0.0f32, f32::max);
    let (sx, sy) = if biggest > 1.5 {
        (rect.width() / original[0].max(1) as f32, rect.height() / original[1].max(1) as f32)
    } else {
        (rect.width(), rect.height())
    };
    let at = |x: f32, y: f32| egui::pos2(rect.left() + x * sx, rect.top() + y * sy);
    for shape in shapes {
        let is_active = shape.group == active;
        let (fill, stroke) = if is_active && reveal {
            (OUTLINE.gamma_multiply(0.18), Stroke::new(2.5, OUTLINE))
        } else if is_active {
            (HIDDEN, Stroke::new(1.5, OUTLINE))
        } else if shape.hide_always {
            (OTHER, Stroke::new(1.0, OTHER.gamma_multiply(0.7)))
        } else {
            continue;
        };
        match &shape.kind {
            ShapeKind::Rect { left, top, width, height } => {
                let r = egui::Rect::from_min_max(at(*left, *top), at(left + width, top + height));
                painter.rect(r, 3, fill, stroke, egui::StrokeKind::Inside);
            }
            ShapeKind::Ellipse { left, top, rx, ry } => {
                // Anki stores the ellipse's top-left corner as left/top.
                let c = at(left + rx, top + ry);
                let points: Vec<egui::Pos2> = (0..48)
                    .map(|i| {
                        let a = i as f32 / 48.0 * std::f32::consts::TAU;
                        egui::pos2(c.x + a.cos() * rx * sx, c.y + a.sin() * ry * sy)
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(points, fill, stroke));
            }
            ShapeKind::Polygon(points) if points.len() >= 3 => {
                let pts: Vec<egui::Pos2> = points.iter().map(|(x, y)| at(*x, *y)).collect();
                painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
            }
            ShapeKind::Polygon(_) => {}
        }
    }
}

/// Text direction of a string, from its first strongly directional letter.
pub fn is_rtl(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_right_to_left_text() {
        assert!(is_rtl("سلام"));
        assert!(is_rtl("123 سلام"));
        assert!(!is_rtl("hello سلام"));
        assert!(!is_rtl(""));
        assert!(!is_rtl("日本語"));
    }
}
