//! Plain-text deck exchange: CSV (spreadsheets) and Anki's tab-separated text format.
//!
//! * Export `Csv`:     UTF-8 with BOM (so Excel shows accents/CJK correctly), header row, raw text.
//! * Export `AnkiTsv`: tab-separated with Anki's `#separator`/`#html`/`#tags column` directives.
//! * Import: BOM-aware UTF-8/UTF-16, delimiter auto-detection, Anki directives, optional header.

use crate::error::{FunkiError, IoContext, Result};
use crate::htmltext::{html_to_text, text_to_html};
use crate::model::{normalize_name, Card, Deck};
use std::fs;
use std::path::Path;

const MAX_IMPORT_BYTES: u64 = 128 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Csv,
    AnkiTsv,
}

pub fn export_deck_text(deck: &Deck, path: &Path, format: ExportFormat) -> Result<usize> {
    let mut buf: Vec<u8> = Vec::new();
    let delimiter = match format {
        ExportFormat::Csv => {
            buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            b','
        }
        ExportFormat::AnkiTsv => {
            buf.extend_from_slice(b"#separator:tab\n#html:true\n#tags column:3\n");
            b'\t'
        }
    };
    let mut count = 0usize;
    {
        let mut w = csv::WriterBuilder::new().delimiter(delimiter).flexible(true).from_writer(&mut buf);
        if format == ExportFormat::Csv {
            w.write_record(["Front", "Back", "Tags"])?;
        }
        for c in deck.cards.iter().filter(|c| c.is_studyable()) {
            let tags = c.tags.iter().map(|t| t.split_whitespace().collect::<Vec<_>>().join("_")).collect::<Vec<_>>().join(" ");
            match format {
                ExportFormat::Csv => w.write_record([c.front.as_str(), c.back.as_str(), tags.as_str()])?,
                ExportFormat::AnkiTsv => w.write_record([text_to_html(&c.front), text_to_html(&c.back), tags])?,
            }
            count += 1;
        }
        w.flush().ctx(|| "writing export".to_string())?;
    }
    let tmp = path.with_extension("tmp-export");
    fs::write(&tmp, &buf).ctx(|| format!("writing {}", tmp.display()))?;
    fs::rename(&tmp, path).ctx(|| format!("saving {}", path.display())).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e
    })?;
    Ok(count)
}

#[derive(Clone, Debug)]
pub struct CsvImportOptions {
    /// `None` = read the `#separator` directive, else auto-detect (tab / comma / semicolon / pipe).
    pub delimiter: Option<u8>,
    pub front_col: usize,
    pub back_col: usize,
    /// `None` = use the `#tags column` directive if present, otherwise no tags.
    pub tags_col: Option<usize>,
    /// `None` = auto-detect a "Front,Back" style header row.
    pub has_header: Option<bool>,
}

impl Default for CsvImportOptions {
    fn default() -> Self {
        CsvImportOptions { delimiter: None, front_col: 0, back_col: 1, tags_col: None, has_header: None }
    }
}

#[derive(Debug)]
pub struct CsvImport {
    pub deck: Deck,
    pub rows_skipped: usize,
    pub warnings: Vec<String>,
}

pub fn decode_text(bytes: &[u8]) -> (String, bool) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), false);
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return (utf16(rest, true), false);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return (utf16(rest, false), false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), false),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), true),
    }
}

fn separator_from_directive(v: &str) -> Option<u8> {
    match v.trim().to_lowercase().as_str() {
        "tab" => Some(b'\t'),
        "comma" => Some(b','),
        "semicolon" => Some(b';'),
        "pipe" => Some(b'|'),
        "space" => Some(b' '),
        other if other.len() == 1 && other.is_ascii() => Some(other.as_bytes()[0]),
        _ => None,
    }
}

fn detect_delimiter(body: &str) -> u8 {
    let mut counts = [(b'\t', 0usize), (b',', 0), (b';', 0), (b'|', 0)];
    for line in body.lines().filter(|l| !l.trim().is_empty()).take(5) {
        for (d, n) in counts.iter_mut() {
            let delim = *d;
            *n += line.bytes().filter(|b| *b == delim).count();
        }
    }
    // max_by_key returns the LAST maximum, so list ties in reverse preference order.
    let best = counts.iter().rev().max_by_key(|(_, n)| *n).copied().unwrap_or((b',', 0));
    if best.1 == 0 {
        b','
    } else {
        best.0
    }
}

fn is_header_row(cells: &[&str]) -> bool {
    let a = cells.first().map(|s| s.trim().to_lowercase()).unwrap_or_default();
    let b = cells.get(1).map(|s| s.trim().to_lowercase()).unwrap_or_default();
    matches!(a.as_str(), "front" | "term" | "question" | "word" | "prompt")
        && matches!(b.as_str(), "back" | "definition" | "answer" | "meaning" | "translation")
}

pub fn import_delimited(path: &Path, opts: &CsvImportOptions) -> Result<CsvImport> {
    let meta = fs::metadata(path).ctx(|| format!("opening {}", path.display()))?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(FunkiError::msg("This file is too large to import as text."));
    }
    let bytes = fs::read(path).ctx(|| format!("reading {}", path.display()))?;
    let (text, lossy) = decode_text(&bytes);
    let mut warnings = Vec::new();
    if lossy {
        warnings.push("The file is not valid UTF-8; some characters may be wrong. Re-save it as UTF-8 for best results.".to_string());
    }

    // Leading `#key:value` lines are Anki file directives, not data.
    let mut body_start = 0usize;
    let mut directive_sep = None;
    let mut html = false;
    let mut directive_tags_col = None;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if !t.starts_with('#') {
            break;
        }
        body_start += line.len();
        let lower = t.trim_start_matches('#').to_lowercase();
        if let Some(v) = lower.strip_prefix("separator:") {
            directive_sep = separator_from_directive(v);
        } else if let Some(v) = lower.strip_prefix("html:") {
            html = v.trim() == "true";
        } else if let Some(v) = lower.strip_prefix("tags column:") {
            directive_tags_col = v.trim().parse::<usize>().ok().filter(|n| *n >= 1).map(|n| n - 1);
        }
    }
    let body = &text[body_start..];

    let delimiter = opts.delimiter.or(directive_sep).unwrap_or_else(|| detect_delimiter(body));
    let tags_col = opts.tags_col.or(directive_tags_col);
    let mut reader = csv::ReaderBuilder::new().delimiter(delimiter).has_headers(false).flexible(true).from_reader(body.as_bytes());

    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut deck = Deck::new(&normalize_name(&name, "Imported deck"));
    let mut skipped = 0usize;
    let mut first = true;
    let clean = |s: &str| -> String {
        let t = if html { html_to_text(s) } else { s.replace("\r\n", "\n").trim().to_string() };
        t
    };
    for rec in reader.records() {
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                skipped += 1;
                if warnings.len() < 5 {
                    warnings.push(format!("Skipped an unreadable row: {e}"));
                }
                continue;
            }
        };
        if first {
            first = false;
            let cells: Vec<&str> = rec.iter().collect();
            let header = opts.has_header.unwrap_or_else(|| is_header_row(&cells));
            if header {
                continue;
            }
        }
        let front = clean(rec.get(opts.front_col).unwrap_or(""));
        if front.is_empty() {
            if rec.iter().any(|c| !c.trim().is_empty()) {
                skipped += 1; // row has data but nothing in the front column
            }
            continue;
        }
        let mut card = Card::new(front, clean(rec.get(opts.back_col).unwrap_or("")));
        if let Some(tc) = tags_col {
            card.tags = rec.get(tc).unwrap_or("").split_whitespace().map(str::to_string).collect();
        }
        deck.cards.push(card);
    }
    if deck.cards.is_empty() {
        return Err(FunkiError::msg("No cards were found in this file. Check the separator and column settings."));
    }
    Ok(CsvImport { deck, rows_skipped: skipped, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn tmp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("funki-csv-{}", Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn imports_anki_tsv_with_directives_quotes_and_tags() {
        let data = "#separator:tab\n#html:true\n#tags column:3\nhola\t<b>hello</b>\tgreet unit1\n\"two\nlines\"\tx &amp; y\t\n";
        let imp = import_delimited(&tmp("anki.txt", data.as_bytes()), &CsvImportOptions::default()).unwrap();
        assert_eq!(imp.deck.cards.len(), 2);
        assert_eq!(imp.deck.cards[0].back, "hello");
        assert_eq!(imp.deck.cards[0].tags, vec!["greet", "unit1"]);
        assert_eq!(imp.deck.cards[1].front, "two lines"); // html mode: newline is whitespace
        assert_eq!(imp.deck.cards[1].back, "x & y");
        assert_eq!(imp.deck.name, "anki");
    }

    #[test]
    fn detects_delimiters_and_headers() {
        let semi = import_delimited(&tmp("a.csv", b"Front;Back\nuno;one\ndos;two\n"), &CsvImportOptions::default()).unwrap();
        assert_eq!(semi.deck.cards.len(), 2);
        let comma = import_delimited(&tmp("b.csv", b"hola,hello\n\"a, b\",c\n"), &CsvImportOptions::default()).unwrap();
        assert_eq!(comma.deck.cards.len(), 2);
        assert_eq!(comma.deck.cards[1].front, "a, b");
        let one_col = import_delimited(&tmp("c.txt", b"alone\nsecond\n"), &CsvImportOptions::default()).unwrap();
        assert_eq!(one_col.deck.cards[1].back, "");
    }

    #[test]
    fn utf16_with_bom_and_utf8_bom_load() {
        let mut u16le = vec![0xFF, 0xFE];
        for u in "日本\t語\n".encode_utf16() {
            u16le.extend_from_slice(&u.to_le_bytes());
        }
        let imp = import_delimited(&tmp("u.txt", &u16le), &CsvImportOptions::default()).unwrap();
        assert_eq!((imp.deck.cards[0].front.as_str(), imp.deck.cards[0].back.as_str()), ("日本", "語"));
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("é,e\n".as_bytes());
        assert_eq!(import_delimited(&tmp("b.csv", &bom), &CsvImportOptions::default()).unwrap().deck.cards[0].front, "é");
    }

    #[test]
    fn empty_or_unusable_files_error_cleanly() {
        assert!(import_delimited(&tmp("e.csv", b""), &CsvImportOptions::default()).is_err());
        assert!(import_delimited(&tmp("h.csv", b"Front,Back\n"), &CsvImportOptions::default()).is_err());
        assert!(import_delimited(&std::env::temp_dir().join("funki-nope.csv"), &CsvImportOptions::default()).is_err());
    }

    #[test]
    fn export_formats_round_trip() {
        let mut d = Deck::new("Round");
        let mut c = Card::new("a, \"quoted\"\nline", "b & c");
        c.tags = vec!["x y".into()];
        d.cards.push(c);
        d.cards.push(Card::new("", "skipped"));

        let csv_path = tmp("o.csv", b"").with_file_name("out.csv");
        assert_eq!(export_deck_text(&d, &csv_path, ExportFormat::Csv).unwrap(), 1);
        let raw = fs::read(&csv_path).unwrap();
        assert!(raw.starts_with(&[0xEF, 0xBB, 0xBF]), "Excel needs a BOM");
        let back = import_delimited(&csv_path, &CsvImportOptions { tags_col: Some(2), ..Default::default() }).unwrap();
        assert_eq!(back.deck.cards[0].front, "a, \"quoted\"\nline");
        assert_eq!(back.deck.cards[0].tags, vec!["x_y"]);

        let tsv_path = csv_path.with_file_name("out.txt");
        export_deck_text(&d, &tsv_path, ExportFormat::AnkiTsv).unwrap();
        let text = fs::read_to_string(&tsv_path).unwrap();
        assert!(text.starts_with("#separator:tab\n#html:true\n#tags column:3\n"));
        let back = import_delimited(&tsv_path, &CsvImportOptions::default()).unwrap();
        assert_eq!(back.deck.cards[0].front, "a, \"quoted\"\nline");
        assert_eq!(back.deck.cards[0].back, "b & c");
    }
}
