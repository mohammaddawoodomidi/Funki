// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Fonts for every script. Funki bundles Latin, Greek, Cyrillic and Arabic/Persian
//! fonts; for anything else (Chinese, Japanese, Korean, Thai, Hebrew, Devanagari,
//! …) it looks the missing letters up in the fonts installed on the computer,
//! on a background thread, and adds them as fallbacks. Nothing is bundled for
//! them because those fonts are tens of megabytes.

use eframe::egui::{self, FontData, FontId};
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;

pub struct Found {
    pub name: String,
    pub data: Vec<u8>,
    pub index: u32,
}

pub struct Fallbacks {
    /// Fonts found so far, in the order they were added.
    pub extras: Vec<(String, Arc<FontData>)>,
    checked: HashSet<char>,
    asked: HashSet<char>,
    to_worker: Option<Sender<Vec<char>>>,
    from_worker: Option<Receiver<Vec<Found>>>,
    /// Characters no installed font could draw. Shown to the person once.
    pub unresolved: Vec<char>,
    /// Progress of the incremental scan of the whole library: (content revision, deck, card, notes done).
    cursor: (u64, usize, usize, usize),
}

fn needs_lookup(c: char) -> bool {
    let n = u32::from(c);
    // ASCII and Latin are bundled. Colour emoji can't be drawn by egui, and
    // invisible format characters are stripped before display.
    n > 0x24F && n < 0x1F000 && !c.is_control() && !matches!(n, 0x200B..=0x200F | 0x2028..=0x202F | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF)
}

impl Fallbacks {
    pub fn new() -> Self {
        Self { extras: Vec::new(), checked: HashSet::new(), asked: HashSet::new(), to_worker: None, from_worker: None, unresolved: Vec::new(), cursor: (u64::MAX, 0, 0, 0) }
    }

    /// Notice characters in `text` that no loaded font can draw and ask for fonts that can.
    pub fn scan(&mut self, ctx: &egui::Context, text: &str) {
        let mut missing = Vec::new();
        for c in text.chars() {
            if c.is_ascii() || !needs_lookup(c) || !self.checked.insert(c) {
                continue;
            }
            let id = FontId::proportional(14.0);
            if !ctx.fonts_mut(|f| f.has_glyph(&id, c)) {
                missing.push(c);
            }
        }
        if !missing.is_empty() {
            self.request(ctx, missing);
        }
    }

    /// Looks through the library a slice at a time (a few hundred cards per frame) so
    /// every deck, card and note is covered, not only what is on screen. Returns true
    /// while work remains.
    pub fn scan_library(&mut self, ctx: &egui::Context, lib: &funki::core::library::Library) -> bool {
        const BUDGET: usize = 60_000; // characters per frame
        if self.cursor.0 != lib.content_revision {
            self.cursor = (lib.content_revision, 0, 0, 0);
        }
        let mut spent = 0;
        let mut gathered = String::new();
        let (_, deck, card, note) = &mut self.cursor;
        while *deck < lib.decks.len() && spent < BUDGET {
            let d = &lib.decks[*deck];
            if *card == 0 {
                gathered.push_str(&d.name);
            }
            while *card < d.cards.len() && spent < BUDGET {
                let c = &d.cards[*card];
                spent += c.front.len() + c.back.len();
                gathered.push_str(&c.front);
                gathered.push_str(&c.back);
                *card += 1;
            }
            if *card >= d.cards.len() {
                *deck += 1;
                *card = 0;
            }
        }
        if *deck >= lib.decks.len() {
            while *note < lib.notes.len() && spent < BUDGET {
                let n = &lib.notes[*note];
                spent += n.title.len() + n.body.len();
                gathered.push_str(&n.title);
                gathered.push_str(&n.body);
                *note += 1;
            }
        }
        let more = *deck < lib.decks.len() || *note < lib.notes.len();
        if gathered.contains('&') {
            gathered = funki::core::html::decode(&gathered);
        }
        self.scan(ctx, &gathered);
        more
    }

    fn request(&mut self, ctx: &egui::Context, chars: Vec<char>) {
        let chars: Vec<char> = chars.into_iter().filter(|c| self.asked.insert(*c)).collect();
        if chars.is_empty() {
            return;
        }
        if self.to_worker.is_none() {
            let (tx, rx) = channel::<Vec<char>>();
            let (found_tx, found_rx) = channel::<Vec<Found>>();
            let repaint = ctx.clone();
            let spawned = std::thread::Builder::new().name("font-lookup".into()).spawn(move || {
                let mut db = fontdb::Database::new();
                let mut loaded = false;
                for chars in rx {
                    if !loaded {
                        db.load_system_fonts();
                        loaded = true;
                    }
                    let found = find_fonts(&db, &chars);
                    if found_tx.send(found).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            });
            if spawned.is_err() {
                return;
            }
            self.to_worker = Some(tx);
            self.from_worker = Some(found_rx);
        }
        if let Some(tx) = &self.to_worker {
            let _ = tx.send(chars);
        }
    }

    /// Install fonts the worker found. Returns true when the font set changed.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.from_worker else { return false };
        let mut changed = false;
        while let Ok(found) = rx.try_recv() {
            for f in found {
                if self.extras.iter().any(|(n, _)| *n == f.name) {
                    continue;
                }
                let mut data = FontData::from_owned(f.data);
                data.index = f.index;
                self.extras.push((f.name, Arc::new(data)));
                changed = true;
            }
        }
        if changed {
            super::theme::install_fonts(ctx, &self.extras);
        }
        changed
    }

    /// After a poll, characters that are still not drawable are remembered as unresolved.
    pub fn settle(&mut self, ctx: &egui::Context) {
        let id = FontId::proportional(14.0);
        let still: Vec<char> = self.asked.iter().copied().filter(|c| !ctx.fonts_mut(|f| f.has_glyph(&id, *c))).collect();
        self.unresolved = still;
    }
}

/// Pick installed fonts that together cover `wanted`, preferring regular upright faces.
fn find_fonts(db: &fontdb::Database, wanted: &[char]) -> Vec<Found> {
    let mut candidates: Vec<&fontdb::FaceInfo> = db
        .faces()
        .filter(|f| f.style == fontdb::Style::Normal && !f.monospaced && (300..=500).contains(&f.weight.0))
        .collect();
    candidates.sort_by_key(|f| (f.weight.0.abs_diff(400), f.families.first().map(|n| n.0.clone())));
    let mut remaining: Vec<char> = wanted.to_vec();
    let mut out = Vec::new();
    for info in candidates.into_iter().take(6000) {
        if remaining.is_empty() {
            break;
        }
        let covered: Vec<char> = db
            .with_face_data(info.id, |data, index| {
                ttf_parser::Face::parse(data, index)
                    .map(|face| remaining.iter().copied().filter(|c| face.glyph_index(*c).is_some()).collect::<Vec<_>>())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        if covered.is_empty() {
            continue;
        }
        let Some((bytes, index)) = db.with_face_data(info.id, |data, index| (data.to_vec(), index)) else { continue };
        let family = info.families.first().map_or("system", |f| f.0.as_str());
        out.push(Found { name: format!("system:{family}:{index}"), data: bytes, index });
        remaining.retain(|c| !covered.contains(c));
    }
    out
}
