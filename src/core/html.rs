// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! A forgiving parser for the HTML that Anki cards contain. Nothing is ever
//! executed or fetched: scripts and styles are dropped.

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub cloze: bool,
    pub small: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

/// One mask of an image-occlusion card. Coordinates are fractions of the image
/// (older Anki versions stored pixels; a value above 1.5 is read as pixels).
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    Rect { left: f32, top: f32, width: f32, height: f32 },
    Ellipse { left: f32, top: f32, rx: f32, ry: f32 },
    Polygon(Vec<(f32, f32)>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    /// The cloze number: the card with this number hides (or reveals) the shape.
    pub group: u32,
    /// Also hide this shape on other groups' cards.
    pub hide_always: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(Vec<Span>),
    Image(String),
    /// A picture with masks over parts of it (an Anki image-occlusion card).
    Occluded { src: String, shapes: Vec<Shape>, active: u32, reveal: bool },
    Audio(String),
    Rule,
    /// Content behind a button (hidden on the card until it is asked for).
    Reveal { label: String, body: Vec<Block> },
}

impl Block {
    /// Characters of text this block shows at first (hidden content does not count).
    pub fn text_chars(&self) -> usize {
        match self {
            Block::Text(spans) => spans.iter().map(|s| s.text.chars().count()).sum(),
            _ => 0,
        }
    }
}

#[derive(Debug)]
pub struct Tag<'a> {
    pub name: String,
    pub closing: bool,
    attrs: &'a str,
}

impl Tag<'_> {
    pub fn attr(&self, wanted: &str) -> Option<String> {
        let mut rest = self.attrs;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                return None;
            }
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '=')
                .unwrap_or(rest.len());
            let (key, after) = rest.split_at(end.max(1).min(rest.len()));
            rest = after.trim_start();
            let mut value = "";
            if let Some(v) = rest.strip_prefix('=') {
                let v = v.trim_start();
                match v.chars().next() {
                    Some(q @ ('"' | '\'')) => {
                        let inner = &v[1..];
                        let close = inner.find(q).unwrap_or(inner.len());
                        value = &inner[..close];
                        rest = inner.get(close + 1..).unwrap_or("");
                    }
                    _ => {
                        let close = v.find(char::is_whitespace).unwrap_or(v.len());
                        value = &v[..close];
                        rest = &v[close..];
                    }
                }
            }
            if key.eq_ignore_ascii_case(wanted) {
                return Some(decode(value));
            }
        }
    }
}

pub enum Token<'a> {
    Text(&'a str),
    /// The parsed tag plus its exact source text.
    Tag(Tag<'a>, &'a str),
}

/// Remove characters that have no visible form but that fonts draw as empty boxes:
/// zero-width spaces, direction marks, the byte-order mark, soft hyphens and
/// emoji variation selectors. (A zero-width non-joiner is kept: Persian needs it.)
pub fn strip_invisible(text: &str) -> String {
    if !text.chars().any(is_invisible) {
        return text.to_owned();
    }
    text.chars().filter(|c| !is_invisible(*c)).collect()
}

fn is_invisible(c: char) -> bool {
    matches!(u32::from(c),
        0x00AD | 0x200B | 0x200D..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x2069 | 0xFE00..=0xFE0F | 0xFEFF)
}

pub fn decode(text: &str) -> String {
    strip_invisible(&html_escape::decode_html_entities(text))
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let n = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(n.len())
        .position(|w| w.eq_ignore_ascii_case(n))
}

fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    let mut previous = ' ';
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            // A quote only opens a string when it starts an attribute value.
            None if (c == '"' || c == '\'') && previous == '=' => quote = Some(c),
            None if c == '>' => return Some(i),
            None => {}
        }
        if !c.is_whitespace() {
            previous = c;
        }
    }
    None
}

pub fn tokenize(html: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = html;
    let mut text_start = 0;
    let mut pos = 0;
    while let Some(found) = rest.find('<') {
        let at = pos + found;
        let tail = &html[at..];
        let next = tail[1..].chars().next();
        if tail.starts_with("<!--") {
            if at > text_start {
                out.push(Token::Text(&html[text_start..at]));
            }
            pos = tail.find("-->").map_or(html.len(), |e| at + e + 3);
            text_start = pos;
        } else if next.is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            let Some(end) = tag_end(tail) else { break };
            if at > text_start {
                out.push(Token::Text(&html[text_start..at]));
            }
            let raw = &tail[..=end];
            let inner = &tail[1..end];
            let closing = inner.starts_with('/');
            let inner = inner.trim_start_matches('/');
            let split = inner
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(inner.len());
            let name = inner[..split].to_ascii_lowercase();
            pos = at + end + 1;
            if !closing && matches!(name.as_str(), "script" | "style") {
                let close = format!("</{name}");
                pos = find_ci(&html[pos..], &close).map_or(html.len(), |e| {
                    let after = pos + e;
                    html[after..].find('>').map_or(html.len(), |g| after + g + 1)
                });
            } else {
                out.push(Token::Tag(
                    Tag {
                        name,
                        closing,
                        attrs: &inner[split..],
                    },
                    raw,
                ));
            }
            text_start = pos;
        } else {
            pos = at + 1;
        }
        rest = &html[pos..];
    }
    if text_start < html.len() {
        out.push(Token::Text(&html[text_start..]));
    }
    out
}

/// Split a text run on Anki's `[sound:file]` markers.
fn split_sounds(text: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[sound:") {
        let after = &rest[start + 7..];
        let Some(end) = after.find(']') else { break };
        out.push((false, &rest[..start]));
        out.push((true, &after[..end]));
        rest = &after[end + 1..];
    }
    out.push((false, rest));
    out
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
}

impl Builder {
    fn push(&mut self, text: &str, style: Style) {
        // Collapse whitespace the way a browser would.
        let mut clean = String::with_capacity(text.len());
        let mut at_space = self
            .spans
            .last()
            .is_none_or(|s| s.text.ends_with([' ', '\n']));
        for c in text.chars() {
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                if !at_space {
                    clean.push(' ');
                }
                at_space = true;
            } else {
                clean.push(if c == '\u{a0}' { ' ' } else { c });
                at_space = false;
            }
        }
        if !clean.is_empty() {
            self.raw(clean, style);
        }
    }
    fn raw(&mut self, text: String, style: Style) {
        match self.spans.last_mut() {
            Some(last) if last.style == style => last.text.push_str(&text),
            _ => self.spans.push(Span { text, style }),
        }
    }
    fn newline(&mut self) {
        self.raw("\n".into(), Style::default());
    }
    fn soft_break(&mut self) {
        if self.spans.last().is_some_and(|s| !s.text.ends_with('\n')) {
            self.newline();
        }
    }
    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        while let Some(first) = spans.first_mut() {
            first.text = first.text.trim_start().to_owned();
            if first.text.is_empty() {
                spans.remove(0);
            } else {
                break;
            }
        }
        while let Some(last) = spans.last_mut() {
            last.text = last.text.trim_end().to_owned();
            if last.text.is_empty() {
                spans.pop();
            } else {
                break;
            }
        }
        if !spans.is_empty() {
            self.blocks.push(Block::Text(spans));
        }
    }
    fn media(&mut self, block: Block) {
        self.flush();
        self.blocks.push(block);
    }
}

pub fn to_blocks(html: &str) -> Vec<Block> {
    let html = &*super::reveal::rewrite(html);
    let mut b = Builder::default();
    // Blocks collected before each open `<funki-reveal>`, with its label.
    let mut reveals: Vec<(Vec<Block>, String)> = Vec::new();
    let mut open: Vec<(String, Style)> = Vec::new();
    let mut style = Style::default();
    let mut pre = 0usize;
    for token in tokenize(html) {
        match token {
            Token::Text(text) => {
                for (is_sound, part) in split_sounds(text) {
                    if is_sound {
                        b.media(Block::Audio(decode(part)));
                    } else if pre > 0 {
                        b.raw(decode(part), style);
                    } else {
                        let decoded = decode(part);
                        let shown = if decoded.contains(['\\', '[']) { replace_math(&decoded) } else { decoded };
                        b.push(&shown, style);
                    }
                }
            }
            Token::Tag(tag, _) => {
                let name = tag.name.as_str();
                match name {
                    "br" => b.newline(),
                    "hr" => b.media(Block::Rule),
                    "funki-reveal" if !tag.closing => {
                        b.flush();
                        reveals.push((std::mem::take(&mut b.blocks), tag.attr("label").unwrap_or_default()));
                    }
                    "funki-reveal" => {
                        b.flush();
                        if let Some((outer, label)) = reveals.pop() {
                            let body = std::mem::replace(&mut b.blocks, outer);
                            if !body.is_empty() {
                                b.blocks.push(Block::Reveal { label, body });
                            }
                        }
                    }
                    "img" if !tag.closing => {
                        if let Some(src) = tag.attr("src").filter(|s| !s.is_empty()) {
                            match tag.attr("data-funki-io").and_then(|a| parse_occlusion_attr(&a)) {
                                Some((active, reveal, shapes)) => b.media(Block::Occluded { src, shapes, active, reveal }),
                                None => b.media(Block::Image(src)),
                            }
                        }
                    }
                    "div" | "p" | "ul" | "ol" | "tr" | "table" | "blockquote" | "h1" | "h2"
                    | "h3" | "h4" | "h5" | "h6" | "pre" | "li" => {
                        b.soft_break();
                        if name == "li" && !tag.closing {
                            b.raw("•  ".into(), style);
                        }
                        if name == "pre" {
                            pre = if tag.closing { pre.saturating_sub(1) } else { pre + 1 };
                        }
                    }
                    "td" | "th" if tag.closing => b.raw("    ".into(), style),
                    "rt" => b.push(if tag.closing { ")" } else { " (" }, style),
                    _ => {}
                }
                if tag.closing {
                    if let Some(i) = open.iter().rposition(|(n, _)| n == name) {
                        style = open[i].1;
                        open.truncate(i);
                    }
                    continue;
                }
                let previous = style;
                let class = tag.attr("class").unwrap_or_default();
                match name {
                    "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "th" => style.bold = true,
                    "i" | "em" => style.italic = true,
                    "u" | "ins" => style.underline = true,
                    "s" | "strike" | "del" => style.strike = true,
                    "code" | "pre" | "kbd" | "tt" => style.code = true,
                    "small" | "sub" | "sup" | "rt" => style.small = true,
                    _ => {}
                }
                if class.split_whitespace().any(|c| c == "cloze") {
                    style.cloze = true;
                    style.bold = true;
                }
                if matches!(
                    name,
                    "b" | "strong" | "i" | "em" | "u" | "ins" | "s" | "strike" | "del" | "code"
                        | "pre" | "kbd" | "tt" | "small" | "sub" | "sup" | "rt" | "span" | "h1"
                        | "h2" | "h3" | "h4" | "th" | "font"
                ) {
                    open.push((name.to_owned(), previous));
                }
            }
        }
    }
    b.flush();
    // A reveal that was never closed still shows what it holds.
    while let Some((mut outer, label)) = reveals.pop() {
        let body = std::mem::replace(&mut b.blocks, Vec::new());
        if !body.is_empty() {
            outer.push(Block::Reveal { label, body });
        }
        b.blocks = outer;
    }
    b.blocks
}

/// One line of searchable text without markup or media.
/// `active|reveal|shape;shape…` where a shape is `r,group,hide,l,t,w,h`,
/// `e,group,hide,l,t,rx,ry` or `p,group,hide,x,y,x,y,…`.
pub fn occlusion_attr(active: u32, reveal: bool, shapes: &[Shape]) -> String {
    let list: Vec<String> = shapes
        .iter()
        .map(|s| {
            let head = |k: &str| format!("{k},{},{}", s.group, u8::from(s.hide_always));
            match &s.kind {
                ShapeKind::Rect { left, top, width, height } => format!("{},{left},{top},{width},{height}", head("r")),
                ShapeKind::Ellipse { left, top, rx, ry } => format!("{},{left},{top},{rx},{ry}", head("e")),
                ShapeKind::Polygon(points) => {
                    let pts: Vec<String> = points.iter().map(|(x, y)| format!("{x},{y}")).collect();
                    format!("{},{}", head("p"), pts.join(","))
                }
            }
        })
        .collect();
    format!("{active}|{}|{}", u8::from(reveal), list.join(";"))
}

fn parse_occlusion_attr(text: &str) -> Option<(u32, bool, Vec<Shape>)> {
    let mut parts = text.splitn(3, '|');
    let active = parts.next()?.parse().ok()?;
    let reveal = parts.next()? == "1";
    let mut shapes = Vec::new();
    for item in parts.next()?.split(';').filter(|i| !i.is_empty()) {
        let f: Vec<&str> = item.split(',').collect();
        let num = |i: usize| f.get(i).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
        let kind = match *f.first()? {
            "r" => ShapeKind::Rect { left: num(3)?, top: num(4)?, width: num(5)?, height: num(6)? },
            "e" => ShapeKind::Ellipse { left: num(3)?, top: num(4)?, rx: num(5)?, ry: num(6)? },
            "p" => {
                let nums: Vec<f32> = (3..f.len()).filter_map(num).collect();
                ShapeKind::Polygon(nums.chunks_exact(2).map(|c| (c[0], c[1])).collect())
            }
            _ => continue,
        };
        shapes.push(Shape { kind, group: f.get(1)?.parse().ok()?, hide_always: f.get(2) == Some(&"1") });
        if shapes.len() >= 2000 {
            break;
        }
    }
    Some((active, reveal, shapes))
}

/// Reads the masks out of an Anki "Occlusion" field:
/// `{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.4:oi=1}}`.
/// Text labels are skipped; malformed shapes are ignored rather than fatal.
pub fn parse_anki_occlusion(field: &str) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let mut rest = field;
    while let Some(start) = rest.find("{{c") {
        let after = &rest[start + 3..];
        let Some(end) = after.find("}}") else { break };
        let body = &after[..end];
        rest = &after[end + 2..];
        let Some((number, spec)) = body.split_once("::") else { continue };
        let Ok(group) = number.trim().parse::<u32>() else { continue };
        let Some(spec) = spec.strip_prefix("image-occlusion:") else { continue };
        let mut parts = spec.split(':');
        let kind = parts.next().unwrap_or("");
        let props: Vec<(&str, &str)> = parts.filter_map(|p| p.split_once('=')).collect();
        let get = |name: &str| props.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
        let num = |name: &str| get(name).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite());
        let kind = match kind {
            "rect" => match (num("left"), num("top"), num("width"), num("height")) {
                (Some(left), Some(top), Some(width), Some(height)) => ShapeKind::Rect { left, top, width, height },
                _ => continue,
            },
            "ellipse" => match (num("left"), num("top"), num("rx"), num("ry")) {
                (Some(left), Some(top), Some(rx), Some(ry)) => ShapeKind::Ellipse { left, top, rx, ry },
                _ => continue,
            },
            "polygon" => {
                let points: Vec<(f32, f32)> = get("points")
                    .unwrap_or("")
                    .split_whitespace()
                    .filter_map(|p| {
                        let (x, y) = p.split_once(',')?;
                        let (x, y) = (x.parse::<f32>().ok()?, y.parse::<f32>().ok()?);
                        (x.is_finite() && y.is_finite()).then_some((x, y))
                    })
                    .collect();
                if points.len() < 3 {
                    continue;
                }
                ShapeKind::Polygon(points)
            }
            _ => continue,
        };
        shapes.push(Shape { kind, group, hide_always: get("oi") == Some("1") });
        if shapes.len() >= 2000 {
            break;
        }
    }
    shapes
}

/// The `<img>` Funki stores for one face of an occlusion card.
pub fn occlusion_html(src: &str, active: u32, reveal: bool, shapes: &[Shape]) -> String {
    format!(
        "<img src=\"{}\" data-funki-io=\"{}\">",
        escape(src),
        occlusion_attr(active, reveal, shapes)
    )
}

/// A readable approximation of LaTeX/MathJax: Greek letters, fractions, roots,
/// super- and subscripts. Funki doesn't typeset maths, but the text stays legible.
pub fn tex_to_text(tex: &str) -> String {
    const WORDS: &[(&str, &str)] = &[
        ("\\alpha", "α"), ("\\beta", "β"), ("\\gamma", "γ"), ("\\delta", "δ"), ("\\epsilon", "ε"),
        ("\\theta", "θ"), ("\\lambda", "λ"), ("\\mu", "μ"), ("\\pi", "π"), ("\\rho", "ρ"),
        ("\\sigma", "σ"), ("\\tau", "τ"), ("\\phi", "φ"), ("\\omega", "ω"), ("\\Delta", "Δ"),
        ("\\Sigma", "Σ"), ("\\Omega", "Ω"), ("\\times", "×"), ("\\cdot", "·"), ("\\pm", "±"),
        ("\\leq", "≤"), ("\\geq", "≥"), ("\\neq", "≠"), ("\\approx", "≈"), ("\\infty", "∞"),
        ("\\rightarrow", "→"), ("\\to", "→"), ("\\sum", "Σ"), ("\\int", "∫"), ("\\partial", "∂"),
        ("\\left", ""), ("\\right", ""), ("\\,", " "), ("\\ ", " "), ("\\quad", "  "),
    ];
    let mut t = tex.to_owned();
    for (from, to) in WORDS {
        t = t.replace(from, to);
    }
    let sup = |c: char| match c {
        '0' => '⁰', '1' => '¹', '2' => '²', '3' => '³', '4' => '⁴', '5' => '⁵', '6' => '⁶', '7' => '⁷',
        '8' => '⁸', '9' => '⁹', '+' => '⁺', '-' => '⁻', 'n' => 'ⁿ', _ => c,
    };
    let sub = |c: char| match c {
        '0' => '₀', '1' => '₁', '2' => '₂', '3' => '₃', '4' => '₄', '5' => '₅', '6' => '₆', '7' => '₇',
        '8' => '₈', '9' => '₉', '+' => '₊', '-' => '₋', _ => c,
    };
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    // Reads `{...}` or a single character starting at `i`.
    let group = |i: &mut usize| -> String {
        if chars.get(*i) == Some(&'{') {
            let mut depth = 0;
            let start = *i + 1;
            while *i < chars.len() {
                match chars[*i] {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                *i += 1;
            }
            let inner: String = chars[start..(*i).min(chars.len())].iter().collect();
            *i += 1;
            inner
        } else if let Some(c) = chars.get(*i) {
            *i += 1;
            c.to_string()
        } else {
            String::new()
        }
    };
    while i < chars.len() {
        let rest: String = chars[i..chars.len().min(i + 6)].iter().collect();
        if rest.starts_with("\\frac") {
            i += 5;
            let a = group(&mut i);
            let b = group(&mut i);
            out.push_str(&format!("({})/({})", tex_to_text(&a), tex_to_text(&b)));
        } else if rest.starts_with("\\sqrt") {
            i += 5;
            let a = group(&mut i);
            out.push_str(&format!("√({})", tex_to_text(&a)));
        } else if chars[i] == '^' || chars[i] == '_' {
            let up = chars[i] == '^';
            i += 1;
            let g = tex_to_text(&group(&mut i));
            if g.chars().count() == 1 || g.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '+') {
                out.extend(g.chars().map(|c| if up { sup(c) } else { sub(c) }));
            } else {
                out.push_str(&format!("{}({g})", if up { "^" } else { "_" }));
            }
        } else if chars[i] == '{' || chars[i] == '}' {
            i += 1;
        } else if chars[i] == '\\' {
            i += 1; // an unknown command: keep its name
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Replace Anki's math delimiters with readable text.
fn replace_math(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'outer: while !rest.is_empty() {
        for (open, close) in [("\\(", "\\)"), ("\\[", "\\]"), ("[$$]", "[/$$]"), ("[$]", "[/$]")] {
            if let Some(after) = rest.strip_prefix(open) {
                if let Some(end) = after.find(close) {
                    out.push_str(&tex_to_text(&after[..end]));
                    rest = &after[end + close.len()..];
                    continue 'outer;
                }
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

pub fn plain_text(html: &str) -> String {
    fn gather(blocks: Vec<Block>, out: &mut String) {
        for block in blocks {
            match block {
                Block::Text(spans) => {
                    for s in spans {
                        out.push_str(&s.text);
                    }
                    out.push(' ');
                }
                Block::Reveal { body, .. } => gather(body, out),
                _ => {}
            }
        }
    }
    let mut out = String::new();
    gather(to_blocks(html), &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text that was UTF-8 but got read as Windows-1252/Latin-1 somewhere ("café" shown as "cafÃ©")
/// turned back into what it was. `None` when the text does not look like that.
pub fn repair_mojibake(text: &str) -> Option<String> {
    // Typical lead characters of two- and three-byte UTF-8 sequences read as Latin-1.
    if !text.chars().any(|c| matches!(c, '\u{c2}'..='\u{f4}')) {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len());
    for c in text.chars() {
        bytes.push(match c as u32 {
            0..=0x7f | 0xa0..=0xff => c as u32 as u8,
            _ => cp1252_byte(c)?,
        });
    }
    // Only accept it when every mis-read sequence became real text.
    let fixed = String::from_utf8(bytes).ok()?;
    let had_marks = text.chars().filter(|c| !c.is_ascii()).count();
    let now_marks = fixed.chars().filter(|c| !c.is_ascii()).count();
    (now_marks > 0 && now_marks < had_marks).then_some(fixed)
}

/// The byte Windows-1252 uses for a character in its 0x80–0x9F block.
fn cp1252_byte(c: char) -> Option<u8> {
    Some(match c {
        '\u{20ac}' => 0x80,
        '\u{201a}' => 0x82,
        '\u{192}' => 0x83,
        '\u{201e}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{2c6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{160}' => 0x8a,
        '\u{2039}' => 0x8b,
        '\u{152}' => 0x8c,
        '\u{17d}' => 0x8e,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201c}' => 0x93,
        '\u{201d}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{2dc}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{161}' => 0x9a,
        '\u{203a}' => 0x9b,
        '\u{153}' => 0x9c,
        '\u{17e}' => 0x9e,
        '\u{178}' => 0x9f,
        _ => return None,
    })
}

/// Characters no font can show properly: private-use code points (a legacy
/// symbol font's letters, such as old phonetic fonts) and the replacement
/// character left by an earlier failed conversion.
pub fn has_undisplayable(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{fffd}'))
}

/// The words and media of some HTML in reading order, ignoring layout. Two
/// pieces of HTML with the same signature show the same thing.
pub fn signature(html: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for block in to_blocks(html) {
        match block {
            Block::Text(spans) => {
                for span in spans {
                    out.extend(span.text.split_whitespace().map(str::to_owned));
                }
            }
            Block::Image(n) => out.push(format!("\u{1}img:{n}")),
            Block::Audio(n) => out.push(format!("\u{2}snd:{n}")),
            // Masks make front and back differ on purpose.
            Block::Occluded { .. } | Block::Reveal { .. } => return None,
            Block::Rule => {}
        }
    }
    Some(out)
}

/// Some decks repeat the front at the top of the back (a dictionary template,
/// a `{{Front}}` in the back template). The back as the learner should see it:
/// without that repeat. Returns `back` unchanged when it does not start with
/// the front, or when nothing but the front would be left.
pub fn without_front_echo<'a>(front: &str, back: &'a str) -> &'a str {
    const MAX_TOKENS: usize = 400;
    let Some(want) = signature(front).filter(|s| !s.is_empty()) else { return back };
    let tokens = tokenize(back);
    if tokens.len() > MAX_TOKENS {
        return back;
    }
    let base = back.as_ptr() as usize;
    // Places where a piece of content ends: after each tag or text run, and after each sound marker.
    let mut ends = Vec::new();
    for token in &tokens {
        let (raw, is_text) = match token {
            Token::Text(t) => (*t, true),
            Token::Tag(_, raw) => (*raw, false),
        };
        let start = raw.as_ptr() as usize - base;
        if is_text {
            let mut from = 0;
            while let Some(at) = raw[from..].find("[sound:") {
                match raw[from + at..].find(']') {
                    Some(close) => {
                        from += at + close + 1;
                        ends.push(start + from);
                    }
                    None => break,
                }
            }
        }
        ends.push(start + raw.len());
    }
    let mut cut = None;
    for end in ends {
        let Some(have) = signature(&back[..end]) else { return back };
        if have.len() > want.len() {
            break;
        }
        if have == want {
            cut = Some(end);
            break;
        }
    }
    let Some(end) = cut else { return back };
    // Drop the line breaks, rule and closing tags that followed the repeated front.
    let mut rest = &back[end..];
    for token in tokenize(rest) {
        let raw = match &token {
            Token::Text(t) if is_blank(t) => *t,
            Token::Tag(tag, raw) if tag.closing || matches!(tag.name.as_str(), "br" | "hr") => *raw,
            _ => break,
        };
        rest = &rest[raw.len()..];
    }
    let rest = rest.trim_start();
    if is_blank(rest) { back } else { rest }
}

/// Short label for lists: text, or a description of the media.
pub fn preview(html: &str) -> String {
    let text = plain_text(html);
    if !text.is_empty() {
        return text.chars().take(160).collect();
    }
    match to_blocks(html).first() {
        Some(Block::Image(n) | Block::Occluded { src: n, .. }) => format!("[image] {n}"),
        Some(Block::Audio(n)) => format!("[audio] {n}"),
        _ => String::new(),
    }
}

pub fn is_blank(html: &str) -> bool {
    to_blocks(html).iter().all(|b| *b == Block::Rule)
}

pub fn media_refs(html: &str) -> Vec<String> {
    fn gather(blocks: Vec<Block>, out: &mut Vec<String>) {
        for b in blocks {
            match b {
                Block::Image(n) | Block::Audio(n) | Block::Occluded { src: n, .. } if !is_remote(&n) => out.push(n),
                Block::Reveal { body, .. } => gather(body, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    gather(to_blocks(html), &mut out);
    out
}

pub fn is_remote(src: &str) -> bool {
    let s = src.to_ascii_lowercase();
    s.starts_with("http:") || s.starts_with("https:") || s.starts_with("data:") || s.starts_with("//")
}

pub(crate) fn attr_escape(s: &str) -> String {
    escape(s).replace('"', "&quot;")
}

/// Point image and sound references at new file names.
pub fn rewrite_media(html: &str, rename: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    let base = html.as_ptr() as usize;
    for token in tokenize(html) {
        let (raw, replacement) = match token {
            Token::Tag(tag, raw) if tag.name == "img" => {
                let new = tag.attr("src").and_then(|src| rename(&src));
                let io = tag.attr("data-funki-io").map(|a| format!(" data-funki-io=\"{}\"", attr_escape(&a))).unwrap_or_default();
                (raw, new.map(|n| format!("<img src=\"{}\"{io}>", attr_escape(&n))))
            }
            Token::Text(text) if text.contains("[sound:") => {
                let mut changed = String::new();
                for (is_sound, part) in split_sounds(text) {
                    if is_sound {
                        let new = rename(&decode(part)).unwrap_or_else(|| part.to_owned());
                        changed.push_str(&format!("[sound:{new}]"));
                    } else {
                        changed.push_str(part);
                    }
                }
                (text, Some(changed))
            }
            _ => continue,
        };
        if let Some(new) = replacement {
            let at = raw.as_ptr() as usize - base;
            out.push_str(&html[last..at]);
            out.push_str(&new);
            last = at + raw.len();
        }
    }
    out.push_str(&html[last..]);
    out
}

/// A picture or recording attached to one side of a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub sound: bool,
}

/// One side of a card as the editor shows it: clean text plus attachments,
/// never markup or `[sound:…]` codes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plain {
    pub text: String,
    pub attachments: Vec<Attachment>,
    /// Image-occlusion masks can't be edited as text; such a side stays as it is.
    pub locked: bool,
}

/// The editable form of card HTML (formatting such as bold is dropped).
pub fn to_plain(html: &str) -> Plain {
    let mut plain = Plain::default();
    let mut parts: Vec<String> = Vec::new();
    for block in to_blocks(html) {
        match block {
            Block::Text(spans) => parts.push(spans.iter().map(|s| s.text.as_str()).collect()),
            Block::Image(name) => plain.attachments.push(Attachment { name, sound: false }),
            Block::Audio(name) => plain.attachments.push(Attachment { name, sound: true }),
            Block::Occluded { .. } | Block::Reveal { .. } => plain.locked = true,
            Block::Rule => {}
        }
    }
    plain.text = parts.join("\n");
    plain
}

/// The card HTML for text and attachments typed in the editor.
pub fn from_plain(text: &str, attachments: &[Attachment]) -> String {
    let mut out = escape(text.replace("\r\n", "\n").trim_matches(['\n', ' '])).replace('\n', "<br>");
    for a in attachments {
        if !out.is_empty() {
            out.push_str("<br>");
        }
        if a.sound {
            out.push_str(&format!("[sound:{}]", a.name));
        } else {
            out.push_str(&format!("<img src=\"{}\">", attr_escape(&a.name)));
        }
    }
    out
}

/// Turn what the user typed into card HTML. `[image:name]` embeds a picture and
/// `[sound:name]` a recording.
pub fn from_editor(text: &str) -> String {
    let escaped = escape(&text.replace("\r\n", "\n"));
    let mut out = String::new();
    let mut rest = escaped.as_str();
    while let Some(start) = rest.find("[image:") {
        let after = &rest[start + 7..];
        let Some(end) = after.find(']') else { break };
        out.push_str(&rest[..start]);
        let name = decode(&after[..end]);
        out.push_str(&format!("<img src=\"{}\">", attr_escape(&name)));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out.replace('\n', "<br>")
}

#[cfg(test)]
/// The inverse of [`from_editor`], or `None` when the HTML is too rich to edit
/// as plain text without losing formatting.
pub fn to_editor(html: &str) -> Option<String> {
    let normal = html
        .replace("<br />", "<br>")
        .replace("<br/>", "<br>")
        .replace("&nbsp;", " ");
    let mut text = String::new();
    for token in tokenize(&normal) {
        match token {
            Token::Text(t) => text.push_str(&decode(t)),
            Token::Tag(tag, _) if tag.name == "br" => text.push('\n'),
            Token::Tag(tag, _) if tag.name == "img" => {
                text.push_str(&format!("[image:{}]", tag.attr("src")?));
            }
            Token::Tag(..) => return None,
        }
    }
    // Accept only if saving it again would reproduce the same card.
    (to_blocks(&from_editor(&text)) == to_blocks(&normal)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_scripts_and_decodes_entities() {
        let h = "<style>.a{}</style>caf&eacute; &amp; <script>alert(1)</script><b>tea</b>";
        assert_eq!(plain_text(h), "café & tea");
    }

    #[test]
    fn media_blocks_and_rewrite() {
        let h = "a<img class=x src='cat one.png'>[sound:me.mp3]";
        assert_eq!(media_refs(h), ["cat one.png", "me.mp3"]);
        let out = rewrite_media(h, &|n| Some(format!("new-{n}")));
        assert_eq!(media_refs(&out), ["new-cat one.png", "new-me.mp3"]);
    }

    #[test]
    fn editor_round_trip() {
        let typed = "2 < 3 & \"ok\"\nline two [image:a.png]";
        assert_eq!(to_editor(&from_editor(typed)).as_deref(), Some(typed));
        assert_eq!(to_editor("<b>rich</b>"), None);
    }

    #[test]
    fn occlusion_round_trips_and_survives_rename() {
        let shapes = vec![
            Shape { kind: ShapeKind::Rect { left: 0.1, top: 0.2, width: 0.3, height: 0.4 }, group: 1, hide_always: true },
            Shape { kind: ShapeKind::Polygon(vec![(0.1, 0.1), (0.5, 0.1), (0.3, 0.6)]), group: 2, hide_always: false },
        ];
        let html = format!("<img src=\"a b.png\" data-funki-io=\"{}\">", occlusion_attr(2, true, &shapes));
        assert_eq!(to_blocks(&html), vec![Block::Occluded { src: "a b.png".into(), shapes: shapes.clone(), active: 2, reveal: true }]);
        let renamed = rewrite_media(&html, &|n| Some(format!("x-{n}")));
        assert_eq!(media_refs(&renamed), ["x-a b.png"]);
        assert!(matches!(to_blocks(&renamed)[0], Block::Occluded { .. }));
        assert!(matches!(to_blocks("<img src=a.png data-funki-io=\"bad\">")[0], Block::Image(_)));
    }

    #[test]
    fn invisible_characters_are_removed() {
        assert_eq!(plain_text("a\u{200b}b\u{200e}c\u{feff}\u{00ad}d\u{fe0f}"), "abcd");
        assert_eq!(plain_text("می\u{200c}خواهم"), "می\u{200c}خواهم");
    }

    #[test]
    fn maths_is_readable() {
        assert_eq!(plain_text("\\(x^2 + y_1\\)"), "x² + y₁");
        assert_eq!(plain_text("[$]\\frac{a}{b} \\times \\pi[/$]"), "(a)/(b) × π");
        assert_eq!(plain_text("\\[\\sqrt{2}\\]"), "√(2)");
        assert_eq!(plain_text("cost [5] \\ and (x"), "cost [5] \\ and (x");
    }

    #[test]
    fn hostile_input_does_not_panic() {
        for h in ["<", "<<<>>>", "<img src=", "<a href=\"", "[sound:", "<!--", "<script>x", "é<é>é", "</", "<br", "<img =x>"] {
            let _ = (to_blocks(h), to_editor(h), rewrite_media(h, &|_| None));
        }
    }

    #[test]
    fn anki_occlusion_field_is_parsed() {
        let f = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.4:oi=1}}\
                 {{c2::image-occlusion:ellipse:left=.5:top=.5:rx=.1:ry=.2}}\
                 {{c3::image-occlusion:polygon:points=0.1,0.1 0.2,0.1 0.2,0.3:oi=1}}\
                 {{c4::image-occlusion:text:text=hi:left=1:top=1}}\
                 {{c5::image-occlusion:rect:left=NaN:top=0:width=1:height=1}}";
        let shapes = parse_anki_occlusion(f);
        assert_eq!(shapes.len(), 3);
        assert!(shapes[0].hide_always && !shapes[1].hide_always);
        let html = occlusion_html("a b.png", 2, true, &shapes);
        match to_blocks(&html).as_slice() {
            [Block::Occluded { src, shapes: s, active: 2, reveal: true }] => {
                assert_eq!(src, "a b.png");
                assert_eq!(s.len(), 3);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn plain_editing_round_trip() {
        let html = "<div>Hello <b>world</b></div><img src=\"a b.png\">[sound:x.mp3]";
        let plain = to_plain(html);
        assert_eq!(plain.text, "Hello world");
        assert_eq!(plain.attachments.len(), 2);
        assert!(!plain.locked);
        let rebuilt = from_plain(&plain.text, &plain.attachments);
        assert_eq!(to_plain(&rebuilt), plain);
        assert_eq!(from_plain("a < b\nc", &[]), "a &lt; b<br>c");
        assert_eq!(from_plain("", &[Attachment { name: "p.png".into(), sound: false }]), "<img src=\"p.png\">");
        assert!(to_plain(&occlusion_html("m.png", 1, false, &[])).locked);
    }

    #[test]
    fn apostrophe_in_unquoted_text_does_not_swallow() {
        assert_eq!(plain_text("<i data-x=a'b>hi</i> there"), "hi there");
    }

    #[test]
    fn front_echo_is_dropped_from_the_back() {
        let strip = |f: &str, b: &str| without_front_echo(f, b).to_owned();
        assert_eq!(strip("abrogate", "abrogate<br>to repeal"), "to repeal");
        assert_eq!(strip("abrogate", "<b>abrogate</b><hr>to repeal"), "to repeal");
        assert_eq!(strip("a <i>b</i>", "a <i>b</i><div>meaning</div>"), "<div>meaning</div>");
        // Only a whole repeat counts, never a shared beginning.
        assert_eq!(strip("run", "run away"), "run away");
        assert_eq!(strip("run", "running"), "running");
        // Nothing left over, or nothing to compare: untouched.
        assert_eq!(strip("same", "same"), "same");
        assert_eq!(strip("", "text"), "text");
        assert_eq!(strip("x", "y<br>x"), "y<br>x");
        // Pictures and sounds count as content.
        assert_eq!(strip("<img src=a.png>", "<img src=a.png><br>cat"), "cat");
        assert_eq!(strip("[sound:a.mp3]", "[sound:a.mp3] word"), "word");
        // Masked pictures differ on purpose.
        let shapes = vec![Shape { kind: ShapeKind::Rect { left: 0.1, top: 0.2, width: 0.3, height: 0.4 }, group: 1, hide_always: false }];
        let masked = format!("<img src=\"a.png\" data-funki-io=\"{}\">", occlusion_attr(1, false, &shapes));
        let revealed = format!("<img src=\"a.png\" data-funki-io=\"{}\"><br>extra", occlusion_attr(1, true, &shapes));
        assert_eq!(strip(&masked, &revealed), revealed);
    }

    #[test]
    fn mojibake_is_repaired_only_when_it_is_certain() {
        assert_eq!(repair_mojibake("cafÃ©").as_deref(), Some("café"));
        assert_eq!(repair_mojibake("â€™s").as_deref(), Some("’s"));
        assert_eq!(repair_mojibake("Ã¼ber ErklÃ¤rung").as_deref(), Some("über Erklärung"));
        assert_eq!(repair_mojibake("Ä°stanbul").as_deref(), Some("İstanbul"));
        assert_eq!(repair_mojibake("Â©").as_deref(), Some("©"));
        // Real accented text is left alone.
        for fine in ["café", "über", "Ã", "Ão", "ñandú", "plain", "日本語", "naïve Ã la carte"] {
            assert_eq!(repair_mojibake(fine), None, "{fine}");
        }
        assert!(has_undisplayable("a\u{e001}b") && has_undisplayable("x\u{fffd}") && !has_undisplayable("æbrəʊgeit"));
    }
}
