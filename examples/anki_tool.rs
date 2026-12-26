// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Developer tool used by `tools/verify_with_anki.py` to check Funki's Anki
//! support against the official Anki library.
//!
//!   anki_tool import <package> <data-dir>        import into a library, print JSON
//!   anki_tool export <data-dir> <deck> <out>     export a deck tree to .apkg
//!   anki_tool sample <data-dir> <cards>          create a library with test cards
//!   anki_tool dump <sqlite-file>                 print tables read by Funki

use funki::anki::{export, import, sqlite_read};
use funki::core::{interchange, library::Library};
use serde_json::json;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["import", package, dir] => {
            let mut library = Library::open(Path::new(dir))?;
            let staging = Path::new(dir).join("staging");
            let parsed = import::read_package(Path::new(package), &staging)?;
            let warnings = parsed.warnings.clone();
            let summary = interchange::apply_package(&mut library, parsed)?;
            library.flush()?;
            let cards: Vec<_> = library
                .decks
                .iter()
                .flat_map(|d| d.cards.iter().map(move |c| {
                    json!({"deck": d.name, "front": c.front, "back": c.back, "tags": c.tags,
                           "guid": c.guid, "ord": c.ord})
                }))
                .collect();
            println!("{}", json!({"added": summary.added, "updated": summary.updated,
                "unchanged": summary.unchanged, "kept": summary.kept,
                "warnings": warnings, "cards": cards}));
        }
        ["export", dir, deck, out] => {
            let library = Library::open(Path::new(dir))?;
            let id = library.deck_by_name(deck).ok_or("no such deck")?;
            let tree = library.tree_ids(id);
            let decks: Vec<_> = tree.iter().filter_map(|&i| library.deck(i)).collect();
            let s = export::export_apkg(&decks, &library.media_dir(), Path::new(out))?;
            println!("{}", json!({"cards": s.cards, "media": s.media, "missing": s.missing_media}));
        }
        ["sample", dir, count] => {
            let mut library = Library::open(Path::new(dir))?;
            let deck = library.ensure_deck("Sample::Words");
            funki::core::media::store(&library.media_dir(), "dot.png", b"\x89PNG-sample")?;
            for i in 0..count.parse::<usize>()? {
                // A few very long fields exercise SQLite overflow pages.
                let long = if i % 97 == 0 { "long text ".repeat(1500) } else { String::new() };
                let picture = if i == 0 { "<img src=\"dot.png\">" } else { "" };
                library.add_card(deck, format!("term {i} ünïcødé 漢字"),
                    format!("meaning {i} {long}{picture}"), vec!["sample".into()], None)?;
            }
            library.flush()?;
        }
        ["dump", file] => {
            let db = sqlite_read::Database::open(std::fs::read(file)?)?;
            let mut tables = serde_json::Map::new();
            for name in std::io::read_to_string(std::io::stdin())?.split_whitespace() {
                let rows: Vec<Vec<serde_json::Value>> = db.table(name)?.rows.into_iter().map(|r| {
                    r.into_iter().map(|v| match v {
                        sqlite_read::Value::Null => serde_json::Value::Null,
                        sqlite_read::Value::Int(i) => i.into(),
                        sqlite_read::Value::Real(f) => f.into(),
                        sqlite_read::Value::Text(s) => s.into(),
                        sqlite_read::Value::Blob(b) => json!({"blob": b}),
                    }).collect()
                }).collect();
                tables.insert(name.to_owned(), rows.into());
            }
            println!("{}", serde_json::Value::Object(tables));
        }
        _ => return Err("unknown command; see the comment at the top of anki_tool.rs".into()),
    }
    Ok(())
}
