// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Finds flashcard candidates in a Markdown note.

use super::html;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Markdown for the term.
    pub front: String,
    /// Markdown for the meaning.
    pub back: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// `term :: meaning`, `Q:` / `A:`, `**term**: meaning`, `==blank==`, tables.
    pub structured: bool,
    /// Each heading becomes a term, the text under it the meaning.
    pub headings: bool,
    /// Plain `term - meaning` and `term: meaning` lines.
    pub loose: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            structured: true,
            headings: false,
            loose: false,
        }
    }
}

fn strip_marker(line: &str) -> &str {
    let mut s = line.trim();
    for marker in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ ", "> "] {
        if let Some(rest) = s.strip_prefix(marker) {
            return rest.trim();
        }
    }
    if let Some((number, rest)) = s.split_once(". ")
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
    {
        s = rest.trim();
    }
    s
}

fn labelled<'a>(line: &'a str, labels: &[&str]) -> Option<&'a str> {
    labels.iter().find_map(|l| {
        line.get(..l.len())
            .filter(|head| head.eq_ignore_ascii_case(l))
            .map(|_| line[l.len()..].trim())
    })
}

/// `**term**: meaning` or `**term** — meaning`.
fn definition(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("**")?;
    let end = rest.find("**")?;
    let mut term = rest[..end].trim();
    let mut tail = rest[end + 2..].trim_start();
    let inside = term.ends_with(':');
    if inside {
        term = term.trim_end_matches(':').trim_end();
    } else {
        tail = [":", "—", "–", "- ", "="]
            .iter()
            .find_map(|sep| tail.strip_prefix(sep))?;
    }
    Some((term, tail.trim()))
}

fn loose_pair(line: &str) -> Option<(&str, &str)> {
    for sep in [" — ", " – ", " - ", ": ", " = "] {
        if let Some((a, b)) = line.split_once(sep)
            && a.chars().count() <= 80
        {
            return Some((a.trim(), b.trim()));
        }
    }
    None
}

fn table_cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

fn is_table_rule(cells: &[&str]) -> bool {
    cells
        .iter()
        .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

/// One card per `==highlighted==` span.
fn highlights(line: &str) -> Vec<Candidate> {
    let parts: Vec<&str> = line.split("==").collect();
    // An odd number of pieces means the markers are balanced.
    if parts.len() < 3 || parts.len() % 2 == 0 {
        return Vec::new();
    }
    if (1..parts.len()).step_by(2).any(|i| {
        parts[i].is_empty() || parts[i].starts_with(' ') || parts[i].ends_with(' ')
    }) {
        return Vec::new();
    }
    (1..parts.len())
        .step_by(2)
        .map(|hidden| {
            let join = |blank: bool| {
                parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| match i {
                        _ if i == hidden && blank => "[...]".to_owned(),
                        _ if i == hidden => format!("**{p}**"),
                        _ => (*p).to_owned(),
                    })
                    .collect::<String>()
            };
            Candidate {
                front: join(true),
                back: join(false),
                kind: "Fill the blank",
            }
        })
        .collect()
}

pub fn extract(markdown: &str, options: Options) -> Vec<Candidate> {
    let mut lines = Vec::new();
    let mut fenced = false;
    for line in markdown.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            lines.push("");
        } else {
            lines.push(if fenced { "" } else { line });
        }
    }
    let mut found: Vec<Candidate> = Vec::new();
    let mut add = |front: &str, back: &str, kind| {
        let (front, back) = (front.trim(), back.trim());
        if !front.is_empty() && !back.is_empty() {
            found.push(Candidate {
                front: front.to_owned(),
                back: back.to_owned(),
                kind,
            });
        }
    };
    let mut i = 0;
    while i < lines.len() && options.structured {
        let line = strip_marker(lines[i]);
        i += 1;
        if line.starts_with('#') {
            continue;
        }
        if let Some(cells) = table_cells(lines[i - 1]) {
            // A table: skip its header and rule, then read two-column rows.
            let ruled = lines
                .get(i)
                .and_then(|l| table_cells(l))
                .is_some_and(|c| is_table_rule(&c));
            if ruled && cells.len() >= 2 {
                i += 1;
                while let Some(row) = lines.get(i).and_then(|l| table_cells(l)) {
                    if row.len() >= 2 {
                        add(row[0], row[1], "Table row");
                    }
                    i += 1;
                }
            }
        } else if let Some(question) = labelled(line, &["Q:", "Question:"]) {
            let mut question = question.to_owned();
            while i < lines.len() {
                let next = strip_marker(lines[i]);
                if next.is_empty() || labelled(next, &["A:", "Answer:", "Q:", "Question:"]).is_some() {
                    break;
                }
                question.push('\n');
                question.push_str(next);
                i += 1;
            }
            if let Some(first) = lines.get(i).and_then(|l| labelled(strip_marker(l), &["A:", "Answer:"])) {
                let mut answer = first.to_owned();
                i += 1;
                while i < lines.len() {
                    let next = lines[i].trim();
                    if next.is_empty()
                        || next.starts_with('#')
                        || labelled(strip_marker(next), &["Q:", "Question:"]).is_some()
                    {
                        break;
                    }
                    answer.push('\n');
                    answer.push_str(next);
                    i += 1;
                }
                add(&question, &answer, "Question & answer");
            }
        } else if let Some((a, b)) = line.split_once("::")
            && !a.trim().is_empty()
            && !b.trim().is_empty()
            && !line.contains('`')
            && (a.ends_with(' ') || b.starts_with(' '))
        {
            add(a, b, "Term :: meaning");
        } else if let Some((a, b)) = definition(line) {
            add(a, b, "Definition");
        } else {
            let blanks = highlights(line);
            if !blanks.is_empty() {
                for c in blanks {
                    add(&c.front, &c.back, c.kind);
                }
            } else if options.loose
                && let Some((a, b)) = loose_pair(line)
            {
                add(a, b, "Simple pair");
            }
        }
    }
    if options.loose && !options.structured {
        for line in lines.iter().map(|l| strip_marker(l)) {
            if !line.starts_with(['#', '|'])
                && let Some((a, b)) = loose_pair(line)
            {
                add(a, b, "Simple pair");
            }
        }
    }
    if options.headings {
        let mut heading: Option<&str> = None;
        let mut body: Vec<&str> = Vec::new();
        for line in lines.iter().copied().chain(["# "]) {
            let t = line.trim_start();
            let level = t.chars().take_while(|&c| c == '#').count();
            if level > 0 && t[level..].starts_with(' ') {
                if let Some(h) = heading {
                    add(h, &body.join("\n"), "Heading");
                }
                heading = Some(t[level..].trim()).filter(|h| !h.is_empty());
                body.clear();
            } else {
                body.push(line);
            }
        }
    }
    let mut seen = HashSet::new();
    found.retain(|c| seen.insert((c.front.to_lowercase(), c.back.to_lowercase())));
    found
}

/// Wrap `marker`-delimited runs of already-escaped text in `<tag>`.
fn inline(text: &str, marker: &str, tag: &str) -> String {
    let parts: Vec<&str> = text.split(marker).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < parts.len() {
        out.push_str(parts[i]);
        if i + 1 < parts.len() {
            let inner = parts[i + 1];
            let paired = i + 2 < parts.len()
                && !inner.is_empty()
                && !inner.starts_with(char::is_whitespace)
                && !inner.ends_with(char::is_whitespace);
            if paired {
                out.push_str(&format!("<{tag}>{inner}</{tag}>"));
                i += 2;
                continue;
            }
            out.push_str(marker);
        }
        i += 1;
    }
    out
}

/// Convert the little Markdown that makes sense on a card into card HTML.
pub fn markdown_to_card_html(markdown: &str) -> String {
    markdown
        .trim()
        .lines()
        .map(|line| {
            let t = line.trim();
            let bullet = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "));
            let body = bullet.unwrap_or(t);
            // Text between backticks is literal.
            let escaped = html::escape(body);
            let pieces: Vec<&str> = escaped.split('`').collect();
            let balanced = pieces.len() % 2 == 1;
            let mut out = String::new();
            if bullet.is_some() {
                out.push_str("• ");
            }
            for (i, piece) in pieces.iter().enumerate() {
                if balanced && i % 2 == 1 {
                    out.push_str(&format!("<code>{piece}</code>"));
                } else {
                    if !balanced && i > 0 {
                        out.push('`');
                    }
                    out.push_str(&inline(&inline(piece, "**", "b"), "*", "i"));
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("<br>")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(md: &str, options: Options) -> Vec<(String, String)> {
        extract(md, options).into_iter().map(|c| (c.front, c.back)).collect()
    }

    #[test]
    fn structured_patterns() {
        let md = "apple :: a fruit\n- **Mitosis**: cell division\n**Osmosis:** water movement\n\
                  Q: 2+2?\nA: 4\n\nThe capital is ==Paris==.\n\n| fr | en |\n|---|---|\n| chat | cat |\n\
                  ```\ncode :: ignored\n```\nstd::vec::Vec\njust text - not a card\n";
        let got = pairs(md, Options::default());
        assert_eq!(got.len(), 6, "{got:#?}");
        assert_eq!(got[0], ("apple".into(), "a fruit".into()));
        assert_eq!(got[3], ("2+2?".into(), "4".into()));
        assert_eq!(got[4].0, "The capital is [...].");
        assert_eq!(got[5], ("chat".into(), "cat".into()));
    }

    #[test]
    fn headings_and_loose() {
        let o = Options { structured: false, headings: true, loose: false };
        assert_eq!(pairs("# A\none\n## B\n\n# C\nthree", o), [("A".into(), "one".into()), ("C".into(), "three".into())]);
        let o = Options { loose: true, ..Options::default() };
        assert_eq!(pairs("dog - le chien", o).len(), 1);
    }

    #[test]
    fn odd_input_is_safe() {
        for md in ["==", "====", "a == b == c", "| |", "**", "**:**", "Q:", "::", "é: ü", "###", "1. "] {
            let o = Options { structured: true, headings: true, loose: true };
            let _ = extract(md, o);
            let _ = markdown_to_card_html(md);
        }
        assert!(extract("if a == b and c == d", Options::default()).is_empty());
    }

    #[test]
    fn card_html_escapes_and_formats() {
        assert_eq!(markdown_to_card_html("**a** <x> `y*z*`"), "<b>a</b> &lt;x&gt; <code>y*z*</code>");
        assert_eq!(markdown_to_card_html("2 * 3 * 4"), "2 * 3 * 4");
    }
}
