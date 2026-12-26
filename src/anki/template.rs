// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Renders Anki card templates (`{{Field}}`, conditional sections, filters and
//! cloze deletions). JavaScript in templates is never run.

use crate::core::html;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Front,
    Back,
}

enum Node<'a> {
    Text(&'a str),
    Field(&'a str),
    Section {
        inverted: bool,
        name: &'a str,
        children: Vec<Node<'a>>,
    },
}

type Frame<'a> = (Option<(bool, &'a str)>, Vec<Node<'a>>);

fn parse(template: &str) -> Vec<Node<'_>> {
    let mut stack: Vec<Frame<'_>> = vec![(None, Vec::new())];
    let mut rest = template;
    fn push<'a>(stack: &mut [Frame<'a>], node: Node<'a>) {
        if let Some(top) = stack.last_mut() {
            top.1.push(node);
        }
    }
    fn close<'a>(stack: &mut Vec<Frame<'a>>) {
        if stack.len() > 1
            && let Some((Some((inverted, name)), children)) = stack.pop()
        {
            push(stack, Node::Section { inverted, name, children });
        }
    }
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start + 2..].find("}}") else { break };
        push(&mut stack, Node::Text(&rest[..start]));
        let key = rest[start + 2..start + 2 + len].trim();
        rest = &rest[start + 4 + len..];
        if let Some(name) = key.strip_prefix('#') {
            stack.push((Some((false, name.trim())), Vec::new()));
        } else if let Some(name) = key.strip_prefix('^') {
            stack.push((Some((true, name.trim())), Vec::new()));
        } else if let Some(name) = key.strip_prefix('/') {
            let matches = stack
                .iter()
                .any(|f| f.0.is_some_and(|(_, n)| n == name.trim()));
            // Close everything up to the matching section; ignore stray tags.
            while matches && stack.len() > 1 {
                let done = stack.last().and_then(|f| f.0).is_some_and(|(_, n)| n == name.trim());
                close(&mut stack);
                if done {
                    break;
                }
            }
        } else {
            push(&mut stack, Node::Field(key));
        }
    }
    push(&mut stack, Node::Text(rest));
    while stack.len() > 1 {
        close(&mut stack);
    }
    stack.pop().map(|f| f.1).unwrap_or_default()
}

pub struct Context<'a> {
    pub fields: &'a HashMap<String, String>,
    pub side: Side,
    /// 1-based cloze number for cloze note types.
    pub cloze: Option<u32>,
    pub front_side: &'a str,
}

pub fn render(template: &str, ctx: &Context<'_>) -> String {
    let mut out = String::new();
    render_nodes(&parse(template), ctx, &mut out, 0);
    out
}

fn render_nodes(nodes: &[Node<'_>], ctx: &Context<'_>, out: &mut String, depth: usize) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Section {
                inverted,
                name,
                children,
            } => {
                let present = match ctx.fields.get(*name) {
                    Some(v) => !html::is_blank(v),
                    // `{{#c1}}` is true on the card for cloze 1.
                    None => ctx.cloze.is_some_and(|c| *name == format!("c{c}")),
                };
                if present != *inverted && depth < 64 {
                    render_nodes(children, ctx, out, depth + 1);
                }
            }
            Node::Field(expr) => out.push_str(&field(expr, ctx)),
        }
    }
}

fn field(expr: &str, ctx: &Context<'_>) -> String {
    let mut parts: Vec<&str> = expr.split(':').collect();
    let name = parts.pop().unwrap_or("").trim();
    if name == "FrontSide" {
        return ctx.front_side.to_owned();
    }
    let Some(mut value) = ctx.fields.get(name).cloned() else {
        return String::new();
    };
    for filter in parts.iter().rev() {
        value = match filter.trim() {
            "cloze" => cloze(&value, ctx.cloze.unwrap_or(1), ctx.side),
            "text" => html::escape(&html::plain_text(&value)),
            // Hidden until answered, like Anki's hint link and type-in box.
            "hint" | "type" if ctx.side == Side::Front => String::new(),
            "furigana" => furigana(&value, |base, reading| format!("{base} ({reading})")),
            "kanji" => furigana(&value, |base, _| base.to_owned()),
            "kana" => furigana(&value, |_, reading| reading.to_owned()),
            f if f.starts_with("tts") => String::new(),
            _ => value,
        };
    }
    value
}

/// Anki's `base[reading]` notation.
fn furigana(text: &str, show: impl Fn(&str, &str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(len) = rest[open..].find(']') else { break };
        let reading = &rest[open + 1..open + len];
        let head = &rest[..open];
        let base_start = head
            .rfind([' ', '>'])
            .map_or(0, |i| i + 1);
        let base = &head[base_start..];
        if reading.starts_with("sound:") || base.is_empty() {
            out.push_str(&rest[..=open + len]);
        } else {
            // The space before an annotated word is only a separator.
            out.push_str(head[..base_start].strip_suffix(' ').unwrap_or(&head[..base_start]));
            out.push_str(&show(base, reading));
        }
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    out
}

struct Cloze {
    numbers: Vec<u32>,
    body: String,
    hint: Option<String>,
}

/// Parse `1::` or `1,2::` after `{{c`.
fn cloze_header(s: &str) -> Option<(Vec<u32>, usize)> {
    let end = s.find("::")?;
    if end == 0 || end > 40 {
        return None;
    }
    let numbers = s[..end]
        .split(',')
        .map(|n| n.parse().ok())
        .collect::<Option<Vec<u32>>>()?;
    Some((numbers, end + 2))
}

/// Walk the text, rendering (possibly nested) cloze deletions.
fn cloze(text: &str, active: u32, side: Side) -> String {
    let mut stack: Vec<Cloze> = Vec::new();
    let mut out = String::new();
    let mut i = 0;
    fn emit(stack: &mut [Cloze], out: &mut String, s: &str) {
        match stack.last_mut() {
            Some(c) => match &mut c.hint {
                Some(h) => h.push_str(s),
                None => c.body.push_str(s),
            },
            None => out.push_str(s),
        }
    }
    while i < text.len() {
        let rest = &text[i..];
        if let Some((numbers, used)) = rest.strip_prefix("{{c").and_then(cloze_header)
            && stack.len() < 32
        {
            stack.push(Cloze {
                numbers,
                body: String::new(),
                hint: None,
            });
            i += 3 + used;
        } else if rest.starts_with("}}") && !stack.is_empty() {
            if let Some(c) = stack.pop() {
                let rendered = match (c.numbers.contains(&active), side) {
                    (false, _) => c.body,
                    (true, Side::Back) => format!("<span class=\"cloze\">{}</span>", c.body),
                    (true, Side::Front) => format!(
                        "<span class=\"cloze\">[{}]</span>",
                        c.hint.as_deref().unwrap_or("...")
                    ),
                };
                emit(&mut stack, &mut out, &rendered);
            }
            i += 2;
        } else if rest.starts_with("::") && stack.last().is_some_and(|c| c.hint.is_none()) {
            if let Some(c) = stack.last_mut() {
                c.hint = Some(String::new());
            }
            i += 2;
        } else {
            let n = rest.chars().next().map_or(1, char::len_utf8);
            emit(&mut stack, &mut out, &rest[..n]);
            i += n;
        }
    }
    // Unterminated deletions are shown as typed.
    while let Some(c) = stack.pop() {
        let raw = format!("{{{{c{}::{}", c.numbers.first().copied().unwrap_or(1), c.body);
        emit(&mut stack, &mut out, &raw);
    }
    out
}

/// The back of a card as Funki shows it: the answer without a repeat of the
/// question that is already on screen.
pub fn render_answer(template: &str, fields: &HashMap<String, String>, cloze: Option<u32>) -> String {
    let mut ctx = Context {
        fields,
        side: Side::Back,
        cloze,
        front_side: "",
    };
    let mut back = trim_leading_breaks(&render(template, &ctx));
    // Anki marks where the answer starts with <hr id=answer>; the question above it
    // is the front, which Funki never shows together with the back.
    if let Some(rest) = after_answer_rule(&back) {
        back = trim_leading_breaks(rest);
    }
    if html::is_blank(&back) {
        ctx.side = Side::Front;
        let front = render(template, &ctx);
        ctx.side = Side::Back;
        ctx.front_side = &front;
        back = render(template, &ctx);
    }
    back
}

fn after_answer_rule(html: &str) -> Option<&str> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<hr") {
        let start = from + at;
        let end = lower[start..].find('>').map(|e| start + e + 1)?;
        let tag = &lower[start..end];
        if tag.contains("id=answer") || tag.contains("id=\"answer\"") || tag.contains("id='answer'") {
            let rest = &html[end..];
            return (!html::is_blank(rest)).then_some(rest);
        }
        from = end;
    }
    None
}

fn trim_leading_breaks(s: &str) -> String {
    let mut rest = s.trim();
    loop {
        let lower: String = rest.chars().take(24).collect::<String>().to_ascii_lowercase();
        let is_break = lower.starts_with("<hr") || lower.starts_with("<br");
        match rest.find('>') {
            Some(end) if is_break => rest = rest[end + 1..].trim_start(),
            _ => return rest.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
    }

    fn front(t: &str, f: &HashMap<String, String>, cloze: Option<u32>) -> String {
        render(t, &Context { fields: f, side: Side::Front, cloze, front_side: "" })
    }

    #[test]
    fn sections_and_filters() {
        let f = fields(&[("A", "<b>x</b>"), ("B", "<br>")]);
        assert_eq!(front("{{#A}}1{{/A}}{{#B}}2{{/B}}{{^B}}3{{/B}}{{text:A}}{{hint:A}}", &f, None), "13x");
    }

    #[test]
    fn cloze_front_and_back() {
        let f = fields(&[("T", "{{c1::Paris::city}} is in {{c2::France}}")]);
        assert_eq!(html::plain_text(&front("{{cloze:T}}", &f, Some(1))), "[city] is in France");
        assert_eq!(html::plain_text(&front("{{cloze:T}}", &f, Some(2))), "Paris is in [...]");
        assert_eq!(html::plain_text(&render_answer("{{cloze:T}}", &f, Some(2))), "Paris is in France");
    }

    #[test]
    fn nested_cloze_and_garbage() {
        let f = fields(&[("T", "{{c1::a {{c2::b}} c}}")]);
        assert_eq!(html::plain_text(&front("{{cloze:T}}", &f, Some(2))), "a [...] c");
        assert_eq!(html::plain_text(&front("{{cloze:T}}", &f, Some(1))), "[...]");
        for bad in ["{{", "}}", "{{#x}}", "{{/x}}", "{{c1::", "é{{cé::}}"] {
            let f = fields(&[("T", bad)]);
            let _ = (front(bad, &f, Some(1)), front("{{cloze:T}}", &f, Some(1)));
        }
    }

    #[test]
    fn answer_drops_front_side() {
        let f = fields(&[("F", "q"), ("B", "a")]);
        assert_eq!(render_answer("{{FrontSide}}\n\n<hr id=answer>\n\n{{B}}", &f, None), "a");
    }

    #[test]
    fn japanese_readings() {
        let f = fields(&[("J", "日本[にほん] 語[ご]")]);
        assert_eq!(front("{{kana:J}}", &f, None), "にほんご");
        assert_eq!(front("{{kanji:J}}", &f, None), "日本語");
    }
}
