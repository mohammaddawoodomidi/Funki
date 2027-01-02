// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Writes `.apkg` files in the "legacy" layout (schema 11), which every Anki,
//! AnkiMobile and AnkiDroid release can import.

use super::sqlite_read::Value;
use super::sqlite_write::{self, IndexSpec, TableSpec};
use crate::core::html;
use crate::core::model::{Card, Deck, now_ms};
use serde_json::{Map, Value as Json, json};
use sha1::{Digest, Sha1};
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A fixed id so repeated imports into Anki reuse one note type.
pub const FUNKI_NOTE_TYPE: i64 = 1_718_000_000_001;

#[derive(Debug, Default)]
pub struct ExportSummary {
    pub cards: usize,
    pub media: usize,
    pub missing_media: Vec<String>,
}

/// Anki's own guids use a base-91 alphabet that has no space, so a marker
/// containing one can never be confused with part of an imported guid.
const SIBLING_MARK: &str = " #";

/// Anki identifies notes by guid, so sibling cards need distinct ones.
fn encode_guid(card: &Card) -> String {
    if card.ord == 0 {
        card.guid.clone()
    } else {
        format!("{}{SIBLING_MARK}{}", card.guid, card.ord)
    }
}

pub fn decode_guid(guid: &str) -> (String, u32) {
    match guid.rsplit_once(SIBLING_MARK) {
        Some((base, n)) => match n.parse::<u32>() {
            Ok(n) if n > 0 && !base.is_empty() => (base.to_owned(), n),
            _ => (guid.to_owned(), 0),
        },
        None => (guid.to_owned(), 0),
    }
}

fn checksum(text: &str) -> i64 {
    let digest = Sha1::digest(text.as_bytes());
    i64::from(u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]))
}

fn int(v: i64) -> Value {
    Value::Int(v)
}
fn text(v: impl Into<String>) -> Value {
    Value::Text(v.into())
}

fn note_type() -> Json {
    let field = |name: &str, ord: u32| {
        json!({"name": name, "ord": ord, "sticky": false, "rtl": false,
               "font": "Arial", "size": 20, "media": []})
    };
    json!({ FUNKI_NOTE_TYPE.to_string(): {
        "id": FUNKI_NOTE_TYPE, "name": "Funki Basic", "type": 0, "mod": 1_718_000_000,
        "usn": -1, "sortf": 0, "did": 1, "tags": [], "vers": [],
        "flds": [field("Front", 0), field("Back", 1)],
        "tmpls": [{"name": "Card 1", "ord": 0, "qfmt": "{{Front}}",
                   "afmt": "{{FrontSide}}\n\n<hr id=answer>\n\n{{Back}}",
                   "bqfmt": "", "bafmt": "", "did": null}],
        "css": ".card { font-family: arial; font-size: 22px; text-align: center; }\n.cloze { font-weight: bold; color: #7c4dff; }\n",
        "latexPre": "\\documentclass[12pt]{article}\n\\special{papersize=3in,5in}\n\\usepackage[utf8]{inputenc}\n\\usepackage{amssymb,amsmath}\n\\pagestyle{empty}\n\\setlength{\\parindent}{0in}\n\\begin{document}\n",
        "latexPost": "\\end{document}",
        "req": [[0, "any", [0]]]
    }})
}

fn deck_json(id: u64, name: &str, description: &str, now: i64) -> Json {
    json!({"id": id, "name": name, "desc": description, "mod": now / 1000, "usn": -1,
           "lrnToday": [0, 0], "revToday": [0, 0], "newToday": [0, 0], "timeToday": [0, 0],
           "collapsed": false, "browserCollapsed": false, "dyn": 0, "conf": 1,
           "extendNew": 0, "extendRev": 0})
}

fn database(decks: &[&Deck]) -> Result<Vec<u8>, String> {
    let now = now_ms();
    let mut deck_map = Map::new();
    deck_map.insert("1".into(), deck_json(1, "Default", "", now));
    for d in decks {
        deck_map.insert(d.id.to_string(), deck_json(d.id, &d.name, &d.description, now));
    }
    let dconf = json!({"1": {"id": 1, "name": "Default", "mod": 0, "usn": 0,
        "maxTaken": 60, "autoplay": true, "timer": 0, "replayq": true, "dyn": false,
        "new": {"delays": [1, 10], "ints": [1, 4, 0], "initialFactor": 2500,
                "order": 1, "perDay": 20, "bury": false},
        "rev": {"perDay": 200, "ease4": 1.3, "ivlFct": 1, "maxIvl": 36500,
                "bury": false, "hardFactor": 1.2},
        "lapse": {"delays": [10], "mult": 0, "minInt": 1, "leechFails": 8, "leechAction": 1}}});
    let conf = json!({"nextPos": 1, "estTimes": true, "activeDecks": [1], "sortType": "noteFld",
        "timeLim": 0, "sortBackwards": false, "addToCur": true, "curDeck": 1, "newSpread": 0,
        "dueCounts": true, "curModel": FUNKI_NOTE_TYPE, "collapseTime": 1200});

    let mut notes = Vec::new();
    let mut cards = Vec::new();
    let mut guids = HashSet::new();
    let mut ids = HashSet::new();
    for deck in decks {
        for card in &deck.cards {
            let mut id = card.id as i64;
            while !ids.insert(id) {
                id += 1;
            }
            let mut guid = encode_guid(card);
            if !guids.insert(guid.clone()) {
                guid = format!("{guid}-{id}");
                guids.insert(guid.clone());
            }
            // 0x1f separates fields, so it can't appear inside one.
            let front = card.front.replace('\u{1f}', " ");
            let back = card.back.replace('\u{1f}', " ");
            let sort = html::plain_text(&front);
            let tags: Vec<String> = card
                .tags
                .iter()
                .map(|t| t.split_whitespace().collect::<Vec<_>>().join("_"))
                .filter(|t| !t.is_empty())
                .collect();
            let tags = if tags.is_empty() {
                String::new()
            } else {
                format!(" {} ", tags.join(" "))
            };
            let seconds = (card.modified / 1000).max(0);
            notes.push(vec![
                int(id), text(guid), int(FUNKI_NOTE_TYPE), int(seconds), int(-1), text(tags),
                text(format!("{front}\u{1f}{back}")), text(sort.clone()), int(checksum(&sort)),
                int(0), text(""),
            ]);
            let position = cards.len() as i64 + 1;
            // Exported as new cards: study history is personal and is not shared.
            cards.push(vec![
                int(id), int(id), int(deck.id as i64), int(0), int(seconds), int(-1),
                int(0), int(0), int(position), int(0), int(0), int(0), int(0), int(0),
                int(0), int(0), int(0), text(""),
            ]);
        }
    }
    let col = vec![vec![
        int(1), int(now / 1000 / 86_400 * 86_400), int(now), int(now), int(11), int(0), int(0),
        int(0), text(conf.to_string()), text(note_type().to_string()),
        text(Json::Object(deck_map).to_string()), text(dconf.to_string()), text("{}"),
    ]];

    let index = |name, sql, columns| IndexSpec { name, sql, columns };
    sqlite_write::build(vec![
        TableSpec {
            name: "col",
            sql: "CREATE TABLE col (id integer primary key, crt integer not null, mod integer not null, scm integer not null, ver integer not null, dty integer not null, usn integer not null, ls integer not null, conf text not null, models text not null, decks text not null, dconf text not null, tags text not null)",
            rowid_column: Some(0),
            rows: col,
            indexes: vec![],
        },
        TableSpec {
            name: "notes",
            sql: "CREATE TABLE notes (id integer primary key, guid text not null, mid integer not null, mod integer not null, usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null, flags integer not null, data text not null)",
            rowid_column: Some(0),
            rows: notes,
            indexes: vec![
                index("ix_notes_usn", "CREATE INDEX ix_notes_usn on notes (usn)", &[4]),
                index("ix_notes_csum", "CREATE INDEX ix_notes_csum on notes (csum)", &[8]),
            ],
        },
        TableSpec {
            name: "cards",
            sql: "CREATE TABLE cards (id integer primary key, nid integer not null, did integer not null, ord integer not null, mod integer not null, usn integer not null, type integer not null, queue integer not null, due integer not null, ivl integer not null, factor integer not null, reps integer not null, lapses integer not null, left integer not null, odue integer not null, odid integer not null, flags integer not null, data text not null)",
            rowid_column: Some(0),
            rows: cards,
            indexes: vec![
                index("ix_cards_usn", "CREATE INDEX ix_cards_usn on cards (usn)", &[5]),
                index("ix_cards_nid", "CREATE INDEX ix_cards_nid on cards (nid)", &[1]),
                index("ix_cards_sched", "CREATE INDEX ix_cards_sched on cards (did, queue, due)", &[2, 7, 8]),
            ],
        },
        TableSpec {
            name: "revlog",
            sql: "CREATE TABLE revlog (id integer primary key, cid integer not null, usn integer not null, ease integer not null, ivl integer not null, lastIvl integer not null, factor integer not null, time integer not null, type integer not null)",
            rowid_column: Some(0),
            rows: vec![],
            indexes: vec![
                index("ix_revlog_usn", "CREATE INDEX ix_revlog_usn on revlog (usn)", &[2]),
                index("ix_revlog_cid", "CREATE INDEX ix_revlog_cid on revlog (cid)", &[1]),
            ],
        },
        TableSpec {
            name: "graves",
            sql: "CREATE TABLE graves (usn integer not null, oid integer not null, type integer not null)",
            rowid_column: None,
            rows: vec![],
            indexes: vec![],
        },
    ])
    .map_err(|e| e.to_string())
}

fn write_zip(
    out: File,
    db: &[u8],
    media_dir: &Path,
    names: &BTreeSet<String>,
    summary: &mut ExportSummary,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut zip = ZipWriter::new(out);
    let packed = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true);
    let stored = packed.compression_method(CompressionMethod::Stored);
    zip.start_file("collection.anki2", packed)?;
    zip.write_all(db)?;
    let mut index = Map::new();
    for name in names {
        // Only plain files inside the media folder may leave the computer.
        let safe = crate::core::media::sanitize_name(name).filter(|s| s == name);
        let file = safe.and_then(|n| {
            let path = media_dir.join(n);
            let plain = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
            plain.then(|| File::open(path).ok()).flatten()
        });
        let Some(mut file) = file else {
            summary.missing_media.push(name.clone());
            continue;
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let number = index.len().to_string();
        zip.start_file(number.as_str(), stored)?;
        zip.write_all(&bytes)?;
        index.insert(number, Json::String(name.clone()));
        summary.media += 1;
    }
    zip.start_file("media", packed)?;
    zip.write_all(Json::Object(index).to_string().as_bytes())?;
    zip.finish()?.sync_all()?;
    Ok(())
}

/// Export `decks` (a deck and its sub-decks) to `out`. An existing file is only
/// replaced once the new one is complete.
pub fn export_apkg(decks: &[&Deck], media_dir: &Path, out: &Path) -> Result<ExportSummary, String> {
    let mut summary = ExportSummary {
        cards: decks.iter().map(|d| d.cards.len()).sum(),
        ..ExportSummary::default()
    };
    if summary.cards == 0 {
        return Err("No cards to export.".into());
    }
    let db = database(decks)?;
    let names: BTreeSet<String> = decks
        .iter()
        .flat_map(|d| &d.cards)
        .flat_map(|c| html::media_refs(&c.front).into_iter().chain(html::media_refs(&c.back)))
        .collect();
    let mut tmp_name = out.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".part");
    let tmp = out.with_file_name(tmp_name);
    let result = File::create(&tmp)
        .map_err(Into::into)
        .and_then(|f| write_zip(f, &db, media_dir, &names, &mut summary))
        .and_then(|()| std::fs::rename(&tmp, out).map_err(Into::into));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Export failed: {e}"));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_marker_cannot_collide_with_anki_guids() {
        // All of these are legal Anki guids; none may be read as a sibling.
        for guid in ["abc~7", "K&K_kc[~$1", "x#3", "~1", "plain"] {
            assert_eq!(decode_guid(guid), (guid.to_owned(), 0));
        }
        for ord in [0, 1, 12] {
            let card = Card { guid: "abc~7".into(), ord, ..Card::default() };
            assert_eq!(decode_guid(&encode_guid(&card)), ("abc~7".into(), ord));
        }
    }
}
