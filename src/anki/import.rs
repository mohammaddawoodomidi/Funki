// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Reads Anki packages in all three published layouts:
//! `collection.anki2`, `collection.anki21` and the zstd-compressed `anki21b`.

use super::proto::{self, Field};
use super::sqlite_read::{Database, Value};
use super::template::{self, Context, Side};
use crate::core::dedupe;
use crate::core::html;
use crate::core::ioe;
use crate::core::library::IncomingCard;
use crate::core::media;
use serde_json::Value as Json;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

const MAX_COLLECTION: u64 = 1 << 30;
const MAX_MEDIA_INDEX: u64 = 64 << 20;
/// Largest occlusion mask file read as text.
const MAX_MASK_BYTES: u64 = 4 << 20;
const MAX_TOTAL_MEDIA: u64 = 8 << 30;

/// A parsed package. Media is unpacked into a staging folder that is removed
/// when this value is dropped.
#[derive(Debug)]
pub struct Package {
    pub cards: Vec<IncomingCard>,
    pub deck_descriptions: Vec<(String, String)>,
    /// Name used by the cards → unpacked file.
    pub media: HashMap<String, PathBuf>,
    pub warnings: Vec<String>,
    staging: PathBuf,
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.staging);
    }
}

type Result<T> = std::result::Result<T, String>;

fn read_limited(reader: impl Read, limit: u64, what: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("Couldn't read {what}: {e}"))?;
    if out.len() as u64 > limit {
        return Err(format!("{what} is too large to import."));
    }
    Ok(out)
}

fn entry(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let file = zip
        .by_name(name)
        .map_err(|e| format!("Couldn't open {name} inside the package: {e}"))?;
    read_limited(file, limit, name)
}

fn unzstd(bytes: &[u8], limit: u64, what: &str) -> Result<Vec<u8>> {
    let decoder = ruzstd::decoding::StreamingDecoder::new(bytes)
        .map_err(|e| format!("Couldn't decompress {what}: {e}"))?;
    read_limited(decoder, limit, what)
}

struct Template {
    question: String,
    answer: String,
}

struct NoteType {
    cloze: bool,
    fields: Vec<String>,
    templates: BTreeMap<u32, Template>,
}

struct Collection {
    note_types: HashMap<i64, NoteType>,
    /// Deck id → (name, description).
    decks: HashMap<i64, (String, String)>,
}

fn db_err(e: super::sqlite_read::Error) -> String {
    format!("Couldn't read the deck file ({e}).")
}

/// Schema 11 keeps note types and decks as JSON in the `col` table.
fn load_json_metadata(db: &Database) -> Result<Option<Collection>> {
    let col = db.table("col").map_err(db_err)?;
    let (models, decks) = (
        col.col("models").map_err(db_err)?,
        col.col("decks").map_err(db_err)?,
    );
    let Some(row) = col.rows.first() else {
        return Err("The deck file is empty.".into());
    };
    let models: Json = serde_json::from_str(&row[models].as_text()).unwrap_or(Json::Null);
    let Some(models) = models.as_object().filter(|m| !m.is_empty()) else {
        return Ok(None);
    };
    let text = |v: &Json, key: &str| v[key].as_str().unwrap_or("").to_owned();
    let mut note_types = HashMap::new();
    for (id, m) in models {
        let mut fields: Vec<(u64, String)> = m["flds"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (f["ord"].as_u64().unwrap_or(0), text(f, "name")))
            .collect();
        fields.sort();
        let templates = m["tmpls"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| {
                (
                    t["ord"].as_u64().unwrap_or(0) as u32,
                    Template {
                        question: text(t, "qfmt"),
                        answer: text(t, "afmt"),
                    },
                )
            })
            .collect();
        note_types.insert(
            id.parse().unwrap_or(0),
            NoteType {
                cloze: m["type"].as_i64() == Some(1),
                fields: fields.into_iter().map(|f| f.1).collect(),
                templates,
            },
        );
    }
    let decks: Json = serde_json::from_str(&row[decks].as_text()).unwrap_or(Json::Null);
    let decks = decks
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, d)| (id.parse().unwrap_or(0), (text(d, "name"), text(d, "desc"))))
        .collect();
    Ok(Some(Collection { note_types, decks }))
}

/// Schema 15+ keeps them in their own tables with protobuf settings.
fn load_table_metadata(db: &Database) -> Result<Collection> {
    let mut note_types = HashMap::new();
    let table = db.table("notetypes").map_err(db_err)?;
    let (id, config) = (
        table.col("id").map_err(db_err)?,
        table.col("config").map_err(db_err)?,
    );
    for row in &table.rows {
        note_types.insert(
            row[id].as_i64(),
            NoteType {
                cloze: proto::get_varint(row[config].as_blob(), 1) == Some(1),
                fields: Vec::new(),
                templates: BTreeMap::new(),
            },
        );
    }
    let table = db.table("fields").map_err(db_err)?;
    let (ntid, ord, name) = (
        table.col("ntid").map_err(db_err)?,
        table.col("ord").map_err(db_err)?,
        table.col("name").map_err(db_err)?,
    );
    let mut rows: Vec<&Vec<Value>> = table.rows.iter().collect();
    rows.sort_by_key(|r| (r[ntid].as_i64(), r[ord].as_i64()));
    for row in rows {
        if let Some(nt) = note_types.get_mut(&row[ntid].as_i64()) {
            nt.fields.push(row[name].as_text());
        }
    }
    let table = db.table("templates").map_err(db_err)?;
    let (ntid, ord, config) = (
        table.col("ntid").map_err(db_err)?,
        table.col("ord").map_err(db_err)?,
        table.col("config").map_err(db_err)?,
    );
    for row in &table.rows {
        if let Some(nt) = note_types.get_mut(&row[ntid].as_i64()) {
            let blob = row[config].as_blob();
            nt.templates.insert(
                row[ord].as_i64() as u32,
                Template {
                    question: proto::get_str(blob, 1).unwrap_or_default(),
                    answer: proto::get_str(blob, 2).unwrap_or_default(),
                },
            );
        }
    }
    let table = db.table("decks").map_err(db_err)?;
    let (id, name) = (
        table.col("id").map_err(db_err)?,
        table.col("name").map_err(db_err)?,
    );
    let kind = table.col("kind").ok();
    let decks = table
        .rows
        .iter()
        .map(|row| {
            let description = kind
                .and_then(|k| proto::fields(row[k].as_blob()))
                .and_then(|f| {
                    f.into_iter().find_map(|(n, v)| match v {
                        Field::Bytes(b) if n == 1 => proto::get_str(b, 4),
                        _ => None,
                    })
                })
                .unwrap_or_default();
            (
                row[id].as_i64(),
                (row[name].as_text().replace('\u{1f}', "::"), description),
            )
        })
        .collect();
    Ok(Collection { note_types, decks })
}

struct NoteRow {
    guid: String,
    note_type: i64,
    modified: i64,
    tags: Vec<String>,
    fields: Vec<String>,
}

fn convert(db: &Database, warnings: &mut Vec<String>) -> Result<(Vec<IncomingCard>, Vec<(String, String)>)> {
    let meta = match load_json_metadata(db)? {
        Some(m) => m,
        None if db.has_table("notetypes") => load_table_metadata(db)?,
        None => return Err("The package has no note types.".into()),
    };

    let table = db.table("notes").map_err(db_err)?;
    let c = |n: &str| table.col(n).map_err(db_err);
    let (id, mid, flds) = (c("id")?, c("mid")?, c("flds")?);
    // Everything else is optional: a deck without these columns is still a deck.
    let (guid, modified, tags) = (table.col_opt("guid"), table.col_opt("mod"), table.col_opt("tags"));
    let (mut repaired, mut damaged) = (0usize, 0usize);
    let notes: HashMap<i64, NoteRow> = table
        .rows
        .iter()
        .map(|r| {
            let raw_fields: Vec<String> = r[flds].as_text().split('\u{1f}').map(str::to_owned).collect();
            let fields: Vec<String> = raw_fields.iter().map(|f| html::repair_mojibake(f).unwrap_or_else(|| f.clone())).collect();
            repaired += usize::from(fields != raw_fields);
            damaged += usize::from(fields.iter().any(|f| html::has_undisplayable(f)));
            let fields_for_id = raw_fields;
            let mut guid = guid.map(|g| r[g].as_text()).unwrap_or_default();
            if guid.trim().is_empty() {
                // No usable id: derive a stable one from the content, so importing the
                // same deck twice updates rather than duplicates.
                guid = format!("f{}", media::short_hash(fields_for_id.join("\u{1f}").as_bytes()));
            }
            (
                r[id].as_i64(),
                NoteRow {
                    guid,
                    note_type: r[mid].as_i64(),
                    modified: modified.map_or(0, |m| r[m].as_i64()).saturating_mul(1000),
                    tags: tags.map_or(String::new(), |t| r[t].as_text()).split_whitespace().map(str::to_owned).collect(),
                    fields,
                },
            )
        })
        .collect();
    if repaired > 0 {
        warnings.push(format!("{repaired} notes had text that had been saved in the wrong encoding; Funki repaired it."));
    }
    if damaged > 0 {
        warnings.push(format!(
            "{damaged} notes contain symbols from a special font or damaged text (the deck itself stores them that way, so no font can show them correctly)."
        ));
    }

    let table = db.table("cards").map_err(db_err)?;
    let c = |n: &str| table.col(n).map_err(db_err);
    let (id, nid, did, ord) = (c("id")?, c("nid")?, c("did")?, c("ord")?);
    let odid = table.col_opt("odid");
    let mut rows: Vec<&Vec<Value>> = table.rows.iter().collect();
    // New cards are created in note order, then template order.
    rows.sort_by_key(|r| (r[nid].as_i64(), r[ord].as_i64(), r[id].as_i64()));

    let (mut occlusion, mut empty, mut broken, mut scripted) = (0, 0, 0, 0);
    let mut cards = Vec::new();
    for row in rows {
        let Some(note) = notes.get(&row[nid].as_i64()) else {
            broken += 1;
            continue;
        };
        let Some(nt) = meta.note_types.get(&note.note_type) else {
            broken += 1;
            continue;
        };
        let card_ord = u32::try_from(row[ord].as_i64()).unwrap_or(0);
        let template = if nt.cloze {
            nt.templates.values().next()
        } else {
            nt.templates.get(&card_ord)
        };
        let Some(template) = template else {
            broken += 1;
            continue;
        };
        // Image Occlusion Enhanced keeps its masks in picture files; they are read after unpacking.
        if let Some((front, back)) = ioe_card(&nt.fields, &note.fields) {
            let original = odid.map_or(0, |o| row[o].as_i64());
            let deck_id = if original != 0 { original } else { row[did].as_i64() };
            cards.push(IncomingCard {
                deck: meta.decks.get(&deck_id).map_or_else(|| "Imported".to_owned(), |d| d.0.clone()),
                guid: note.guid.clone(),
                ord: card_ord,
                front,
                back,
                tags: note.tags.clone(),
                modified: note.modified,
            });
            continue;
        }
        if template.question.contains("image-occlusion")
            || note.fields.iter().any(|f| f.contains("::image-occlusion:"))
        {
            match occlusion_card(&nt.fields, &note.fields, card_ord) {
                Some((front, back)) => {
                    let original = odid.map_or(0, |o| row[o].as_i64());
                    let deck_id = if original != 0 { original } else { row[did].as_i64() };
                    cards.push(IncomingCard {
                        deck: meta
                            .decks
                            .get(&deck_id)
                            .map_or_else(|| "Imported".to_owned(), |d| d.0.clone()),
                        guid: note.guid.clone(),
                        ord: card_ord,
                        front,
                        back,
                        tags: note.tags.clone(),
                        modified: note.modified,
                    });
                }
                None => occlusion += 1,
            }
            continue;
        }
        if template.question.to_ascii_lowercase().contains("<script") {
            scripted += 1;
        }
        let original = odid.map_or(0, |o| row[o].as_i64());
        let deck_id = if original != 0 { original } else { row[did].as_i64() };
        let deck = meta
            .decks
            .get(&deck_id)
            .map_or_else(|| "Imported".to_owned(), |d| d.0.clone());
        let mut fields: HashMap<String, String> = nt
            .fields
            .iter()
            .cloned()
            .zip(note.fields.iter().cloned())
            .collect();
        fields.insert("Tags".into(), html::escape(&note.tags.join(" ")));
        fields.insert("Deck".into(), html::escape(&deck));
        fields.insert(
            "Subdeck".into(),
            html::escape(deck.rsplit("::").next().unwrap_or("")),
        );
        let cloze = nt.cloze.then(|| card_ord + 1);
        let front = template::render(
            &template.question,
            &Context {
                fields: &fields,
                side: Side::Front,
                cloze,
                front_side: "",
            },
        );
        if html::is_blank(&front) {
            empty += 1;
            continue;
        }
        let back = template::render_answer(&template.answer, &fields, cloze);
        // Funki's own exports encode the template number in the guid.
        let (guid, ord) = if note.note_type == super::export::FUNKI_NOTE_TYPE {
            super::export::decode_guid(&note.guid)
        } else {
            (note.guid.clone(), card_ord)
        };
        cards.push(IncomingCard {
            deck,
            guid,
            ord,
            front: front.trim().to_owned(),
            back,
            tags: note.tags.clone(),
            modified: note.modified,
        });
    }
    // Anki makes a second, reversed card for many note types. A Funki card flips and tests ask both
    // ways, so the twin would only show the meaning as a term and double the deck.
    let (twins, duplicates) = {
        let mut deck_numbers: HashMap<&str, u64> = HashMap::new();
        let items: Vec<dedupe::Item> = cards
            .iter()
            .map(|c| {
                let next = deck_numbers.len() as u64;
                let deck = *deck_numbers.entry(c.deck.as_str()).or_insert(next);
                dedupe::Item { deck, guid: &c.guid, ord: c.ord, front: &c.front, back: &c.back }
            })
            .collect();
        let found = dedupe::find(&items);
        let drop = found.all();
        let counts = (found.twins.len(), found.duplicates.len());
        let mut position = 0;
        cards.retain(|_| {
            position += 1;
            !drop.contains(&(position - 1))
        });
        counts
    };
    for (count, message) in [
        (twins, "reversed twin cards were merged into their original card (a Funki card flips, and tests ask both ways)"),
        (duplicates, "duplicate cards were skipped"),
        (occlusion, "image-occlusion cards without a usable picture or masks were skipped"),
        (empty, "cards with an empty front were skipped"),
        (broken, "damaged cards were skipped"),
        (scripted, "cards contain scripts. Funki doesn't run them, but show/hide buttons still work; check how they look"),
    ] {
        if count > 0 {
            warnings.push(format!("{count} {message}."));
        }
    }
    let descriptions = meta
        .decks
        .into_values()
        .filter(|(_, d)| !html::is_blank(d))
        .map(|(n, d)| (n, html::plain_text(&d)))
        .collect();
    Ok((cards, descriptions))
}

/// Numbered zip entry → original file name.
fn media_index(bytes: &[u8], modern: bool) -> Result<Vec<(String, String)>> {
    if modern {
        let bytes = unzstd(bytes, MAX_MEDIA_INDEX, "the media list")?;
        let entries = proto::fields(&bytes).ok_or("The media list is damaged.")?;
        Ok(entries
            .into_iter()
            .filter_map(|(n, f)| match f {
                Field::Bytes(b) if n == 1 => Some(b),
                _ => None,
            })
            .enumerate()
            .filter_map(|(i, b)| {
                let number = proto::get_varint(b, 255).unwrap_or(i as u64);
                Some((number.to_string(), proto::get_str(b, 1)?))
            })
            .collect())
    } else {
        let map: HashMap<String, String> =
            serde_json::from_slice(bytes).map_err(|_| "The media list is damaged.")?;
        Ok(map.into_iter().collect())
    }
}

/// Parse `path`, unpacking media into the new folder `staging`.
pub fn read_package(path: &Path, staging: &Path) -> Result<Package> {
    let file = File::open(path).map_err(|e| format!("Couldn't open the file: {e}"))?;
    let mut zip = ZipArchive::new(file)
        .map_err(|_| "This isn't a valid Anki package (it may be incomplete).".to_owned())?;
    let has = |zip: &ZipArchive<File>, n: &str| zip.index_for_name(n).is_some();
    let version = if has(&zip, "meta") {
        let meta = entry(&mut zip, "meta", 1024)?;
        proto::get_varint(&meta, 1).unwrap_or(0)
    } else {
        0
    };
    if version > 3 {
        return Err("This package is from a newer Anki. In Anki, export again with “Support older Anki versions” ticked."
            .into());
    }
    // Newest first: older files in the same zip are only "please update" stubs.
    let name = ["collection.anki21b", "collection.anki21", "collection.anki2"]
        .into_iter()
        .find(|n| has(&zip, n))
        .ok_or("No Anki collection was found in this file.")?;
    let modern = name.ends_with('b');
    let mut collection = entry(&mut zip, name, MAX_COLLECTION)?;
    if modern {
        collection = unzstd(&collection, MAX_COLLECTION, "the collection")?;
    }
    let db = Database::open(collection).map_err(db_err)?;
    let mut warnings = Vec::new();
    let (cards, deck_descriptions) = convert(&db, &mut warnings)?;
    drop(db);

    std::fs::create_dir_all(staging).map_err(|e| format!("Couldn't prepare import: {e}"))?;
    let mut package = Package {
        cards,
        deck_descriptions,
        media: HashMap::new(),
        warnings,
        staging: staging.to_owned(),
    };
    let wanted: std::collections::HashSet<String> = package
        .cards
        .iter()
        .flat_map(|c| {
            html::media_refs(&c.front)
                .into_iter()
                .chain(html::media_refs(&c.back))
                .chain(ioe::mask_names(&c.front))
                .chain(ioe::mask_names(&c.back))
        })
        .collect();
    if has(&zip, "media") && !wanted.is_empty() {
        let raw = entry(&mut zip, "media", MAX_MEDIA_INDEX)?;
        let mut total = 0u64;
        let mut failed = 0;
        let mut staged = 0usize;
        // Referenced name → exact or, failing that, loosely matching package entry.
        let index = media_index(&raw, version == 3)?;
        let mut folded: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, (_, original)) in index.iter().enumerate() {
            folded.entry(media::fold_key(original)).or_default().push(i);
        }
        let exact: HashMap<&str, usize> = index.iter().enumerate().map(|(i, (_, o))| (o.as_str(), i)).collect();
        let mut wanted_by_entry: HashMap<usize, Vec<&String>> = HashMap::new();
        for w in &wanted {
            let hit = exact.get(w.as_str()).copied().or_else(|| {
                folded.get(&media::fold_key(w)).and_then(|v| (v.len() == 1).then(|| v[0]))
            });
            if let Some(i) = hit {
                wanted_by_entry.entry(i).or_default().push(w);
            }
        }
        for (i, (number, _)) in index.iter().enumerate() {
            let Some(names) = wanted_by_entry.get(&i) else { continue };
            let bytes = entry(&mut zip, number, media::MAX_MEDIA_BYTES).and_then(|b| {
                if version == 3 {
                    unzstd(&b, media::MAX_MEDIA_BYTES, "a media file")
                } else {
                    Ok(b)
                }
            });
            let Ok(bytes) = bytes else {
                failed += 1;
                continue;
            };
            total += bytes.len() as u64;
            if total > MAX_TOTAL_MEDIA {
                return Err("The package's media is too large to import.".into());
            }
            // The staged name is our own number, never a name from the file.
            let target = staging.join(format!("m{staged}"));
            staged += 1;
            std::fs::write(&target, bytes)
                .map_err(|e: io::Error| format!("Couldn't unpack media: {e}"))?;
            for name in names {
                package.media.insert((*name).clone(), target.clone());
            }
        }
        if failed > 0 {
            package.warnings.push(format!("{failed} media files couldn't be read."));
        }
    }
    // Turn Image Occlusion Enhanced masks into Funki occlusion shapes now that the files are here.
    let mut unusable = 0;
    let media = &package.media;
    let read = |name: &str| {
        let path = media.get(name)?;
        (std::fs::metadata(path).ok()?.len() <= MAX_MASK_BYTES).then(|| std::fs::read_to_string(path).ok()).flatten()
    };
    package.cards.retain_mut(|card| {
        for face in [&mut card.front, &mut card.back] {
            if !face.contains("data-funki-ioe") {
                continue;
            }
            match ioe::resolve(face, &read) {
                Some(done) => *face = done,
                None => {
                    unusable += 1;
                    return false;
                }
            }
        }
        true
    });
    let missing = wanted.iter().filter(|w| !package.media.contains_key(*w)).count();
    if package.media.keys().any(|n| wanted.contains(n)) {
        // The mask files have done their job; only what cards still show is kept.
        let shown: std::collections::HashSet<String> = package
            .cards
            .iter()
            .flat_map(|c| html::media_refs(&c.front).into_iter().chain(html::media_refs(&c.back)))
            .collect();
        package.media.retain(|name, _| shown.contains(name));
    }
    if unusable > 0 {
        package.warnings.push(format!("{unusable} image-occlusion cards without a usable picture or masks were skipped."));
    }
    if missing > 0 {
        package
            .warnings
            .push(format!("{missing} pictures or sounds are not included in the package."));
    }
    if package.cards.is_empty() {
        let mut message = "No cards could be imported.".to_owned();
        for w in &package.warnings {
            message.push(' ');
            message.push_str(w);
        }
        return Err(message);
    }
    Ok(package)
}

/// Both faces of an Image Occlusion Enhanced card, with the masks still to be read (see `ioe`).
/// `None` when the note is of another kind.
fn ioe_card(names: &[String], values: &[String]) -> Option<(String, String)> {
    let index = |name: &str| names.iter().position(|n| n.trim().eq_ignore_ascii_case(name));
    let field = |name: &str| index(name).and_then(|i| values.get(i)).map_or("", |v| v.trim());
    let (question, answer) = (index("Question Mask")?, index("Answer Mask")?);
    index("Image")?;
    let picture = html::media_refs(field("Image")).into_iter().next()?;
    let mask = |i: usize| html::media_refs(values.get(i).map_or("", String::as_str)).into_iter().next();
    let (question_mask, answer_mask) = (mask(question)?, mask(answer).unwrap_or_default());
    let (header, footer) = (field("Header"), field("Footer"));
    let mut front = String::new();
    if !html::is_blank(header) {
        front.push_str(&format!("<div>{header}</div>"));
    }
    front.push_str(&ioe::pending_html(&picture, false, &question_mask, &answer_mask));
    if !html::is_blank(footer) {
        front.push_str(&format!("<div>{footer}</div>"));
    }
    let mut back = front.replacen(
        &ioe::pending_html(&picture, false, &question_mask, &answer_mask),
        &ioe::pending_html(&picture, true, &question_mask, &answer_mask),
        1,
    );
    for label in ["Remarks", "Sources", "Extra 1", "Extra 2"] {
        let text = field(label);
        if !html::is_blank(text) {
            back.push_str(&format!("<hr><div><b>{label}</b></div><div>{text}</div>"));
        }
    }
    Some((front, back))
}

/// Builds both faces of an Anki image-occlusion card, or `None` when the note
/// has no picture or no mask for this card (showing a bare picture would give
/// the answer away).
fn occlusion_card(names: &[String], values: &[String], card_ord: u32) -> Option<(String, String)> {
    let field = |name: &str, position: usize| {
        let index = names.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap_or(position);
        values.get(index).map_or("", String::as_str)
    };
    let shapes = html::parse_anki_occlusion(field("Occlusion", 0));
    let active = card_ord + 1;
    if !shapes.iter().any(|s| s.group == active) {
        return None;
    }
    let src = html::media_refs(field("Image", 1)).into_iter().next()?;
    let header = field("Header", 2).trim();
    let extra = field("Back Extra", 3).trim();
    let face = |reveal: bool| {
        let mut out = String::new();
        if !html::is_blank(header) {
            out.push_str(&format!("<div>{header}</div>"));
        }
        out.push_str(&html::occlusion_html(&src, active, reveal, &shapes));
        out
    };
    let mut back = face(true);
    if !html::is_blank(extra) {
        back.push_str(&format!("<hr><div>{extra}</div>"));
    }
    Some((face(false), back))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["ID (hidden)", "Header", "Image", "Question Mask", "Footer", "Remarks", "Sources", "Extra 1", "Extra 2", "Answer Mask", "Original Mask"]
            .map(String::from)
            .to_vec()
    }

    fn values() -> Vec<String> {
        ["x-oa-1", "OSI", "<img src=\"pic.png\">", "<img src=\"x-oa-1-Q.svg\" />", "", "A remark", "", "", "", "<img src=\"x-oa-1-A.svg\" />", "<img src=\"x-oa-O.svg\" />"]
            .map(String::from)
            .to_vec()
    }

    #[test]
    fn image_occlusion_enhanced_notes_are_recognised() {
        let (front, back) = ioe_card(&names(), &values()).expect("an Image Occlusion Enhanced note");
        assert_eq!(ioe::mask_names(&front), vec!["x-oa-1-Q.svg", "x-oa-1-A.svg"]);
        assert!(front.contains("OSI") && !front.contains("A remark"), "remarks belong to the answer");
        assert!(back.contains("A remark") && back.contains("Remarks"));
        assert_eq!(html::media_refs(&front), vec!["pic.png"]);
    }

    #[test]
    fn other_note_types_and_incomplete_notes_are_left_alone() {
        let basic = vec!["Front".to_owned(), "Back".to_owned()];
        assert!(ioe_card(&basic, &["a".to_owned(), "b".to_owned()]).is_none());
        let mut no_picture = values();
        no_picture[2] = String::new();
        assert!(ioe_card(&names(), &no_picture).is_none());
        let mut no_mask = values();
        no_mask[3] = "<b>nothing</b>".to_owned();
        assert!(ioe_card(&names(), &no_mask).is_none());
    }
}
