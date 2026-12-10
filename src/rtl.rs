//! Right-to-left text support (Persian, Arabic, Hebrew) for egui, which does neither letter joining
//! nor bidirectional ordering by itself.
//!
//! Pipeline for one line of *logical* text:
//!   1. `shape`   - choose the contextual letter forms (isolated / initial / medial / final) and
//!                  lam-alef ligatures by substituting Arabic Presentation Forms code points,
//!                  honouring the Persian zero-width non-joiner (ZWNJ);
//!   2. `reorder` - run the Unicode Bidirectional Algorithm (`unicode-bidi`) and emit the line in
//!                  *visual* order, mirroring brackets, keeping combining marks with their letters.
//! The result is an ordinary left-to-right string that egui can draw. Never feed it back into an
//! editor: edit the logical text, display the visual text.

use crate::rtl_table::{FORMS, LAM_ALEF};
use std::collections::HashMap;
use std::sync::OnceLock;
use unicode_bidi::BidiInfo;

pub fn is_rtl_char(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

pub fn has_rtl(s: &str) -> bool {
    s.chars().any(is_rtl_char)
}

fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Join {
    /// Joins on both sides (beh, seen, ...).
    Dual,
    /// Joins only to the letter before it (alef, dal, reh, waw, ...).
    Right,
    /// Never joins (hamza, ZWNJ).
    NonJoining,
    /// Combining mark: ignored when looking for the neighbouring letter.
    Transparent,
    /// Not an Arabic-script letter.
    Other,
}

struct Tables {
    forms: HashMap<char, (char, char, char, char)>, // iso, final, initial, medial ('\0' = none)
    lam_alef: HashMap<char, (char, char)>,          // alef variant -> (isolated, final) ligature
}

fn ch(u: u32) -> char {
    char::from_u32(u).filter(|_| u != 0).unwrap_or('\0')
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| Tables {
        forms: FORMS.iter().map(|&(b, i, f, n, m)| (ch(b), (ch(i), ch(f), ch(n), ch(m)))).collect(),
        lam_alef: LAM_ALEF.iter().map(|&(a, i, f)| (ch(a), (ch(i), ch(f)))).collect(),
    })
}

fn join_class(c: char) -> Join {
    match c {
        '\u{200C}' => return Join::NonJoining,
        '\u{200D}' | '\u{0640}' => return Join::Dual,
        _ => {}
    }
    if is_mark(c) {
        return Join::Transparent;
    }
    match tables().forms.get(&c) {
        Some(&(_, fin, ini, med)) => {
            if ini != '\0' && med != '\0' {
                Join::Dual
            } else if fin != '\0' {
                Join::Right
            } else {
                Join::NonJoining
            }
        }
        None => Join::Other,
    }
}

fn prev_is_dual(chars: &[char], i: usize) -> bool {
    let mut j = i;
    while j > 0 {
        j -= 1;
        match join_class(chars[j]) {
            Join::Transparent => continue,
            Join::Dual => return true,
            _ => return false,
        }
    }
    false
}

fn next_joins(chars: &[char], i: usize) -> bool {
    let mut j = i + 1;
    while j < chars.len() {
        match join_class(chars[j]) {
            Join::Transparent => j += 1,
            Join::Dual | Join::Right => return true,
            _ => return false,
        }
    }
    false
}

/// Contextual shaping of Arabic-script text (logical order in, logical order out).
pub fn shape(s: &str) -> String {
    if !has_rtl(s) {
        return s.to_string();
    }
    let t = tables();
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let class = join_class(c);
        if matches!(class, Join::Dual | Join::Right) && t.forms.contains_key(&c) {
            let joins_prev = prev_is_dual(&chars, i);
            if c == '\u{0644}' && i + 1 < chars.len() {
                if let Some(&(iso, fin)) = t.lam_alef.get(&chars[i + 1]) {
                    out.push(if joins_prev && fin != '\0' { fin } else { iso });
                    i += 2;
                    continue;
                }
            }
            let joins_next = class == Join::Dual && next_joins(&chars, i);
            let (iso, fin, ini, med) = t.forms[&c];
            let form = match (joins_prev, joins_next) {
                (false, false) => iso,
                (true, false) => fin,
                (false, true) => ini,
                (true, true) => med,
            };
            let pick = if form != '\0' {
                form
            } else if joins_prev && fin != '\0' {
                fin
            } else if iso != '\0' {
                iso
            } else {
                c
            };
            out.push(pick);
        } else if c != '\u{200C}' && c != '\u{200D}' {
            out.push(c); // ZWNJ / ZWJ only steer joining and are not drawn
        }
        i += 1;
    }
    out
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        other => other,
    }
}

/// Reorder one line of text into visual order. Returns the visual string and whether the
/// paragraph's base direction is right-to-left.
pub fn reorder(s: &str) -> (String, bool) {
    if s.is_empty() {
        return (String::new(), false);
    }
    let info = BidiInfo::new(s, None);
    let para_rtl = info.paragraphs.first().map(|p| p.level.is_rtl()).unwrap_or(false);

    // Clusters keep combining marks attached to their base letter through the reversal.
    let mut clusters: Vec<(String, u8)> = Vec::new();
    for (byte_idx, c) in s.char_indices() {
        if is_mark(c) {
            if let Some(last) = clusters.last_mut() {
                last.0.push(c);
                continue;
            }
        }
        clusters.push((c.to_string(), info.levels[byte_idx].number()));
    }

    // UAX #9 rule L2: from the highest level down to the lowest odd level, reverse every
    // maximal run of clusters whose level is at least that level.
    let max = clusters.iter().map(|c| c.1).max().unwrap_or(0);
    if let Some(min_odd) = clusters.iter().map(|c| c.1).filter(|l| l % 2 == 1).min() {
        for level in (min_odd..=max).rev() {
            let mut i = 0;
            while i < clusters.len() {
                if clusters[i].1 >= level {
                    let mut j = i;
                    while j < clusters.len() && clusters[j].1 >= level {
                        j += 1;
                    }
                    clusters[i..j].reverse();
                    i = j;
                } else {
                    i += 1;
                }
            }
        }
    }

    let mut out = String::with_capacity(s.len());
    for (text, level) in clusters {
        if level % 2 == 1 {
            out.extend(text.chars().map(mirror));
        } else {
            out.push_str(&text);
        }
    }
    (out, para_rtl)
}

/// Visual form of a single logical line (identity for text without right-to-left letters).
pub fn visual_line(s: &str) -> String {
    if has_rtl(s) {
        reorder(&shape(s)).0
    } else {
        s.to_string()
    }
}

/// Visual form plus "is the paragraph right-to-left".
pub fn visual_line_dir(s: &str) -> (String, bool) {
    if has_rtl(s) {
        reorder(&shape(s))
    } else {
        (s.to_string(), false)
    }
}

/// Greedy word wrap of *logical* text. `measure` returns the on-screen width of a visual string.
/// Lines are wrapped first and only then reordered, which is the only correct order for bidi text.
pub fn wrap_logical(text: &str, max_w: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if current.is_empty() || measure(&visual_line(&candidate)) <= max_w {
            current = candidate;
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    lines.push(current);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(codes: &[u32]) -> String {
        codes.iter().map(|&c| char::from_u32(c).unwrap()).collect()
    }

    #[test]
    fn plain_text_is_untouched() {
        assert_eq!(shape("Hello, wörld ñ İ"), "Hello, wörld ñ İ");
        assert_eq!(visual_line("Guten Tag ß"), "Guten Tag ß");
        assert!(!has_rtl("abc 123"));
    }

    #[test]
    fn salam_is_joined_correctly() {
        // سلام = seen(initial) + lam-alef(final ligature) + meem(isolated)
        let logical = s(&[0x0633, 0x0644, 0x0627, 0x0645]);
        assert_eq!(shape(&logical), s(&[0xFEB3, 0xFEFC, 0xFEE1]));
        // visual order is the reverse
        assert_eq!(visual_line(&logical), s(&[0xFEE1, 0xFEFC, 0xFEB3]));
    }

    #[test]
    fn lam_alef_ligature_and_isolated_letters() {
        assert_eq!(shape(&s(&[0x0644, 0x0627])), s(&[0xFEFB]));
        assert_eq!(shape(&s(&[0x0628])), s(&[0xFE8F]));
        // beh + lam + alef: lam-alef takes its final form after a joining letter
        assert_eq!(shape(&s(&[0x0628, 0x0644, 0x0627])), s(&[0xFE91, 0xFEFC]));
    }

    #[test]
    fn persian_zwnj_stops_joining_and_is_removed() {
        // می‌خواهم  (meem yeh ZWNJ khah alef heh meem)
        let logical = s(&[0x0645, 0x06CC, 0x200C, 0x062E, 0x0627, 0x0647, 0x0645]);
        assert_eq!(shape(&logical), s(&[0xFEE3, 0xFBFD, 0xFEA7, 0xFE8E, 0xFEEB, 0xFEE2]));
    }

    #[test]
    fn persian_specific_letters_have_forms() {
        // پ چ گ ک ی alone -> isolated forms
        assert_eq!(shape(&s(&[0x067E])), s(&[0xFB56]));
        assert_eq!(shape(&s(&[0x0686])), s(&[0xFB7A]));
        assert_eq!(shape(&s(&[0x06AF])), s(&[0xFB92]));
        assert_eq!(shape(&s(&[0x06A9])), s(&[0xFB8E]));
        assert_eq!(shape(&s(&[0x06CC])), s(&[0xFBFC]));
    }

    #[test]
    fn combining_marks_do_not_break_joining_and_stay_attached() {
        // beh + fatha + beh: the first beh still joins the second
        let shaped = shape(&s(&[0x0628, 0x064E, 0x0628]));
        assert_eq!(shaped, s(&[0xFE91, 0x064E, 0xFE90]));
        // after reordering the mark still follows its base letter
        let (visual, _) = reorder(&shaped);
        assert_eq!(visual, s(&[0xFE90, 0xFE91, 0x064E]));
    }

    #[test]
    fn mixed_direction_lines() {
        let persian = s(&[0x0633, 0x0644, 0x0627, 0x0645]);
        let rev = s(&[0xFEE1, 0xFEFC, 0xFEB3]);
        assert_eq!(visual_line(&format!("abc {persian}")), format!("abc {rev}"));
        let (v, rtl) = visual_line_dir(&format!("{persian} abc"));
        assert!(rtl);
        assert_eq!(v, format!("abc {rev}"));
    }

    #[test]
    fn brackets_are_mirrored_in_rtl_runs() {
        let a = s(&[0x0627]);
        let (v, rtl) = reorder(&format!("({a})"));
        assert!(rtl);
        // RTL paragraph: logical "(", alef, ")" displays as ( alef ) with brackets mirrored
        assert_eq!(v, format!("({a})"));
    }

    #[test]
    fn wrapping_happens_before_reordering() {
        let text = "aa bb cc dd";
        let lines = wrap_logical(text, 5.0, &|t: &str| t.chars().count() as f32);
        assert_eq!(lines, vec!["aa bb", "cc dd"]);
        assert_eq!(wrap_logical("", 10.0, &|t: &str| t.len() as f32), vec![""]);
        assert_eq!(wrap_logical("verylongword", 3.0, &|t: &str| t.len() as f32), vec!["verylongword"]);
    }
}
