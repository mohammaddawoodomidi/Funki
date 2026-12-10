//! A small renderer for Anki card templates and cloze deletions, so imported decks turn into
//! clean "front / back" cards instead of raw `{{Field}}` soup.
//!
//! Supported: `{{Field}}`, `{{FrontSide}}`, `{{cloze:Field}}`, `{{#Field}}..{{/Field}}` and
//! `{{^Field}}..{{/Field}}` sections (nestable). Typing (`type:`), hints, TTS and special fields
//! (`Tags`, `Deck`, ...) render as nothing. Unknown fields render as nothing.

use std::collections::BTreeSet;

const MAX_DEPTH: usize = 12;

pub struct Ctx<'a> {
    pub names: &'a [String],
    pub values: &'a [String],
    /// Replacement for `{{FrontSide}}` (empty when rendering the back, so the back only shows
    /// *new* information).
    pub front_side: &'a str,
    /// Active cloze number for `{{cloze:Field}}`.
    pub cloze: Option<u32>,
    /// `false` on the front (active cloze hidden), `true` on the back (revealed).
    pub reveal: bool,
}

impl Ctx<'_> {
    fn get(&self, name: &str) -> Option<&str> {
        let idx = self
            .names
            .iter()
            .position(|n| n == name)
            .or_else(|| self.names.iter().position(|n| n.eq_ignore_ascii_case(name)))?;
        Some(self.values.get(idx).map(String::as_str).unwrap_or(""))
    }
}

pub fn render(tmpl: &str, ctx: &Ctx) -> String {
    let mut out = String::with_capacity(tmpl.len());
    render_into(tmpl, ctx, &mut out, 0);
    out
}

fn render_into(tmpl: &str, ctx: &Ctx, out: &mut String, depth: usize) {
    let mut rest = tmpl;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]); // unterminated tag: keep literally
            return;
        };
        let tag = after[..end].trim();
        let following = &after[end + 2..];

        let section = tag.strip_prefix('#').map(|n| (n, false)).or_else(|| tag.strip_prefix('^').map(|n| (n, true)));
        if let Some((name, inverted)) = section {
            let name = name.trim();
            match find_section_end(following, name) {
                Some((inner_len, after_close)) => {
                    let non_empty = ctx.get(name).is_some_and(|v| !is_blank_html(v));
                    if non_empty != inverted && depth < MAX_DEPTH {
                        render_into(&following[..inner_len], ctx, out, depth + 1);
                    }
                    rest = &following[after_close..];
                }
                None => rest = following, // unmatched opener: drop the tag
            }
            continue;
        }
        if tag.starts_with('/') {
            rest = following; // stray closer
            continue;
        }
        out.push_str(&render_variable(tag, ctx));
        rest = following;
    }
    out.push_str(rest);
}

/// For the text after `{{#name}}`: (length of inner text, offset just past `{{/name}}`).
fn find_section_end(s: &str, name: &str) -> Option<(usize, usize)> {
    let mut depth = 1usize;
    let mut pos = 0usize;
    while let Some(rel) = s[pos..].find("{{") {
        let open = pos + rel;
        let rest = &s[open + 2..];
        let close_rel = rest.find("}}")?;
        let tag = rest[..close_rel].trim();
        let next = open + 2 + close_rel + 2;
        if let Some(n) = tag.strip_prefix('#').or_else(|| tag.strip_prefix('^')) {
            if n.trim() == name {
                depth += 1;
            }
        } else if let Some(n) = tag.strip_prefix('/') {
            if n.trim() == name {
                depth -= 1;
                if depth == 0 {
                    return Some((open, next));
                }
            }
        }
        pos = next;
    }
    None
}

fn render_variable(tag: &str, ctx: &Ctx) -> String {
    if tag == "FrontSide" {
        return ctx.front_side.to_string();
    }
    let parts: Vec<&str> = tag.split(':').collect();
    let field = parts.last().map(|s| s.trim()).unwrap_or("");
    let mods = &parts[..parts.len().saturating_sub(1)];

    if mods.iter().any(|m| {
        let m = m.trim();
        m == "type" || m == "hint" || m.starts_with("tts")
    }) {
        return String::new();
    }
    let Some(value) = ctx.get(field) else {
        return String::new(); // unknown field or special field (Tags, Deck, Card, ...)
    };
    if mods.iter().any(|m| m.trim() == "cloze") {
        return match ctx.cloze {
            Some(n) => cloze_render(value, n, ctx.reveal),
            None => cloze_render(value, 0, true),
        };
    }
    value.to_string()
}

/// True when HTML has no visible content (used for `{{#Field}}` conditionals).
fn is_blank_html(s: &str) -> bool {
    crate::htmltext::html_to_text(s).trim().is_empty() && !s.contains("<img")
}

// ------------------------------------------------------------------------------------------
// Cloze deletions:  {{c1::answer::hint}}
// ------------------------------------------------------------------------------------------

/// Cloze numbers (> 0) that occur in `text`.
pub fn cloze_numbers(text: &str) -> BTreeSet<u32> {
    let mut set = BTreeSet::new();
    let mut rest = text;
    while let Some(p) = rest.find("{{c") {
        let after = &rest[p + 3..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && after[digits.len()..].starts_with("::") {
            if let Ok(n) = digits.parse::<u32>() {
                if n > 0 {
                    set.insert(n);
                }
            }
        }
        rest = after;
    }
    set
}

pub fn is_cloze_text(text: &str) -> bool {
    !cloze_numbers(text).is_empty()
}

/// Render cloze markup. Cloze `active` is hidden as `[...]` / `[hint]` unless `reveal`;
/// all other clozes show their answer text.
pub fn cloze_render(text: &str, active: u32, reveal: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(p) = rest.find("{{c") {
        let after = &rest[p + 3..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        let is_cloze = !digits.is_empty() && after[digits.len()..].starts_with("::");
        let body_all = if is_cloze { &after[digits.len() + 2..] } else { "" };
        let end = if is_cloze { find_cloze_end(body_all) } else { None };
        let Some(end) = end else {
            out.push_str(&rest[..p + 3]); // not a (complete) cloze: keep the text, move on
            rest = after;
            continue;
        };
        out.push_str(&rest[..p]);
        let n: u32 = digits.parse().unwrap_or(0);
        let (answer, hint) = split_hint(&body_all[..end]);
        if n == active && !reveal {
            out.push('[');
            out.push_str(hint.filter(|h| !h.trim().is_empty()).unwrap_or("..."));
            out.push(']');
        } else {
            out.push_str(&cloze_render(answer, active, reveal)); // nested clozes
        }
        rest = &body_all[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Byte offset of the `}}` closing a cloze body, honouring nested `{{ }}`.
fn find_cloze_end(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i + 1 < b.len() {
        if b[i] == b'{' && b[i + 1] == b'{' {
            depth += 1;
            i += 2;
        } else if b[i] == b'}' && b[i + 1] == b'}' {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    None
}

/// Split `answer::hint` at the first top-level `::`.
fn split_hint(inner: &str) -> (&str, Option<&str>) {
    let b = inner.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i + 1 < b.len() {
        if b[i] == b'{' && b[i + 1] == b'{' {
            depth += 1;
            i += 2;
        } else if b[i] == b'}' && b[i + 1] == b'}' {
            depth = depth.saturating_sub(1);
            i += 2;
        } else if depth == 0 && b[i] == b':' && b[i + 1] == b':' {
            return (&inner[..i], Some(&inner[i + 2..]));
        } else {
            i += 1;
        }
    }
    (inner, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn basic_front_and_back() {
        let n = names(&["Front", "Back"]);
        let v = names(&["hola", "hello"]);
        let mut ctx = Ctx { names: &n, values: &v, front_side: "", cloze: None, reveal: false };
        let front = render("{{Front}}", &ctx);
        assert_eq!(front, "hola");
        ctx.reveal = true;
        let back = render("{{FrontSide}}<hr id=answer>{{Back}}", &ctx);
        assert_eq!(back, "<hr id=answer>hello");
    }

    #[test]
    fn conditionals_and_unknown_fields() {
        let n = names(&["A", "B"]);
        let v = names(&["x", "  <br> "]);
        let ctx = Ctx { names: &n, values: &v, front_side: "", cloze: None, reveal: true };
        assert_eq!(render("{{#A}}has A{{/A}}|{{#B}}has B{{/B}}|{{^B}}no B{{/B}}|{{Nope}}|{{Tags}}", &ctx), "has A||no B||");
    }

    #[test]
    fn nested_sections_and_stray_tags_do_not_loop_or_panic() {
        let n = names(&["A"]);
        let v = names(&["1"]);
        let ctx = Ctx { names: &n, values: &v, front_side: "", cloze: None, reveal: true };
        assert_eq!(render("{{#A}}x{{#A}}y{{/A}}z{{/A}}", &ctx), "xyz");
        assert_eq!(render("{{/A}}ok{{#A}}never closed", &ctx), "oknever closed"); // unmatched opener is dropped
        assert_eq!(render("broken {{A", &ctx), "broken {{A");
    }

    #[test]
    fn type_and_hint_render_empty_and_modifiers_pick_the_field() {
        let n = names(&["Text"]);
        let v = names(&["{{c1::Paris::city}} is big"]);
        let ctx = Ctx { names: &n, values: &v, front_side: "", cloze: Some(1), reveal: false };
        assert_eq!(render("{{type:Text}}{{hint:Text}}", &ctx), "");
        assert_eq!(render("{{cloze:Text}}", &ctx), "[city] is big");
        assert_eq!(render("{{text:Text}}", &ctx), "{{c1::Paris::city}} is big");
    }

    #[test]
    fn cloze_front_back_and_other_clozes() {
        let t = "{{c1::Paris::city}} is in {{c2::France}}";
        assert_eq!(cloze_render(t, 1, false), "[city] is in France");
        assert_eq!(cloze_render(t, 2, false), "Paris is in [...]");
        assert_eq!(cloze_render(t, 1, true), "Paris is in France");
        assert_eq!(cloze_numbers(t).into_iter().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn nested_and_malformed_clozes() {
        assert_eq!(cloze_render("{{c1::a {{c2::b}} c}}", 2, false), "a [...] c");
        assert_eq!(cloze_render("{{c1::unterminated", 1, false), "{{c1::unterminated");
        assert_eq!(cloze_render("{{cx::no}}", 1, false), "{{cx::no}}");
        assert!(!is_cloze_text("plain {{text}}"));
        assert!(!is_cloze_text("{{c0::zero}}"));
    }
}
