//! Import Anki `.apkg` / `.colpkg` packages (all three on-disk generations).
//!
//! * Legacy 1/2: `collection.anki2` / `collection.anki21` (SQLite schema 11, JSON config).
//! * Latest:     `collection.anki21b` (zstd-compressed SQLite schema 18, protobuf config,
//!               protobuf media list, zstd-compressed media files).
//!
//! Package contents are untrusted input: every decompression is size-capped, media file names
//! are sanitised (no path traversal, Windows-safe), and the SQLite database is opened from a
//! private temp copy that is always deleted afterwards.

use crate::error::{FunkiError, IoContext, Result};
use crate::htmltext::{decode_entities, fix_mojibake, html_to_text, percent_decode, rewrite_media_tokens_opt, safe_media_name};
use crate::model::{normalize_name, Card, DayNum, Deck, Schedule};
use crate::scheduler::{max_step, LADDER};
use crate::{proto, template};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zip::ZipArchive;

const MAX_DB_BYTES: u64 = 1 << 30; // 1 GiB decompressed collection
const MAX_MEDIA_LIST_BYTES: u64 = 64 << 20;
const MAX_MEDIA_FILE_BYTES: u64 = 128 << 20;
const MAX_MEDIA_TOTAL_BYTES: u64 = 4 << 30;
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
/// `chrono::NaiveDate::num_days_from_ce` of 1970-01-01.
const DAYNUM_UNIX_EPOCH: i64 = 719_163;

#[derive(Clone, Debug)]
pub struct ImportOptions {
    /// Map Anki review progress (interval + due date) onto Funki's interval ladder.
    pub keep_scheduling: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions { keep_scheduling: true }
    }
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub decks: Vec<Deck>,
    pub cards_imported: usize,
    pub cards_skipped: usize,
    pub media_files: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct Tmpl {
    q: String,
    a: String,
}

#[derive(Debug, Default, Clone)]
struct NoteType {
    name: String,
    is_cloze: bool,
    fields: Vec<String>,
    templates: Vec<Tmpl>,
}

struct NoteRow {
    guid: String,
    mid: i64,
    tags: Vec<String>,
    fields: Vec<String>,
}

/// Temp file that is removed (with SQLite side files) when dropped, even on early return.
struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new() -> Self {
        TempDb { path: std::env::temp_dir().join(format!("funki-import-{}.sqlite", Uuid::new_v4())) }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut p = self.path.clone().into_os_string();
            p.push(suffix);
            let _ = fs::remove_file(PathBuf::from(p));
        }
    }
}

fn copy_limited<R: Read, W: Write>(mut r: R, w: &mut W, limit: u64) -> Result<u64> {
    let mut limited = (&mut r).take(limit + 1);
    let n = std::io::copy(&mut limited, w).ctx(|| "extracting package data".to_string())?;
    if n > limit {
        return Err(FunkiError::msg("The package contains an unreasonably large file and was rejected."));
    }
    Ok(n)
}

fn zstd_copy<R: Read, W: Write>(src: R, dst: &mut W, limit: u64) -> Result<u64> {
    let mut dec = ruzstd::decoding::StreamingDecoder::new(src)
        .map_err(|e| FunkiError::msg(format!("Corrupt compressed data in package ({e:?})")))?;
    copy_limited(&mut dec, dst, limit)
}

fn read_entry(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let mut entry = zip.by_name(name)?;
    let mut buf = Vec::new();
    (&mut entry).take(limit + 1).read_to_end(&mut buf).ctx(|| format!("reading {name} from package"))?;
    if buf.len() as u64 > limit {
        return Err(FunkiError::msg("The package contains an unreasonably large file and was rejected."));
    }
    Ok(buf)
}

pub fn import_apkg(path: &Path, media_root: &Path, opts: &ImportOptions, progress: &dyn Fn(f32)) -> Result<ImportReport> {
    let mut report = ImportReport::default();
    let file = File::open(path).ctx(|| format!("opening {}", path.display()))?;
    let mut zip = ZipArchive::new(file)
        .map_err(|_| FunkiError::msg("This file is not a valid Anki package (an .apkg is a ZIP archive)."))?;
    progress(0.02);

    // Newest database first: modern exports also contain a decoy `collection.anki2`.
    let mut chosen: Option<(&str, bool)> = None;
    for (name, latest) in [("collection.anki21b", true), ("collection.anki21", false), ("collection.anki2", false)] {
        if zip.by_name(name).is_ok() {
            chosen = Some((name, latest));
            break;
        }
    }
    let Some((db_name, latest)) = chosen else {
        return Err(FunkiError::msg("No Anki collection was found inside this package."));
    };

    let tmp = TempDb::new();
    {
        let entry = zip.by_name(db_name)?;
        let mut out = File::create(&tmp.path).ctx(|| "creating temporary database".to_string())?;
        if latest {
            zstd_copy(entry, &mut out, MAX_DB_BYTES)?;
        } else {
            copy_limited(entry, &mut out, MAX_DB_BYTES)?;
        }
        out.flush().ctx(|| "writing temporary database".to_string())?;
    }
    progress(0.15);

    let conn = Connection::open(&tmp.path)?;
    // Anki's modern schema declares `COLLATE unicase`, a collation that only exists inside Anki.
    conn.create_collation("unicase", |a: &str, b: &str| a.to_lowercase().cmp(&b.to_lowercase()))?;
    conn.execute_batch("PRAGMA query_only = ON;")?;

    let modern: bool = conn
        .query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name='notetypes'", [], |r| r.get::<_, i64>(0))
        .map_err(|_| FunkiError::msg("The collection inside this package is damaged or is not an Anki database."))?
        > 0;
    let crt: i64 = conn.query_row("SELECT crt FROM col LIMIT 1", [], |r| r.get(0)).unwrap_or(0);
    let (notetypes, deck_names) =
        if modern { load_modern(&conn, &mut report.warnings) } else { load_legacy(&conn, &mut report.warnings) };
    progress(0.25);

    // ---- notes ----------------------------------------------------------------------------
    let mut notes: HashMap<i64, NoteRow> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT id, guid, mid, tags, flds FROM notes")?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
        })?;
        for row in rows {
            let (id, guid, mid, tags, flds) = row?;
            notes.insert(
                id,
                NoteRow {
                    guid,
                    mid,
                    tags: tags.split_whitespace().map(str::to_string).collect(),
                    fields: flds.split('\u{1f}').map(str::to_string).collect(),
                },
            );
        }
    }
    // Modern Anki ships a placeholder note in `collection.anki2` for old clients.
    if db_name == "collection.anki2" && notes.len() == 1 {
        if notes.values().next().is_some_and(|n| n.fields.iter().any(|f| f.contains("Please update to the latest Anki version"))) {
            return Err(FunkiError::msg(
                "This package only contains a compatibility placeholder. In Anki, export again with \
                 \"Support older Anki versions\" enabled, or use a newer Funki.",
            ));
        }
    }

    // ---- cards ----------------------------------------------------------------------------
    let total_cards: i64 = conn.query_row("SELECT count(*) FROM cards", [], |r| r.get(0)).unwrap_or(0);
    let mut by_deck: Vec<(i64, Deck)> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT id, nid, CASE WHEN odid <> 0 THEN odid ELSE did END, ord, type, \
             CASE WHEN odid <> 0 THEN odue ELSE due END, ivl, reps, lapses FROM cards ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(1)?, // nid
                r.get::<_, i64>(2)?, // did
                r.get::<_, i64>(3)?, // ord
                r.get::<_, i64>(4)?, // type
                r.get::<_, i64>(5)?, // due
                r.get::<_, i64>(6)?, // ivl
                r.get::<_, i64>(7)?, // reps
                r.get::<_, i64>(8)?, // lapses
            ))
        })?;
        for (n, row) in rows.enumerate() {
            let (nid, did, ord, ctype, due, ivl, reps, lapses) = row?;
            if n % 500 == 0 {
                progress(0.25 + 0.45 * (n as f32 / total_cards.max(1) as f32));
            }
            let Some(note) = notes.get(&nid) else {
                report.cards_skipped += 1;
                continue;
            };
            let Some((front, back)) = build_card(note, notetypes.get(&note.mid), ord) else {
                report.cards_skipped += 1;
                continue;
            };
            let di = *index.entry(did).or_insert_with(|| {
                let name = deck_names.get(&did).map(|n| n.replace('\u{1f}', "::")).unwrap_or_default();
                by_deck.push((did, Deck::new(&normalize_name(&name, "Imported deck"))));
                by_deck.len() - 1
            });
            let mut card = Card::new(front, back);
            card.tags = note.tags.clone();
            card.anki_guid = Some(note.guid.clone());
            if opts.keep_scheduling {
                card.schedule = map_schedule(ctype, due, ivl, reps, lapses, crt);
            }
            by_deck[di].1.cards.push(card);
            report.cards_imported += 1;
        }
    }
    progress(0.7);
    drop(conn); // release the file before TempDb removes it (matters on Windows)

    // ---- media ----------------------------------------------------------------------------
    let media_dirname = Uuid::new_v4().simple().to_string();
    let media_map = extract_media(&mut zip, latest, &media_root.join(&media_dirname), &mut report.warnings, progress)?;
    report.media_files = media_map.len();

    // Resolve every [img:..] / [sound:..] token to a file that really is in the package. Matching is
    // tolerant (percent/HTML escapes, Unicode normalisation such as NFD vs NFC, letter case) because
    // decks made on other systems often differ from the media list only in those details.
    let index = MediaIndex::new(&media_map);
    let (mut total_refs, mut missing) = (0usize, 0usize);
    let mut resolve = |name: &str| -> Option<String> {
        total_refs += 1;
        let found = index.lookup(name);
        if found.is_none() {
            missing += 1; // dangling reference: the token is removed so no broken placeholder is shown
        }
        found
    };
    for (_, deck) in by_deck.iter_mut() {
        for c in deck.cards.iter_mut() {
            if c.front.contains('[') {
                c.front = rewrite_media_tokens_opt(&c.front, &mut resolve);
            }
            if c.back.contains('[') {
                c.back = rewrite_media_tokens_opt(&c.back, &mut resolve);
            }
        }
    }
    // A few dangling references are normal in shared decks and not worth a warning; a large share
    // suggests the package was exported without its media.
    if missing > 0 {
        if total_refs >= 4 && missing * 4 >= total_refs {
            report.warnings.push(format!(
                "{missing} of {total_refs} image/sound references point to files that are not in the package; they were skipped."
            ));
        } else {
            log::info!("{missing} of {total_refs} media references were not in the package and were skipped");
        }
    }

    report.decks = by_deck
        .into_iter()
        .map(|(_, mut d)| {
            if !media_map.is_empty() {
                d.media_dir = Some(media_dirname.clone());
            }
            d
        })
        .collect();
    report.decks.sort_by_key(|d| d.name.to_lowercase());
    if report.cards_imported == 0 {
        return Err(FunkiError::msg("No cards could be imported from this package."));
    }
    progress(1.0);
    Ok(report)
}

// ---------------------------------------------------------------------------------------------
// Note types & decks
// ---------------------------------------------------------------------------------------------

fn json_i64(v: &serde_json::Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn sorted_by_ord(v: Option<&serde_json::Value>) -> Vec<&serde_json::Value> {
    let mut items: Vec<&serde_json::Value> = v.and_then(|x| x.as_array()).map(|a| a.iter().collect()).unwrap_or_default();
    items.sort_by_key(|x| x.get("ord").and_then(|o| o.as_i64()).unwrap_or(0));
    items
}

fn load_legacy(conn: &Connection, warnings: &mut Vec<String>) -> (HashMap<i64, NoteType>, HashMap<i64, String>) {
    let mut types = HashMap::new();
    let mut decks = HashMap::new();
    let row: rusqlite::Result<(String, String)> =
        conn.query_row("SELECT models, decks FROM col LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)));
    let Ok((models_json, decks_json)) = row else {
        warnings.push("Could not read the note types; fields were imported as front/back.".into());
        return (types, decks);
    };
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&models_json) {
        for (key, m) in map {
            let Some(id) = m.get("id").and_then(json_i64).or_else(|| key.parse().ok()) else { continue };
            let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            types.insert(
                id,
                NoteType {
                    name: text(&m, "name"),
                    is_cloze: m.get("type").and_then(|t| t.as_i64()) == Some(1),
                    fields: sorted_by_ord(m.get("flds")).iter().map(|f| text(f, "name")).collect(),
                    templates: sorted_by_ord(m.get("tmpls")).iter().map(|t| Tmpl { q: text(t, "qfmt"), a: text(t, "afmt") }).collect(),
                },
            );
        }
    }
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&decks_json) {
        for (key, d) in map {
            let Some(id) = d.get("id").and_then(json_i64).or_else(|| key.parse().ok()) else { continue };
            if let Some(name) = d.get("name").and_then(|n| n.as_str()) {
                decks.insert(id, name.to_string());
            }
        }
    }
    (types, decks)
}

fn load_modern(conn: &Connection, warnings: &mut Vec<String>) -> (HashMap<i64, NoteType>, HashMap<i64, String>) {
    let mut types: HashMap<i64, NoteType> = HashMap::new();
    let mut decks: HashMap<i64, String> = HashMap::new();

    let res = (|| -> rusqlite::Result<()> {
        let mut st = conn.prepare("SELECT id, name, config FROM notetypes")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?)))?;
        for row in rows {
            let (id, name, cfg) = row?;
            let kind = proto::first_varint(&proto::parse(&cfg), 1).unwrap_or(0);
            types.insert(id, NoteType { name, is_cloze: kind == 1, ..Default::default() });
        }
        let mut st = conn.prepare("SELECT ntid, name FROM fields ORDER BY ntid, ord")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (ntid, name) = row?;
            if let Some(t) = types.get_mut(&ntid) {
                t.fields.push(name);
            }
        }
        let mut st = conn.prepare("SELECT ntid, config FROM templates ORDER BY ntid, ord")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        for row in rows {
            let (ntid, cfg) = row?;
            let f = proto::parse(&cfg);
            if let Some(t) = types.get_mut(&ntid) {
                t.templates.push(Tmpl {
                    q: proto::first_string(&f, 1).unwrap_or_default(),
                    a: proto::first_string(&f, 2).unwrap_or_default(),
                });
            }
        }
        Ok(())
    })();
    if let Err(e) = res {
        warnings.push(format!("Could not fully read note types ({e}); some cards may look plainer than in Anki."));
    }

    let res = (|| -> rusqlite::Result<()> {
        let mut st = conn.prepare("SELECT id, name FROM decks")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            decks.insert(id, name);
        }
        Ok(())
    })();
    if let Err(e) = res {
        warnings.push(format!("Could not read deck names ({e})."));
    }
    (types, decks)
}

// ---------------------------------------------------------------------------------------------
// Card construction
// ---------------------------------------------------------------------------------------------

/// Lookup of package media by several increasingly tolerant keys.
struct MediaIndex {
    exact: HashMap<String, String>,
    nfc: HashMap<String, String>,
    folded: HashMap<String, String>,
}

fn nfc(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfc().collect()
}

impl MediaIndex {
    fn new(map: &HashMap<String, String>) -> Self {
        let mut idx = MediaIndex { exact: HashMap::new(), nfc: HashMap::new(), folded: HashMap::new() };
        for (orig, safe) in map {
            idx.exact.insert(orig.clone(), safe.clone());
            let n = nfc(orig);
            idx.folded.insert(n.to_lowercase(), safe.clone());
            idx.nfc.insert(n, safe.clone());
        }
        idx
    }

    fn lookup(&self, name: &str) -> Option<String> {
        let trimmed = name.trim();
        let unescaped = decode_entities(trimmed);
        let mut candidates = vec![trimmed.to_string(), percent_decode(trimmed), unescaped.clone(), percent_decode(&unescaped)];
        candidates.dedup();
        for cand in &candidates {
            if let Some(s) = self.exact.get(cand) {
                return Some(s.clone());
            }
            let n = nfc(cand);
            if let Some(s) = self.nfc.get(&n) {
                return Some(s.clone());
            }
            if let Some(s) = self.folded.get(&n.to_lowercase()) {
                return Some(s.clone());
            }
        }
        None
    }
}

/// Turn one Anki card (note + template ordinal) into Funki front/back text.
fn build_card(note: &NoteRow, nt: Option<&NoteType>, ord: i64) -> Option<(String, String)> {
    let ord_us = usize::try_from(ord).ok()?;
    let fallback_names: Vec<String>;
    let names: &[String] = match nt {
        Some(t) if !t.fields.is_empty() => &t.fields,
        _ => {
            fallback_names = (1..=note.fields.len()).map(|i| format!("Field {i}")).collect();
            &fallback_names
        }
    };
    let is_cloze = match nt {
        Some(t) => t.is_cloze || t.name.to_lowercase().contains("cloze"),
        None => note.fields.iter().any(|f| template::is_cloze_text(f)),
    };

    let (front_html, back_html) = if is_cloze {
        let active = u32::try_from(ord_us).ok()?.checked_add(1)?;
        if !note.fields.iter().any(|f| template::cloze_numbers(f).contains(&active)) {
            return None; // Anki would not show an empty cloze card either
        }
        // Cloze note types have a single template shared by every cloze number.
        match nt.and_then(|t| t.templates.first()).filter(|t| !t.q.trim().is_empty()) {
            Some(t) => {
                let mut ctx = template::Ctx { names, values: &note.fields, front_side: "", cloze: Some(active), reveal: false };
                let front = template::render(&t.q, &ctx);
                ctx.reveal = true;
                (front, template::render(&t.a, &ctx))
            }
            None => {
                let idx = note.fields.iter().position(|f| template::cloze_numbers(f).contains(&active))?;
                let front = template::cloze_render(&note.fields[idx], active, false);
                let mut back = template::cloze_render(&note.fields[idx], active, true);
                for (i, extra) in note.fields.iter().enumerate() {
                    if i != idx && !extra.trim().is_empty() {
                        back.push_str("<br>");
                        back.push_str(extra);
                    }
                }
                (front, back)
            }
        }
    } else {
        match nt.and_then(|t| t.templates.get(ord_us)).filter(|t| !t.q.trim().is_empty()) {
            Some(t) => {
                let mut ctx = template::Ctx { names, values: &note.fields, front_side: "", cloze: None, reveal: false };
                let front = template::render(&t.q, &ctx);
                ctx.reveal = true;
                (front, template::render(&t.a, &ctx))
            }
            None => (
                note.fields.first().cloned().unwrap_or_default(),
                note.fields.iter().skip(1).filter(|f| !f.trim().is_empty()).cloned().collect::<Vec<_>>().join("<br>"),
            ),
        }
    };

    let front = fix_mojibake(&html_to_text(&front_html));
    if front.is_empty() {
        return None;
    }
    let mut back = fix_mojibake(&html_to_text(&back_html));
    if back.is_empty() || back == front {
        // e.g. "type the answer" templates, which render the answer as an input box we don't have
        let rest: Vec<String> = note.fields.iter().skip(1).map(|f| fix_mojibake(&html_to_text(f))).filter(|t| !t.is_empty()).collect();
        back = rest.join("\n");
    }
    Some((front, back))
}

/// Map Anki review state onto Funki's interval ladder. New / learning cards stay new.
fn map_schedule(ctype: i64, due: i64, ivl: i64, reps: i64, lapses: i64, crt: i64) -> Schedule {
    if !(ctype == 2 || ctype == 3) || ivl <= 0 {
        return Schedule::default();
    }
    let step = LADDER.iter().position(|&d| i64::from(d) >= ivl).map(|i| i as u8 + 1).unwrap_or_else(max_step);
    // Anki stores review due dates as "days since collection creation" (approximated in UTC).
    let due_day = (DAYNUM_UNIX_EPOCH + crt.div_euclid(86_400) + due).clamp(1, 3_000_000) as DayNum;
    Schedule {
        step,
        due: Some(due_day),
        first_seen: None,
        last_review: None,
        reps: reps.clamp(0, i64::from(u32::MAX)) as u32,
        lapses: lapses.clamp(0, i64::from(u32::MAX)) as u32,
    }
}

// ---------------------------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------------------------

/// Extract media into `dest_dir` (created lazily). Returns original name -> stored (safe) name.
fn extract_media(
    zip: &mut ZipArchive<File>,
    latest: bool,
    dest_dir: &Path,
    warnings: &mut Vec<String>,
    progress: &dyn Fn(f32),
) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    if zip.by_name("media").is_err() {
        return Ok(map);
    }
    let mut raw = read_entry(zip, "media", MAX_MEDIA_LIST_BYTES)?;
    if raw.starts_with(&ZSTD_MAGIC) {
        let mut out = Vec::new();
        zstd_copy(&raw[..], &mut out, MAX_MEDIA_LIST_BYTES)?;
        raw = out;
    }
    let looks_like_json = raw.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{');
    let pairs: Vec<(String, String)> = if looks_like_json {
        match serde_json::from_slice::<serde_json::Value>(&raw) {
            Ok(serde_json::Value::Object(m)) => {
                m.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect()
            }
            _ => {
                warnings.push("The media list in this package is unreadable; images and sounds were skipped.".into());
                return Ok(map);
            }
        }
    } else {
        proto::parse_media_entries(&raw).into_iter().map(|e| (e.zip_name, e.name)).collect()
    };

    let n = pairs.len().max(1);
    let mut seen_lower: HashSet<String> = HashSet::new();
    let mut total = 0u64;
    let mut dir_ready = false;
    for (i, (zip_name, name)) in pairs.into_iter().enumerate() {
        if i % 50 == 0 {
            progress(0.7 + 0.28 * (i as f32 / n as f32));
        }
        if name.is_empty() {
            continue;
        }
        let mut data = {
            let mut entry = match zip.by_name(&zip_name) {
                Ok(e) => e,
                Err(_) => continue, // listed but not shipped (media was excluded from the export)
            };
            let mut buf = Vec::new();
            if (&mut entry).take(MAX_MEDIA_FILE_BYTES + 1).read_to_end(&mut buf).is_err() || buf.len() as u64 > MAX_MEDIA_FILE_BYTES {
                warnings.push(format!("Skipped unreadable or oversized media file \"{name}\"."));
                continue;
            }
            buf
        };
        if latest && data.starts_with(&ZSTD_MAGIC) {
            let mut out = Vec::new();
            if zstd_copy(&data[..], &mut out, MAX_MEDIA_FILE_BYTES).is_err() {
                warnings.push(format!("Skipped corrupt media file \"{name}\"."));
                continue;
            }
            data = out;
        }
        total += data.len() as u64;
        if total > MAX_MEDIA_TOTAL_BYTES {
            warnings.push("Media size limit reached; remaining images and sounds were skipped.".into());
            break;
        }
        let safe = safe_media_name(&name);
        if !seen_lower.insert(safe.to_lowercase()) {
            warnings.push(format!("Skipped \"{name}\": another file with the same name (ignoring case) already exists."));
            continue;
        }
        if !dir_ready {
            fs::create_dir_all(dest_dir).ctx(|| format!("creating {}", dest_dir.display()))?;
            dir_ready = true;
        }
        if let Err(e) = fs::write(dest_dir.join(&safe), &data) {
            warnings.push(format!("Could not save media file \"{name}\": {e}"));
            continue;
        }
        map.insert(name, safe);
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn basic_type() -> NoteType {
        NoteType {
            name: "Basic".into(),
            is_cloze: false,
            fields: vec!["Front".into(), "Back".into()],
            templates: vec![Tmpl { q: "{{Front}}".into(), a: "{{FrontSide}}<hr id=answer>{{Back}}".into() }],
        }
    }

    fn note(fields: &[&str]) -> NoteRow {
        NoteRow { guid: "g".into(), mid: 1, tags: vec![], fields: fields.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn basic_and_reversed_cards() {
        let mut nt = basic_type();
        nt.templates.push(Tmpl { q: "{{Back}}".into(), a: "{{FrontSide}}<hr id=answer>{{Front}}".into() });
        let n = note(&["hola", "<b>hello</b>"]);
        assert_eq!(build_card(&n, Some(&nt), 0), Some(("hola".into(), "hello".into())));
        assert_eq!(build_card(&n, Some(&nt), 1), Some(("hello".into(), "hola".into())));
        assert_eq!(build_card(&n, Some(&nt), -1), None);
    }

    #[test]
    fn cloze_cards_use_ord_plus_one_and_skip_missing_numbers() {
        let nt = NoteType {
            name: "Cloze".into(),
            is_cloze: true,
            fields: vec!["Text".into(), "Back Extra".into()],
            templates: vec![Tmpl { q: "{{cloze:Text}}".into(), a: "{{cloze:Text}}<br>\n{{Back Extra}}".into() }],
        };
        let n = note(&["{{c1::Paris}} is the capital", "France"]);
        assert_eq!(build_card(&n, Some(&nt), 0), Some(("[...] is the capital".into(), "Paris is the capital\nFrance".into())));
        assert_eq!(build_card(&n, Some(&nt), 1), None);
    }

    #[test]
    fn type_in_answer_cards_fall_back_to_the_answer_field() {
        let mut nt = basic_type();
        nt.templates[0] = Tmpl { q: "{{Front}}{{type:Back}}".into(), a: "{{Front}}<hr id=answer>{{type:Back}}".into() };
        assert_eq!(build_card(&note(&["hola", "hello"]), Some(&nt), 0), Some(("hola".into(), "hello".into())));
    }

    #[test]
    fn missing_note_type_falls_back_to_first_two_fields_and_detects_cloze() {
        assert_eq!(build_card(&note(&["a", "b", "c"]), None, 0), Some(("a".into(), "b\nc".into())));
        assert_eq!(build_card(&note(&["{{c1::x}} y"]), None, 0), Some(("[...] y".into(), "x y".into())));
        assert_eq!(build_card(&note(&["", "b"]), None, 0), None);
    }

    #[test]
    fn schedule_mapping() {
        let s = map_schedule(2, 30, 10, 5, 1, 0);
        assert_eq!(s.step, 4); // first ladder rung >= 10 days is 14
        assert_eq!(s.due, Some((DAYNUM_UNIX_EPOCH + 30) as DayNum));
        assert_eq!((s.reps, s.lapses), (5, 1));
        assert!(map_schedule(0, 5, 0, 0, 0, 0).is_new());
        assert!(map_schedule(1, 5, 1, 0, 0, 0).is_new()); // learning cards restart as new
        assert_eq!(map_schedule(2, 0, 9999, 0, 0, 0).step, max_step());
    }

    #[test]
    fn garbage_files_give_friendly_errors() {
        let dir = std::env::temp_dir().join(format!("funki-imp-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.apkg");
        fs::write(&bad, b"definitely not a zip").unwrap();
        let err = import_apkg(&bad, &dir.join("media"), &ImportOptions::default(), &|_| {}).unwrap_err();
        assert!(err.to_string().contains("not a valid Anki package"));
        assert!(import_apkg(&dir.join("missing.apkg"), &dir, &ImportOptions::default(), &|_| {}).is_err());
    }

    #[test]
    fn media_index_matches_despite_case_unicode_and_escapes() {
        let mut m = HashMap::new();
        m.insert("Caf\u{e9}.mp3".to_string(), "Caf\u{e9}.mp3".to_string()); // NFC é
        m.insert("my pic.jpg".to_string(), "my pic.jpg".to_string());
        m.insert("A&B.png".to_string(), "A&B.png".to_string());
        let idx = MediaIndex::new(&m);
        assert!(idx.lookup("Cafe\u{301}.mp3").is_some(), "NFD name must match NFC file");
        assert!(idx.lookup("MY PIC.JPG").is_some(), "case-insensitive fallback");
        assert!(idx.lookup("my%20pic.jpg").is_some(), "percent-encoded");
        assert!(idx.lookup("A&amp;B.png").is_some(), "HTML-escaped");
        assert!(idx.lookup("  my pic.jpg ").is_some(), "stray whitespace");
        assert!(idx.lookup("missing.png").is_none());
    }
}
