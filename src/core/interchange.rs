// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Importing packages into the library, plus CSV for spreadsheets.

use super::html;
use super::library::{IncomingCard, Library, MergeSummary};
use super::media;
use crate::anki::import::Package;
use std::collections::HashMap;

/// Copy the package's media into the library and merge its cards.
pub fn apply_package(library: &mut Library, mut package: Package) -> Result<MergeSummary, String> {
    let dir = library.media_dir();
    let mut renamed: HashMap<String, String> = HashMap::new();
    for (original, staged) in &package.media {
        let bytes = std::fs::read(staged).map_err(|e| format!("Couldn't import media: {e}"))?;
        let name = media::store(&dir, original, &bytes)
            .map_err(|e| format!("Couldn't save media: {e}"))?;
        if &name != original {
            renamed.insert(original.clone(), name);
        }
    }
    let mut cards = std::mem::take(&mut package.cards);
    if !renamed.is_empty() {
        let rename = |n: &str| renamed.get(n).cloned();
        for c in &mut cards {
            c.front = html::rewrite_media(&c.front, &rename);
            c.back = html::rewrite_media(&c.back, &rename);
        }
    }
    let summary = library.merge_cards(cards);
    for (name, description) in std::mem::take(&mut package.deck_descriptions) {
        if let Some(id) = library.deck_by_name(&super::library::clean_deck_name(&name))
            && library.deck(id).is_some_and(|d| d.description.is_empty())
        {
            library.set_description(id, &description);
        }
    }
    Ok(summary)
}

#[derive(Debug)]
pub struct CsvImport {
    pub cards: Vec<IncomingCard>,
    pub skipped: usize,
}

/// Decode UTF-8, UTF-16 (Excel's "Unicode text") or, as a last resort, Latin-1.
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |data: &[u8], little: bool| {
        let units: Vec<u16> = data
            .chunks_exact(2)
            .map(|p| {
                let pair = [p[0], p[1]];
                if little { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, true),
        [0xfe, 0xff, rest @ ..] => utf16(rest, false),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_owned(),
            Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
        },
    }
}

/// Parse CSV / TSV, including the `#key:value` header lines of Anki text exports.
pub fn parse_csv(text: &str, deck: &str) -> Result<CsvImport, String> {
    let mut delimiter = None;
    let mut is_html = false;
    let mut tags_column = None;
    let mut deck_column = None;
    let mut skip_columns = Vec::new();
    let mut body = text;
    while body.starts_with('#') {
        let (line, rest) = body.split_once('\n').unwrap_or((body, ""));
        let Some((key, value)) = line[1..].trim_end().split_once(':') else { break };
        let column = || value.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        match key.trim().to_ascii_lowercase().as_str() {
            "separator" => {
                delimiter = match value.trim().to_ascii_lowercase().as_str() {
                    "tab" | "\\t" => Some(b'\t'),
                    "comma" | "," => Some(b','),
                    "semicolon" | ";" => Some(b';'),
                    "pipe" | "|" => Some(b'|'),
                    _ => None,
                }
            }
            "html" => is_html = value.trim().eq_ignore_ascii_case("true"),
            "tags column" => tags_column = column(),
            "deck column" => deck_column = column(),
            "guid column" | "notetype column" => skip_columns.extend(column()),
            "columns" | "deck" | "notetype" | "tags" => {}
            _ => break,
        }
        body = rest;
    }
    let delimiter = delimiter.unwrap_or_else(|| {
        let first = body.lines().next().unwrap_or("");
        if first.contains('\t') {
            b'\t'
        } else if first.matches(';').count() > first.matches(',').count() {
            b';'
        } else {
            b','
        }
    });
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(body.as_bytes());
    let mut out = CsvImport {
        cards: Vec::new(),
        skipped: 0,
    };
    for (line, record) in reader.records().enumerate() {
        let record = record.map_err(|e| format!("Couldn't read row {}: {e}", line + 1))?;
        let special: Vec<usize> = skip_columns
            .iter()
            .copied()
            .chain(tags_column)
            .chain(deck_column)
            .collect();
        let plain: Vec<usize> = (0..record.len()).filter(|i| !special.contains(i)).collect();
        let get = |i: Option<usize>| i.and_then(|i| record.get(i)).unwrap_or("").trim();
        let front = get(plain.first().copied());
        let back = get(plain.get(1).copied());
        if line == 0
            && matches!(front.to_ascii_lowercase().as_str(), "front" | "term" | "question" | "word")
            && matches!(back.to_ascii_lowercase().as_str(), "back" | "meaning" | "answer" | "definition")
        {
            if record.get(2).is_some_and(|h| h.trim().eq_ignore_ascii_case("tags")) {
                tags_column = Some(2);
            }
            continue;
        }
        let convert = |s: &str| if is_html { s.to_owned() } else { html::from_editor(s) };
        let (front, back) = (convert(front), convert(back));
        if html::is_blank(&front) || html::is_blank(&back) {
            out.skipped += 1;
            continue;
        }
        let tags = get(tags_column.or_else(|| plain.get(2).copied()))
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let own_deck = get(deck_column);
        out.cards.push(IncomingCard {
            deck: if own_deck.is_empty() { deck.to_owned() } else { own_deck.to_owned() },
            front,
            back,
            tags,
            ..IncomingCard::default()
        });
    }
    if out.cards.is_empty() {
        return Err("No usable rows. Each row needs a term and a meaning.".into());
    }
    Ok(out)
}
