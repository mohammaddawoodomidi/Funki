// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Hidden card content and the buttons that show it.
//!
//! Many Anki cards hide an answer or a hint with `display:none` and add a link whose
//! `onclick` shows it. Funki never runs JavaScript. Instead it reads the page like a
//! reader would: it finds the hidden element, finds the button that names it, and turns
//! the pair into one reveal button (`<funki-reveal>`).
//!
//! Recognised buttons, in the order they are tried (anything else is left alone):
//! - an `onclick` that names the element: `getElementById('x')` or `querySelector('#x')`;
//! - an `onclick` that calls a function of the card's own script (up to two calls deep)
//!   which names the element, or which is given the element's id as an argument and then
//!   looks elements up;
//! - an `onclick` using `nextElementSibling`/`nextSibling` when the hidden element is the
//!   very next element;
//! - a script line `getElementById('button').onclick = …` or `.addEventListener('click', …)`
//!   whose handler names the element.
//!
//! Content that is hidden and has no recognised button is dropped only when nothing in
//! the card's scripts could show it. If a script mentions it, it stays visible, because
//! hiding something a script might have shown would lose text.

use super::html::{self, Token};
use std::borrow::Cow;

const MAX_HTML: usize = 2_000_000;
const MAX_TAGS: usize = 20_000;

struct El {
    name: String,
    closing: bool,
    start: usize,
    end: usize,
    hidden: bool,
    selfclosing: bool,
    id: Option<String>,
    onclick: Option<String>,
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "br" | "hr" | "img" | "input" | "meta" | "link" | "area" | "base" | "col" | "embed" | "source" | "track" | "wbr"
    )
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect()
}

/// The text of every `<script>` in the page.
fn script_texts(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(open) = html::find_ci(rest, "<script") {
        let after = &rest[open..];
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let end = html::find_ci(body, "</script").unwrap_or(body.len());
        out.push_str(&body[..end]);
        out.push('\n');
        rest = &body[end..];
    }
    out
}

fn elements(html: &str) -> Vec<El> {
    let base = html.as_ptr() as usize;
    let mut out = Vec::new();
    for token in html::tokenize(html) {
        if let Token::Tag(tag, raw) = token {
            let start = raw.as_ptr() as usize - base;
            let style = tag.attr("style").map(|s| squash(&s).to_ascii_lowercase()).unwrap_or_default();
            out.push(El {
                hidden: !tag.closing && (tag.attr("hidden").is_some() || style.contains("display:none")),
                selfclosing: raw.ends_with("/>") || is_void(&tag.name),
                id: tag.attr("id").filter(|i| !i.is_empty()),
                onclick: tag.attr("onclick").map(|c| squash(&c)),
                name: tag.name,
                closing: tag.closing,
                start,
                end: start + raw.len(),
            });
        }
    }
    out
}

/// The index of the tag that closes the element opened at `i`.
fn close_of(els: &[El], i: usize) -> Option<usize> {
    if els[i].selfclosing || els[i].closing {
        return None;
    }
    let mut depth = 0i32;
    for (k, e) in els.iter().enumerate().skip(i) {
        if e.name != els[i].name {
            continue;
        }
        if e.closing {
            depth -= 1;
            if depth == 0 {
                return Some(k);
            }
        } else if !e.selfclosing {
            depth += 1;
        }
    }
    None
}

/// Does `text` look up the element `id`?
fn names(text: &str, id: &str) -> bool {
    ['\'', '"', '`'].iter().any(|q| {
        text.contains(&format!("getElementById({q}{id}{q})"))
            || text.contains(&format!("querySelector({q}#{id}{q})"))
            || text.contains(&format!("querySelectorAll({q}#{id}{q})"))
    })
}

fn quoted(text: &str, id: &str) -> bool {
    ['\'', '"', '`'].iter().any(|q| text.contains(&format!("{q}{id}{q}")))
}

/// The text from the `{` at or after `from` to its matching `}`, or up to the next `;`
/// for a handler without braces.
fn handler(s: &str, from: usize) -> Option<&str> {
    let tail = s.get(from..)?;
    let brace = tail.find('{');
    let semi = tail.find(';').unwrap_or(tail.len());
    match brace {
        Some(b) if b <= semi || b < 40 => {
            let mut depth = 0i32;
            for (i, c) in tail[b..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(&tail[..b + i + 1]);
                        }
                    }
                    _ => {}
                }
            }
            Some(&tail[..tail.floor_char_boundary(tail.len().min(b + 4000))])
        }
        _ => Some(&tail[..semi]),
    }
}

/// Bodies of the script functions called `name`.
fn bodies<'a>(script: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    for pattern in [format!("function{name}("), format!("{name}=function("), format!("{name}=()=>"), format!("{name}=(")] {
        let mut from = 0;
        while let Some(at) = script[from..].find(&pattern) {
            let at = from + at;
            // The pattern must start a name, not end a longer one.
            let boundary = script[..at].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$') || pattern.starts_with("function"));
            if boundary && let Some(b) = handler(script, at + pattern.len()) {
                out.push(b);
            }
            from = at + pattern.len();
        }
    }
    out
}

fn called(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    for (i, _) in text.match_indices('(') {
        let mut s = i;
        while s > 0 && (bytes[s - 1].is_ascii_alphanumeric() || bytes[s - 1] == b'_' || bytes[s - 1] == b'$') {
            s -= 1;
        }
        if s < i {
            out.push(&text[s..i]);
        }
    }
    out
}

fn reaches(text: &str, id: &str, script: &str, depth: u8) -> bool {
    if names(text, id) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let literal = quoted(text, id);
    called(text).into_iter().any(|f| {
        bodies(script, f).into_iter().any(|body| {
            reaches(body, id, script, depth - 1) || (literal && (body.contains("getElementById(") || body.contains("querySelector(")))
        })
    })
}

/// Handlers that a script attaches to the element `id`.
fn listeners<'a>(script: &'a str, id: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    for q in ['\'', '"', '`'] {
        for lookup in [format!("getElementById({q}{id}{q})"), format!("querySelector({q}#{id}{q})")] {
            let mut from = 0;
            while let Some(at) = script[from..].find(&lookup) {
                let after = from + at + lookup.len();
                let tail = &script[after..];
                let skip = if tail.starts_with(".onclick=") {
                    Some(".onclick=".len())
                } else {
                    ['\'', '"', '`'].iter().find_map(|q2| {
                        let p = format!(".addEventListener({q2}click{q2},");
                        tail.starts_with(&p).then_some(p.len())
                    })
                };
                if let Some(skip) = skip
                    && let Some(h) = handler(script, after + skip)
                {
                    out.push(h);
                }
                from = after;
            }
        }
    }
    out
}

/// Is `els[k]` (an opening tag) a button for the hidden element opened at `h`?
fn is_button(html: &str, els: &[El], k: usize, h: usize, script: &str) -> bool {
    let Some(id) = els[h].id.as_deref() else { return false };
    let e = &els[k];
    if let Some(on) = &e.onclick {
        if reaches(on, id, script, 2) {
            return true;
        }
        if (on.contains("nextElementSibling") || on.contains("nextSibling")) && close_of(els, k).is_some_and(|c| next_element(html, els, c) == Some(h)) {
            return true;
        }
    }
    e.id.as_deref().is_some_and(|own| listeners(script, own).into_iter().any(|body| reaches(body, id, script, 2)))
}

/// The opening tag right after element `c` closes, if only blanks lie between.
fn next_element(html: &str, els: &[El], c: usize) -> Option<usize> {
    let next = els.get(c + 1)?;
    (html[els[c].end..next.start].trim().is_empty() && !next.closing).then_some(c + 1)
}

fn visible_text(html: &str) -> String {
    let mut out = String::new();
    for token in html::tokenize(html) {
        if let Token::Text(t) = token {
            out.push_str(&html::decode(t));
            out.push(' ');
        }
    }
    let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(60).collect()
}

fn splice(html: &str, lo: usize, hi: usize, edits: &[(usize, usize, String)]) -> String {
    let mut out = String::new();
    let mut at = lo;
    for (s, e, text) in edits.iter().filter(|(s, e, _)| *s >= lo && *e <= hi) {
        if *s >= at {
            out.push_str(&html[at..*s]);
            out.push_str(text);
            at = *e;
        }
    }
    out.push_str(&html[at..hi]);
    out
}

/// Turn hidden content and its buttons into `<funki-reveal>` elements. Returns the page
/// unchanged when it has nothing hidden.
pub fn rewrite(html: &str) -> Cow<'_, str> {
    if html.len() > MAX_HTML || (html::find_ci(html, "display").is_none() && html::find_ci(html, "hidden").is_none()) {
        return Cow::Borrowed(html);
    }
    let els = elements(html);
    if els.len() > MAX_TAGS || !els.iter().any(|e| e.hidden) {
        return Cow::Borrowed(html);
    }
    let script = squash(&script_texts(html));
    let any_handler = !script.is_empty() || els.iter().any(|e| e.onclick.is_some());

    // Outermost hidden elements with a closing tag: (open, close).
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    let mut until = 0;
    for i in 0..els.len() {
        if i >= until && els[i].hidden {
            if let Some(c) = close_of(&els, i) {
                hidden.push((i, c));
                until = c + 1;
            }
        }
    }
    let inside = |k: usize| hidden.iter().any(|&(o, c)| k > o && k < c);

    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    // Per button: (open, close, the hidden elements it shows).
    let mut groups: Vec<(usize, usize, Vec<(usize, usize)>)> = Vec::new();
    let mut claimed: Vec<(usize, usize)> = Vec::new();
    for &(o, c) in &hidden {
        let buttons: Vec<usize> = (0..els.len()).filter(|&k| !els[k].closing && k != o && is_button(html, &els, k, o, &script)).collect();
        let outside: Vec<usize> = buttons.iter().copied().filter(|&k| !inside(k)).collect();
        let Some(&first) = outside.first() else {
            // No button. Drop it only if nothing could show it.
            let sure = !any_handler
                || els[o].id.as_deref().is_some_and(|id| {
                    !script.contains(id) && !els.iter().any(|e| e.onclick.as_deref().is_some_and(|on| on.contains(id)))
                });
            if sure {
                edits.push((els[o].start, els[c].end, String::new()));
            }
            continue;
        };
        let Some(fc) = close_of(&els, first) else { continue };
        // A button nested inside a button is read as one.
        if claimed.iter().any(|&(a, b)| first > a && first < b) {
            continue;
        }
        claimed.push((first, fc));
        let mut shown = vec![(o, c)];
        // Other buttons for the same element are redundant.
        for &k in &outside[1..] {
            if let Some(kc) = close_of(&els, k) {
                edits.push((els[k].start, els[kc].end, String::new()));
            }
        }
        if let Some(g) = groups.iter_mut().find(|g| g.0 == first) {
            g.2.append(&mut shown);
        } else {
            groups.push((first, fc, shown));
        }
        // Buttons inside the hidden element (a "hide again" link) are not needed.
        for &k in buttons.iter().filter(|&&k| inside(k) && k > o && k < c) {
            if let Some(kc) = close_of(&els, k).filter(|&kc| kc < c) {
                edits.push((els[k].start, els[kc].end, String::new()));
            }
        }
        edits.push((els[o].start, els[c].end, String::new()));
    }
    // Build the reveal elements. Edits inside a hidden element apply to its text.
    let inner_edits = edits.clone();
    for (first, fc, shown) in groups {
        let label = visible_text(&html[els[first].end..els[fc].start]);
        let mut body = String::new();
        for (o, c) in shown {
            body.push_str(&splice(html, els[o].end, els[c].start, &inner_edits));
        }
        let replacement = format!("<funki-reveal label=\"{}\">{body}</funki-reveal>", html::attr_escape(&label));
        edits.push((els[first].start, els[fc].end, replacement));
    }
    if edits.is_empty() {
        return Cow::Borrowed(html);
    }
    edits.sort_by_key(|(s, e, _)| (*s, std::cmp::Reverse(*e)));
    // Edits nested in a removed element are part of it.
    let mut flat: Vec<(usize, usize, String)> = Vec::new();
    for edit in edits {
        match flat.last() {
            Some(last) if edit.0 < last.1 => {
                if edit.1 > last.1 {
                    // Partial overlap: the page is too tangled to rewrite safely.
                    return Cow::Borrowed(html);
                }
            }
            _ => flat.push(edit),
        }
    }
    Cow::Owned(splice(html, 0, html.len(), &flat))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(html: &str) -> String {
        html::plain_text(html)
    }

    #[test]
    fn a_link_that_shows_an_element_becomes_a_reveal_button() {
        let page = r##"Q? <a href="#" onclick="document.getElementById('h1').style.display='block'; return false;">Show hint</a><div id="h1" style="display: none">The hint</div>"##;
        let out = rewrite(page);
        assert!(out.contains("<funki-reveal label=\"Show hint\">The hint</funki-reveal>"), "{out}");
        assert!(!out.contains("display"), "{out}");
    }

    #[test]
    fn buttons_that_call_the_cards_own_function_are_found() {
        let page = r#"<button onclick="toggle()">Answer</button><p id="ans" style="display:none">42</p>
            <script>function toggle() { var x = document.getElementById("ans"); x.style.display = x.style.display == 'none' ? 'block' : 'none'; }</script>"#;
        let out = rewrite(page);
        assert!(out.contains("<funki-reveal label=\"Answer\">42</funki-reveal>"), "{out}");
        assert!(matches!(html::to_blocks(page).as_slice(), [html::Block::Reveal { label, body }] if label == "Answer" && body.len() == 1), "scripts never show as text");
        let page = r#"<span onclick="show('a1')">More</span><div id="a1" hidden>Extra</div>
            <script>function show(id){document.getElementById(id).hidden=false}</script>"#;
        assert!(rewrite(page).contains("<funki-reveal label=\"More\">Extra</funki-reveal>"));
    }

    #[test]
    fn listeners_and_next_siblings_are_found() {
        let page = r#"<button id="b">Why?</button><div id="why" style="display:none">Because</div>
            <script>document.getElementById('b').addEventListener('click', function () { document.getElementById('why').style.display = 'block'; });</script>"#;
        assert!(rewrite(page).contains("<funki-reveal label=\"Why?\">Because</funki-reveal>"));
        let page = r#"<button onclick="this.nextElementSibling.style.display='block'">Peek</button> <div id="n" style="display:none">Hidden text</div>"#;
        assert!(rewrite(page).contains("<funki-reveal label=\"Peek\">Hidden text</funki-reveal>"));
        let page = r#"<button onclick="this.nextElementSibling.style.display='block'">Peek</button><p>Other</p><div id="n" style="display:none">Hidden text</div>"#;
        assert!(!rewrite(page).contains("funki-reveal"), "only the very next element counts");
    }

    #[test]
    fn hide_again_links_and_second_buttons_are_removed() {
        let page = r#"<a onclick="document.getElementById('x').style.display='block'">Open</a>
            <div id="x" style="display:none">Body <a onclick="document.getElementById('x').style.display='none'">Close</a></div>"#;
        let out = rewrite(page);
        assert_eq!(out.matches("funki-reveal").count(), 2, "{out}");
        assert!(out.contains("Body"), "{out}");
        assert!(!out.contains("Close"), "{out}");
        // On the card itself only the button shows; the text is behind it (and still searchable).
        let blocks = html::to_blocks(page);
        assert!(matches!(blocks.as_slice(), [html::Block::Reveal { label, .. }] if label == "Open"), "{blocks:?}");
        let found = text(page);
        assert!(found.contains("Body") && !found.contains("Close"), "{found}");
    }

    #[test]
    fn hidden_content_nobody_can_show_is_dropped_and_unclear_content_is_kept() {
        assert_eq!(text("Visible <span style='display:none'>secret</span> text"), "Visible text");
        assert_eq!(text("<div hidden>x</div>Shown"), "Shown");
        // A script mentions the element, but not in a form we understand: keep the text.
        let page = r#"<div id="z" style="display:none">Maybe</div><script>run(z)</script><script>var q='z'</script>"#;
        assert!(text(page).contains("Maybe"));
        // Unrelated scripts do not save content that is hidden for good.
        let page = r#"<div id="gone" style="display:none">Gone</div><script>var a = 1;</script>"#;
        assert!(!text(page).contains("Gone"));
    }

    #[test]
    fn pages_without_hidden_content_are_returned_untouched() {
        let page = "<div style=\"display:block\">Fine</div> <b>bold</b>";
        assert!(matches!(rewrite(page), Cow::Borrowed(_)));
        assert!(matches!(rewrite("plain"), Cow::Borrowed(_)));
        // An unclosed hidden element is left as it is.
        assert!(text("<div style='display:none'>unclosed").contains("unclosed"));
    }

    #[test]
    fn one_button_can_show_several_elements() {
        let page = r#"<a onclick="document.getElementById('a').style.display='block';document.getElementById('b').style.display='block'">Both</a>
            <p id="a" style="display:none">One</p><p id="b" style="display:none">Two</p>"#;
        let out = rewrite(page);
        assert_eq!(out.matches("<funki-reveal").count(), 1, "{out}");
        assert!(out.contains("One") && out.contains("Two"));
    }

    #[test]
    fn pictures_and_sounds_inside_a_reveal_are_still_found() {
        let page = r##"<a onclick="document.getElementById('p').style.display='block'">Map</a><div id="p" style="display:none"><img src="map.png">[sound:a.mp3]</div>"##;
        assert_eq!(html::media_refs(page), vec!["map.png".to_owned(), "a.mp3".to_owned()]);
    }

    #[test]
    fn tangled_pages_never_panic() {
        let pieces = [
            "<div id=\"a\" style=\"display:none\">", "</div>", "<a onclick=\"document.getElementById('a').style.display='block'\">", "</a>", "<script>function f(){document.getElementById('a')}", "</script>",
            "é€😀", "<span hidden>", "</span>", "<button onclick=\"f()\">", "</button>", "<", ">", "\"", "'", "{", "}", "<div id=a style='display:none'", "<p hidden", "nextElementSibling",
            "<script>document.getElementById('b').onclick=function(){", "<funki-reveal label=\"x\">", "</funki-reveal>",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..3000 {
            let mut page = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                page.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            let _ = html::to_blocks(&page);
            let _ = html::plain_text(&page);
        }
    }
}
