//! Export decks as an Anki `.apkg` (legacy schema-11 package: `collection.anki2` + `media`).
//! Every current Anki version, AnkiDroid and AnkiMobile import this format.
//!
//! Each Funki card becomes one "Funki Basic" note (Front/Back). Note type id, deck ids and note
//! GUIDs are derived deterministically, so re-exporting and re-importing updates instead of
//! duplicating. Review progress is only written when `include_progress` is set.

use crate::error::{FunkiError, IoContext, Result};
use crate::htmltext::{html_to_text, media_refs, safe_media_name, text_to_html};
use crate::model::{now_ts, Deck};
use crate::scheduler::interval_days;
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const SCHEMA: &str = include_str!("anki_schema11.sql");
/// Fixed so every Funki export shares one note type inside a user's Anki.
const MODEL_ID: i64 = 1_723_000_000_001;
/// Collection "creation time" written to the package: 2000-01-01T00:00:00Z.
const CRT: i64 = 946_684_800;
const CRT_DAYS: i64 = 10_957;
const DAYNUM_UNIX_EPOCH: i64 = 719_163;
const GUID_TABLE: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&()*+,-./:;<=>?@[]^_`{|}~";

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Also write each card's interval/due date so Anki keeps the learning progress.
    pub include_progress: bool,
}

#[derive(Debug, Default)]
pub struct ExportReport {
    pub cards: usize,
    pub media_files: usize,
    pub warnings: Vec<String>,
}

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        for suffix in ["", "-journal", "-wal", "-shm"] {
            let mut p = self.0.clone().into_os_string();
            p.push(suffix);
            let _ = fs::remove_file(PathBuf::from(p));
        }
    }
}

fn deck_id(d: &Deck) -> i64 {
    ((u64::from_le_bytes(d.id.as_bytes()[..8].try_into().unwrap()) >> 12) as i64) + 2
}

fn guid_for(id: Uuid) -> String {
    let mut n = u64::from_le_bytes(id.as_bytes()[..8].try_into().unwrap());
    let base = GUID_TABLE.len() as u64;
    let mut s = String::new();
    loop {
        s.push(GUID_TABLE[(n % base) as usize] as char);
        n /= base;
        if n == 0 {
            break;
        }
    }
    s.chars().rev().collect()
}

fn checksum(text: &str) -> i64 {
    let mut h = sha1_smol::Sha1::new();
    h.update(text.as_bytes());
    let d = h.digest().bytes();
    i64::from(u32::from_be_bytes([d[0], d[1], d[2], d[3]]))
}

fn tags_string(tags: &[String]) -> String {
    let clean: Vec<String> = tags
        .iter()
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join("_"))
        .filter(|t| !t.is_empty())
        .collect();
    if clean.is_empty() {
        String::new()
    } else {
        format!(" {} ", clean.join(" "))
    }
}

fn model_json(now: i64) -> Value {
    json!({
        "id": MODEL_ID,
        "name": "Funki Basic",
        "type": 0,
        "mod": now,
        "usn": -1,
        "sortf": 0,
        "did": 1,
        "tags": [],
        "vers": [],
        "req": [[0, "all", [0]]],
        "css": ".card { font-family: arial; font-size: 20px; text-align: center; color: black; background-color: white; }",
        "latexPre": "\\documentclass[12pt]{article}\n\\special{papersize=3in,5in}\n\\usepackage[utf8]{inputenc}\n\\usepackage{amssymb,amsmath}\n\\pagestyle{empty}\n\\setlength{\\parindent}{0in}\n\\begin{document}\n",
        "latexPost": "\\end{document}",
        "flds": [
            {"name": "Front", "ord": 0, "sticky": false, "rtl": false, "font": "Arial", "size": 20, "media": []},
            {"name": "Back", "ord": 1, "sticky": false, "rtl": false, "font": "Arial", "size": 20, "media": []}
        ],
        "tmpls": [{
            "name": "Card 1", "ord": 0,
            "qfmt": "{{Front}}",
            "afmt": "{{FrontSide}}\n\n<hr id=answer>\n\n{{Back}}",
            "bqfmt": "", "bafmt": "", "did": null
        }]
    })
}

fn deck_json(id: i64, name: &str, desc: &str, now: i64) -> Value {
    json!({
        "id": id, "name": name, "desc": desc, "mod": now, "usn": -1,
        "collapsed": false, "dyn": 0, "conf": 1,
        "extendNew": 0, "extendRev": 50,
        "lrnToday": [0, 0], "newToday": [0, 0], "revToday": [0, 0], "timeToday": [0, 0]
    })
}

fn dconf_json() -> Value {
    json!({"1": {
        "id": 1, "name": "Default", "mod": 0, "usn": 0, "maxTaken": 60, "autoplay": true, "timer": 0, "replayq": true,
        "new": {"bury": true, "delays": [1, 10], "initialFactor": 2500, "ints": [1, 4, 7], "order": 1, "perDay": 20, "separate": true},
        "lapse": {"delays": [10], "leechAction": 0, "leechFails": 8, "minInt": 1, "mult": 0},
        "rev": {"bury": true, "ease4": 1.3, "fuzz": 0.05, "ivlFct": 1, "maxIvl": 36500, "minSpace": 1, "perDay": 100}
    }})
}

pub fn export_apkg(decks: &[&Deck], media_root: &Path, opts: &ExportOptions, out: &Path) -> Result<ExportReport> {
    if decks.is_empty() {
        return Err(FunkiError::msg("There is nothing to export."));
    }
    let mut report = ExportReport::default();
    let now = now_ts();
    let now_ms = now * 1000;

    let tmp = TempFile(std::env::temp_dir().join(format!("funki-export-{}.sqlite", Uuid::new_v4())));
    let mut conn = Connection::open(&tmp.0)?;
    conn.execute_batch(SCHEMA)?;

    let mut models = Map::new();
    models.insert(MODEL_ID.to_string(), model_json(now));
    let mut deck_map = Map::new();
    deck_map.insert("1".into(), deck_json(1, "Default", "", now));
    let ids: Vec<i64> = decks.iter().map(|d| deck_id(d)).collect();
    for (d, id) in decks.iter().zip(&ids) {
        deck_map.insert(id.to_string(), deck_json(*id, &d.name, &d.description, now));
    }
    let conf = json!({
        "activeDecks": [1], "addToCur": true, "collapseTime": 1200, "curDeck": 1, "curModel": MODEL_ID.to_string(),
        "dueCounts": true, "estTimes": true, "newBury": true, "newSpread": 0, "nextPos": 1,
        "sortBackwards": false, "sortType": "noteFld", "timeLim": 0
    });

    let mut media: HashMap<String, PathBuf> = HashMap::new();
    let mut seq: i64 = 0;
    {
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO col VALUES (1, ?1, ?2, ?3, 11, 0, 0, 0, ?4, ?5, ?6, ?7, '{}')",
            params![CRT, now_ms, now_ms, conf.to_string(), Value::Object(models).to_string(), Value::Object(deck_map).to_string(), dconf_json().to_string()],
        )?;
        for (deck, did) in decks.iter().zip(&ids) {
            for (pos, c) in deck.cards.iter().enumerate() {
                if c.front.trim().is_empty() {
                    report.warnings.push(format!("Skipped a card with an empty front in \"{}\".", deck.name));
                    continue;
                }
                seq += 1;
                let id = now_ms + seq; // note id == card id (separate tables)
                let flds = format!("{}\u{1f}{}", text_to_html(&c.front), text_to_html(&c.back));
                let sfld = html_to_text(&c.front);
                tx.execute(
                    "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, -1, ?5, ?6, ?7, ?8, 0, '')",
                    params![id, guid_for(c.id), MODEL_ID, now, tags_string(&c.tags), flds, sfld, checksum(&sfld)],
                )?;
                let (ctype, queue, due, ivl, factor, reps, lapses) = match c.schedule.due.filter(|_| opts.include_progress) {
                    Some(due_day) => (
                        2i64,
                        2i64,
                        (i64::from(due_day) - DAYNUM_UNIX_EPOCH - CRT_DAYS).max(0),
                        i64::from(interval_days(c.schedule.step.max(1))),
                        2500i64,
                        i64::from(c.schedule.reps),
                        i64::from(c.schedule.lapses),
                    ),
                    None => (0, 0, pos as i64 + 1, 0, 0, 0, 0),
                };
                tx.execute(
                    "INSERT INTO cards VALUES (?1, ?2, ?3, 0, ?4, -1, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 0, 0, 0, '')",
                    params![id, id, did, now, ctype, queue, due, ivl, factor, reps, lapses],
                )?;
                report.cards += 1;

                if let Some(dir) = &deck.media_dir {
                    for name in media_refs(&c.front).into_iter().chain(media_refs(&c.back)) {
                        if media.contains_key(&name) {
                            continue;
                        }
                        let path = media_root.join(dir).join(&name);
                        if safe_media_name(&name) == name && path.is_file() {
                            media.insert(name, path);
                        } else {
                            report.warnings.push(format!("Media file \"{name}\" was not found and is missing from the export."));
                        }
                    }
                }
            }
        }
        tx.commit()?;
    }
    drop(conn);
    let db_bytes = fs::read(&tmp.0).ctx(|| "reading temporary export database".to_string())?;

    // ---- zip ------------------------------------------------------------------------------
    let mut names: Vec<&String> = media.keys().collect();
    names.sort();
    let mut media_json = Map::new();
    for (i, n) in names.iter().enumerate() {
        media_json.insert(i.to_string(), Value::String((*n).clone()));
    }
    let tmp_out = out.with_extension("apkg.tmp");
    let write_zip = || -> Result<()> {
        let f = File::create(&tmp_out).ctx(|| format!("creating {}", tmp_out.display()))?;
        let mut zw = ZipWriter::new(f);
        let deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zw.start_file("collection.anki2", deflate)?;
        zw.write_all(&db_bytes).ctx(|| "writing package".to_string())?;
        zw.start_file("media", deflate)?;
        zw.write_all(Value::Object(media_json.clone()).to_string().as_bytes()).ctx(|| "writing package".to_string())?;
        for (i, n) in names.iter().enumerate() {
            zw.start_file(i.to_string(), stored)?;
            let mut src = File::open(&media[*n]).ctx(|| format!("reading media file {n}"))?;
            std::io::copy(&mut src, &mut zw).ctx(|| format!("writing media file {n}"))?;
        }
        let f = zw.finish()?;
        f.sync_all().ctx(|| "flushing package".to_string())?;
        Ok(())
    };
    if let Err(e) = write_zip() {
        let _ = fs::remove_file(&tmp_out);
        return Err(e);
    }
    fs::rename(&tmp_out, out).ctx(|| format!("saving {}", out.display())).map_err(|e| {
        let _ = fs::remove_file(&tmp_out);
        e
    })?;
    report.media_files = names.len();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anki_import::{import_apkg, ImportOptions};
    use crate::model::Card;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("funki-exp-{}", Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn guid_is_deterministic_and_printable() {
        let id = Uuid::new_v4();
        assert_eq!(guid_for(id), guid_for(id));
        assert!(guid_for(id).chars().all(|c| GUID_TABLE.contains(&(c as u8))));
        assert_eq!(GUID_TABLE.len(), 91);
    }

    #[test]
    fn tags_are_space_free() {
        assert_eq!(tags_string(&["a b".into(), " ".into(), "c".into()]), " a_b c ");
        assert_eq!(tags_string(&[]), "");
    }

    #[test]
    fn export_then_import_round_trips_text_tags_and_media() {
        let dir = temp_dir();
        let media_root = dir.join("media");
        fs::create_dir_all(media_root.join("m1")).unwrap();
        fs::write(media_root.join("m1").join("cat.png"), b"PNGDATA").unwrap();

        let mut d = Deck::new("Spanish");
        d.media_dir = Some("m1".into());
        let mut c1 = Card::new("hola", "hello");
        c1.tags = vec!["greetings".into()];
        d.cards.push(c1);
        d.cards.push(Card::new("a < b\nline 2", "x & y [img:cat.png]"));
        d.cards.push(Card::new("   ", "ignored: empty front"));

        let out = dir.join("t.apkg");
        let rep = export_apkg(&[&d], &media_root, &ExportOptions::default(), &out).unwrap();
        assert_eq!((rep.cards, rep.media_files), (2, 1));

        let import_media = dir.join("imported-media");
        let imp = import_apkg(&out, &import_media, &ImportOptions::default(), &|_| {}).unwrap();
        assert_eq!(imp.decks.len(), 1);
        let deck = &imp.decks[0];
        assert_eq!(deck.name, "Spanish");
        assert_eq!(deck.cards.len(), 2);
        assert_eq!((deck.cards[0].front.as_str(), deck.cards[0].back.as_str()), ("hola", "hello"));
        assert_eq!(deck.cards[0].tags, vec!["greetings".to_string()]);
        assert_eq!(deck.cards[1].front, "a < b\nline 2");
        assert_eq!(deck.cards[1].back, "x & y [img:cat.png]");
        let stored = import_media.join(deck.media_dir.as_ref().unwrap()).join("cat.png");
        assert_eq!(fs::read(stored).unwrap(), b"PNGDATA");
    }

    #[test]
    fn progress_survives_a_round_trip_when_requested() {
        let dir = temp_dir();
        let mut d = Deck::new("P");
        let mut c = Card::new("q", "a");
        c.schedule.step = 3; // 7 days
        c.schedule.due = Some(crate::model::today() + 7);
        d.cards.push(c);
        let out = dir.join("p.apkg");
        export_apkg(&[&d], &dir, &ExportOptions { include_progress: true }, &out).unwrap();
        let imp = import_apkg(&out, &dir.join("m"), &ImportOptions { keep_scheduling: true }, &|_| {}).unwrap();
        let s = &imp.decks[0].cards[0].schedule;
        assert_eq!(s.step, 3);
        let expected_due = crate::model::today() + 7;
        assert!((s.due.unwrap() - expected_due).abs() <= 1, "due date may shift by a day (UTC approximation)");
    }

    #[test]
    fn exporting_nothing_is_an_error() {
        assert!(export_apkg(&[], &PathBuf::from("."), &ExportOptions::default(), &PathBuf::from("x.apkg")).is_err());
    }
}
