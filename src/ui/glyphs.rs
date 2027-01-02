// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! A test that every character the interface can show has a glyph in the bundled fonts (or in the
//! fonts egui adds as a fallback), so nothing is drawn as an empty box or a stray mark.

use super::i18n;
use super::theme;
use eframe::egui::FontDefinitions;
use std::collections::BTreeSet;

fn faces(bytes: Vec<&'static [u8]>) -> Vec<ttf_parser::Face<'static>> {
    bytes.into_iter().map(|b| ttf_parser::Face::parse(b, 0).expect("font parses")).collect()
}

/// The fonts egui itself adds after ours.
fn fallback_fonts() -> Vec<&'static [u8]> {
    let defs = FontDefinitions::default();
    let mut out = Vec::new();
    for data in defs.font_data.values() {
        // Copied once and kept for the rest of the test run.
        let bytes: &'static [u8] = Box::leak((*data.font).as_ref().to_vec().into_boxed_slice());
        out.push(bytes);
    }
    out
}

/// Characters that are never drawn: spaces, line breaks and the marks that steer Persian text.
fn invisible(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FE0F}')
}

fn missing(text: &str, faces: &[ttf_parser::Face<'static>]) -> BTreeSet<char> {
    text.chars().filter(|c| !invisible(*c) && !faces.iter().any(|f| f.glyph_index(*c).is_some())).collect()
}

fn text_faces() -> Vec<ttf_parser::Face<'static>> {
    let mut all: Vec<&'static [u8]> = vec![theme::INTER_REGULAR, theme::INTER_BOLD, theme::VAZIR_REGULAR, theme::VAZIR_BOLD];
    all.extend(fallback_fonts());
    faces(all)
}

#[test]
fn every_interface_string_can_be_drawn() {
    let faces = text_faces();
    let mut bad = Vec::new();
    for (key, row) in i18n::rows() {
        for (lang, text) in ["en", "de", "es", "tr"].iter().zip(row) {
            let gone = missing(text, &faces);
            if !gone.is_empty() {
                bad.push(format!("{key} ({lang}): {gone:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "characters without a glyph: {bad:#?}");
}

#[test]
fn every_icon_is_in_the_icon_font() {
    let font = faces(vec![include_bytes!("../../assets/fonts/funki-icons.ttf")]);
    let source = std::fs::read_to_string("src/ui/icons.rs").expect("icons.rs");
    let mut count = 0;
    let mut bad = Vec::new();
    for part in source.split("\\u{").skip(1) {
        let code = part.split('}').next().unwrap_or("");
        let c = u32::from_str_radix(code, 16).ok().and_then(char::from_u32).expect("a valid icon code");
        count += 1;
        if font[0].glyph_index(c).is_none() {
            bad.push(code.to_owned());
        }
    }
    assert!(count > 50, "found only {count} icons");
    assert!(bad.is_empty(), "icons missing from the font: {bad:?}");
}

#[test]
fn text_in_the_code_has_glyphs_and_icons_are_only_drawn_with_the_icon_font() {
    let faces = text_faces();
    let icons = &faces_of_icons();
    let mut bad = Vec::new();
    for entry in std::fs::read_dir("src/ui").expect("src/ui") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("icons.rs") || path.ends_with("glyphs.rs") || path.ends_with("i18n.rs")
            // Sample text in other scripts (demo cards and a test); card text in any script is
            // drawn with fonts found on the computer, see `fonts.rs`.
            || path.ends_with("dev.rs") || path.ends_with("content.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("read");
        for (n, line) in source.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            // Only the string literals of the line.
            for literal in line.split('"').skip(1).step_by(2) {
                let gone = missing(literal, &faces);
                // Private-use characters written in code belong to the icon font and are drawn with it.
                let gone: BTreeSet<char> = gone.into_iter().filter(|c| icons[0].glyph_index(*c).is_none()).collect();
                if !gone.is_empty() {
                    bad.push(format!("{}:{}: {gone:?}", path.display(), n + 1));
                }
            }
        }
    }
    assert!(bad.is_empty(), "characters without a glyph in the code: {bad:#?}");
}

fn faces_of_icons() -> Vec<ttf_parser::Face<'static>> {
    faces(vec![include_bytes!("../../assets/fonts/funki-icons.ttf")])
}
