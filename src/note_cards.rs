//! Turning note text into flashcards: parsing `term :: meaning` lines, and small helpers.
//!
//! Rules (kept deliberately simple and predictable):
//!  * a line containing `::` splits into front (left) and back (right); both must be non-empty;
//!  * list markers on the front (`- `, `* `, `• `, `1. `, `2) `) are ignored;
//!  * indented lines directly below a pair continue its back, one per line;
//!  * a blank line ends a pair; lines holding Anki cloze markup (`{{c1::...}}`) are skipped.

use crate::model::Deck;
use std::collections::HashSet;

const MAX_PAIRS: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub front: String,
    pub back: String,
}

fn strip_bullet(s: &str) -> &str {
    let t = s.trim_start();
    for marker in ["- ", "* ", "• ", "– "] {
        if let Some(rest) = t.strip_prefix(marker) {
            return rest.trim_start();
        }
    }
    // "12. " or "3) "
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 3 {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return r.trim_start();
        }
    }
    t
}

fn split_pair(line: &str) -> Option<Pair> {
    if line.contains("{{c") {
        return None;
    }
    let idx = line.find("::")?;
    let front = strip_bullet(line[..idx].trim()).trim();
    let back = line[idx + 2..].trim();
    if front.is_empty() || back.is_empty() {
        return None;
    }
    Some(Pair { front: front.to_string(), back: back.to_string() })
}

pub fn extract_pairs(body: &str) -> Vec<Pair> {
    let mut out: Vec<Pair> = Vec::new();
    let mut open: Option<usize> = None; // pair that indented lines may continue
    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() {
            open = None;
            continue;
        }
        if let Some(pair) = split_pair(line) {
            out.push(pair);
            open = Some(out.len() - 1);
            if out.len() >= MAX_PAIRS {
                break;
            }
            continue;
        }
        let indented = raw.starts_with(' ') || raw.starts_with('\t');
        match (indented, open) {
            (true, Some(i)) => {
                out[i].back.push('\n');
                out[i].back.push_str(line);
            }
            _ => open = None,
        }
    }
    out
}

/// Substring by *character* indices (egui text selections count characters, not bytes).
pub fn char_slice(text: &str, start: usize, end: usize) -> String {
    text.chars().skip(start).take(end.saturating_sub(start)).collect()
}

/// Case-, accent- and script-insensitive form used for searching and duplicate detection.
///  * lower-cases, including Turkish dotted/dotless i (İ, ı -> i);
///  * strips Latin diacritics (ä ö ü ß ç ğ ş ñ á é ...);
///  * Persian/Arabic: unifies Arabic and Persian yeh/kaf, drops tashkeel, tatweel and ZWNJ.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        match c {
            '\u{0307}' | '\u{200C}' | '\u{200D}' | '\u{0640}' => {}
            '\u{064B}'..='\u{065F}' | '\u{0670}' => {}
            '\u{064A}' | '\u{0649}' => out.push('\u{06CC}'), // Arabic yeh / alef maksura -> Persian yeh
            '\u{0643}' => out.push('\u{06A9}'),               // Arabic kaf -> Persian kaf
            'ı' | 'İ' => out.push('i'),
            'ß' => out.push_str("ss"),
            'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ğ' => out.push('g'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ñ' => out.push('n'),
            'ö' | 'ò' | 'ó' | 'ô' | 'õ' => out.push('o'),
            'ş' | 'š' => out.push('s'),
            'ü' | 'ù' | 'ú' | 'û' => out.push('u'),
            other => out.push(other),
        }
    }
    out
}

/// Normalised key for "is this front already in the deck?" checks.
pub fn norm(s: &str) -> String {
    fold(&s.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn fronts_of(deck: Option<&Deck>) -> HashSet<String> {
    deck.map(|d| d.cards.iter().map(|c| norm(&c.front)).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(f: &str, b: &str) -> Pair {
        Pair { front: f.into(), back: b.into() }
    }

    #[test]
    fn basic_pairs_and_spacing() {
        let v = extract_pairs("hola :: hello\nadiós::goodbye\n\nnot a pair\n  :: no front\nno back ::");
        assert_eq!(v, vec![p("hola", "hello"), p("adiós", "goodbye")]);
    }

    #[test]
    fn bullets_and_numbers_are_ignored_on_the_front() {
        let v = extract_pairs("- uno :: one\n* dos :: two\n• tres :: three\n4. cuatro :: four\n5) cinco :: five\n2024 :: a year");
        let fronts: Vec<&str> = v.iter().map(|x| x.front.as_str()).collect();
        assert_eq!(fronts, vec!["uno", "dos", "tres", "cuatro", "cinco", "2024"]);
    }

    #[test]
    fn indented_lines_continue_the_back_until_a_blank_line() {
        let v = extract_pairs("verb :: to do\n   (irregular)\n\tpast: did\nnot indented\n  orphan line");
        assert_eq!(v, vec![p("verb", "to do\n(irregular)\npast: did")]);
    }

    #[test]
    fn cloze_markup_and_blank_sides_are_skipped() {
        assert!(extract_pairs("{{c1::Paris}} is the capital :: France").is_empty());
        assert!(extract_pairs("::\nx ::\n:: y").is_empty());
    }

    #[test]
    fn unicode_and_crlf() {
        let v = extract_pairs("日本 :: Japan\r\n猫 :: cat\r\n");
        assert_eq!(v, vec![p("日本", "Japan"), p("猫", "cat")]);
    }

    #[test]
    fn selection_slicing_counts_characters() {
        assert_eq!(char_slice("héllo wörld", 1, 5), "éllo");
        assert_eq!(char_slice("abc", 2, 99), "c");
        assert_eq!(char_slice("abc", 5, 2), "");
    }

    #[test]
    fn folding_handles_turkish_german_spanish_and_persian() {
        assert_eq!(fold("İstanbul ISPARTA ışık"), "istanbul isparta isik");
        assert_eq!(fold("Straße Übung Köln"), "strasse ubung koln");
        assert_eq!(fold("Niño ¿Qué?"), "nino ¿que?");
        // Arabic yeh/kaf and ZWNJ are unified with their Persian counterparts
        assert_eq!(fold("\u{064A}\u{0643}"), "\u{06CC}\u{06A9}");
        assert_eq!(fold("\u{0645}\u{06CC}\u{200C}\u{062E}"), fold("\u{0645}\u{06CC}\u{062E}"));
    }

    #[test]
    fn duplicate_keys_ignore_case_and_spacing() {
        assert_eq!(norm("  Hola   MUNDO "), "hola mundo");
        let mut d = Deck::new("t");
        d.cards.push(crate::model::Card::new("Hola", "x"));
        assert!(fronts_of(Some(&d)).contains(&norm(" hola ")));
        assert!(fronts_of(None).is_empty());
    }
}
