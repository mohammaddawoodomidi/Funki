//! Conversion between Anki-style HTML and Funki's plain-text card format, plus helpers for the
//! inline media tokens `[img:file]` / `[sound:file]` (see `model.rs`).
//! Hand-written (no regex / html crates) so imports of huge decks stay fast and dependency-free.

// ------------------------------------------------------------------------------------------
// HTML -> text
// ------------------------------------------------------------------------------------------

pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let mut i = 0usize;

    while i < html.len() {
        let Some(rel) = html[i..].find('<') else {
            push_text(&mut out, &html[i..]);
            break;
        };
        let lt = i + rel;
        push_text(&mut out, &html[i..lt]);

        // A '<' only starts a tag if followed by a letter, '/', '!' or '?'  ("a < b" stays text).
        let looks_like_tag = match bytes.get(lt + 1) {
            Some(&b) => b == b'/' || b == b'!' || b == b'?' || b.is_ascii_alphabetic(),
            None => false,
        };
        if !looks_like_tag {
            out.push('<');
            i = lt + 1;
            continue;
        }
        if html[lt..].starts_with("<!--") {
            i = match html[lt + 4..].find("-->") {
                Some(e) => lt + 4 + e + 3,
                None => html.len(),
            };
            continue;
        }
        let Some(gt) = find_tag_end(html, lt) else {
            push_text(&mut out, &html[lt..]); // unterminated tag: show it as text
            break;
        };
        let inner = &html[lt + 1..gt];
        i = gt + 1;
        let closing = inner.starts_with('/');
        let name = tag_name(inner);

        match name.as_str() {
            "br" => out.push('\n'),
            "p" | "div" | "tr" | "ul" | "ol" | "table" | "blockquote" | "hr" | "section" | "article"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => block_break(&mut out),
            "li" => {
                block_break(&mut out);
                if !closing {
                    out.push_str("• ");
                }
            }
            "td" | "th" if !closing && !out.is_empty() && !out.ends_with('\n') => out.push(' '),
            "img" if !closing => {
                if let Some(src) = attr_value(inner, "src") {
                    let src = src.trim();
                    let lower = src.to_ascii_lowercase();
                    let remote = lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("data:");
                    if !src.is_empty() && !remote {
                        out.push_str("[img:");
                        out.push_str(src);
                        out.push(']');
                    }
                }
            }
            "sup" | "sub" if !closing && !inner.trim_end().ends_with('/') => {
                let rest_lower = html[i..].to_ascii_lowercase();
                if let Some(p) = rest_lower.find(&format!("</{name}")) {
                    let inner_text = html_to_text(&html[i..i + p]);
                    out.push_str(&script_text(&inner_text, name == "sup"));
                    i = match html[i + p..].find('>') {
                        Some(g) => i + p + g + 1,
                        None => html.len(),
                    };
                }
            }
            "script" | "style" if !closing && !inner.trim_end().ends_with('/') => {
                let rest_lower = html[i..].to_ascii_lowercase();
                i = match rest_lower.find(&format!("</{name}")) {
                    Some(p) => match html[i + p..].find('>') {
                        Some(g) => i + p + g + 1,
                        None => html.len(),
                    },
                    None => html.len(),
                };
            }
            _ => {}
        }
    }
    normalize(&out)
}

/// Superscript / subscript text. Only characters that every font has (¹ ² ³) become real
/// superscripts; everything else uses a plain notation (`x^4`, `H_2O`) so nothing shows as a box.
fn script_text(t: &str, sup: bool) -> String {
    if t.is_empty() {
        return String::new();
    }
    if sup {
        let mapped: Option<String> = t.chars().map(|c| match c { '1' => Some('¹'), '2' => Some('²'), '3' => Some('³'), _ => None }).collect();
        if let Some(m) = mapped {
            return m;
        }
        return if t.chars().count() == 1 { format!("^{t}") } else { format!("^({t})") };
    }
    if t.chars().count() == 1 { format!("_{t}") } else { format!("_({t})") }
}

fn tag_name(inner: &str) -> String {
    inner
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn block_break(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// Index of the `>` that ends the tag starting at `lt`, skipping `>` inside quoted attributes.
fn find_tag_end(html: &str, lt: usize) -> Option<usize> {
    let b = html.as_bytes();
    let mut quote: Option<u8> = None;
    let mut j = lt + 1;
    while j < b.len() {
        let c = b[j];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b'>' {
                    return Some(j);
                }
            }
        }
        j += 1;
    }
    None
}

/// Value of attribute `name` inside the text of one tag (case-insensitive name).
fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase(); // ASCII-only change: byte offsets stay valid for `tag`
    for (idx, _) in lower.match_indices(name) {
        let before_ok = idx > 0 && lower.as_bytes()[idx - 1].is_ascii_whitespace();
        if !before_ok {
            continue;
        }
        let after = tag[idx + name.len()..].trim_start();
        let Some(val) = after.strip_prefix('=') else { continue };
        let val = val.trim_start();
        return Some(match val.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let body = &val[1..];
                body[..body.find(q).unwrap_or(body.len())].to_string()
            }
            _ => val
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or("")
                .trim_end_matches('/')
                .to_string(),
        });
    }
    None
}

fn push_text(out: &mut String, s: &str) {
    for ch in decode_entities_deep(s).chars() {
        match ch {
            '\r' | '\n' | '\t' | '\u{a0}' | '\u{2002}' | '\u{2003}' | '\u{2009}' => out.push(' '),
            // invisible formatting characters that many fonts draw as empty boxes
            '\u{200b}' | '\u{ad}' | '\u{feff}' | '\u{fe0e}' | '\u{fe0f}' | '\u{200e}' | '\u{200f}' | '\u{fffc}' => {}
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

/// Anki/Windows exports sometimes store UTF-8 text that was decoded as Latin-1 / Windows-1252 and
/// shows up as `cafÃ©` or `â€™`. Re-decode such text. The fix is only applied when *every* character
/// maps back to a byte and the bytes form valid UTF-8, so correctly encoded text is never touched.
pub fn fix_mojibake(s: &str) -> String {
    if !s.chars().any(|c| matches!(c, 'Ã' | 'Â' | 'â' | 'Ð' | 'Ñ' | 'Å' | 'Ä')) {
        return s.to_string();
    }
    let bytes: Option<Vec<u8>> = s.chars().map(cp1252_byte).collect();
    match bytes.and_then(|b| String::from_utf8(b).ok()) {
        Some(fixed) if fixed != s && fixed.chars().count() < s.chars().count() => fixed,
        _ => s.to_string(),
    }
}

fn cp1252_byte(c: char) -> Option<u8> {
    let u = c as u32;
    if u <= 0xFF {
        return Some(u as u8);
    }
    Some(match c {
        '€' => 0x80, '‚' => 0x82, 'ƒ' => 0x83, '„' => 0x84, '…' => 0x85, '†' => 0x86, '‡' => 0x87, 'ˆ' => 0x88,
        '‰' => 0x89, 'Š' => 0x8A, '‹' => 0x8B, 'Œ' => 0x8C, 'Ž' => 0x8E, '‘' => 0x91, '’' => 0x92, '“' => 0x93,
        '”' => 0x94, '•' => 0x95, '–' => 0x96, '—' => 0x97, '˜' => 0x98, '™' => 0x99, 'š' => 0x9A, '›' => 0x9B,
        'œ' => 0x9C, 'ž' => 0x9E, 'Ÿ' => 0x9F,
        _ => return None,
    })
}

pub fn decode_entities(s: &str) -> String {
    decode_impl(s, true)
}

/// Decode once, then repeat for *double-encoded* text such as `&amp;nbsp;` (seen in some decks).
/// The structural entities (`&amp; &lt; &gt; &quot; &apos;`) are only decoded on the first pass, so a
/// deck that deliberately shows the text "&lt;" keeps showing it.
pub fn decode_entities_deep(s: &str) -> String {
    let mut cur = decode_impl(s, true);
    for _ in 0..2 {
        if !cur.contains('&') {
            break;
        }
        let next = decode_impl(&cur, false);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

fn decode_impl(s: &str, structural: bool) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        let semi = after.char_indices().take(32).find(|(_, c)| *c == ';').map(|(i, _)| i);
        match semi.and_then(|e| entity_char(&after[..e], structural).map(|ch| (ch, e))) {
            Some((ch, e)) => {
                out.push(ch);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

const LETTERS: &[(&str, char)] = &[
    ("agrave", 'à'), ("aacute", 'á'), ("acirc", 'â'), ("atilde", 'ã'), ("auml", 'ä'), ("aring", 'å'), ("aelig", 'æ'),
    ("ccedil", 'ç'), ("egrave", 'è'), ("eacute", 'é'), ("ecirc", 'ê'), ("euml", 'ë'), ("igrave", 'ì'), ("iacute", 'í'),
    ("icirc", 'î'), ("iuml", 'ï'), ("eth", 'ð'), ("ntilde", 'ñ'), ("ograve", 'ò'), ("oacute", 'ó'), ("ocirc", 'ô'),
    ("otilde", 'õ'), ("ouml", 'ö'), ("oslash", 'ø'), ("ugrave", 'ù'), ("uacute", 'ú'), ("ucirc", 'û'), ("uuml", 'ü'),
    ("yacute", 'ý'), ("thorn", 'þ'), ("yuml", 'ÿ'), ("scaron", 'š'), ("oelig", 'œ'), ("zcaron", 'ž'),
];

const SYMBOLS: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''),
    ("nbsp", '\u{a0}'), ("ensp", ' '), ("emsp", ' '), ("thinsp", ' '), ("zwnj", '\u{200c}'), ("zwj", '\u{200d}'),
    ("lrm", '\u{200e}'), ("rlm", '\u{200f}'), ("shy", '\u{ad}'),
    ("copy", '©'), ("reg", '®'), ("trade", '™'), ("hellip", '…'), ("ndash", '–'), ("mdash", '—'), ("laquo", '«'),
    ("raquo", '»'), ("lsquo", '‘'), ("rsquo", '’'), ("sbquo", '‚'), ("ldquo", '“'), ("rdquo", '”'), ("bdquo", '„'),
    ("lsaquo", '‹'), ("rsaquo", '›'), ("bull", '•'), ("middot", '·'), ("dagger", '†'), ("permil", '‰'),
    ("euro", '€'), ("pound", '£'), ("yen", '¥'), ("cent", '¢'), ("curren", '¤'), ("sect", '§'), ("para", '¶'),
    ("deg", '°'), ("plusmn", '±'), ("sup1", '¹'), ("sup2", '²'), ("sup3", '³'), ("frac12", '½'), ("frac14", '¼'),
    ("frac34", '¾'), ("micro", 'µ'), ("times", '×'), ("divide", '÷'), ("iexcl", '¡'), ("iquest", '¿'), ("szlig", 'ß'),
    ("not", '¬'), ("ordf", 'ª'), ("ordm", 'º'), ("brvbar", '¦'), ("uml", '¨'), ("acute", '´'), ("cedil", '¸'),
    ("rarr", '→'), ("larr", '←'), ("uarr", '↑'), ("darr", '↓'), ("harr", '↔'), ("rArr", '⇒'), ("lArr", '⇐'), ("hArr", '⇔'),
    ("infin", '∞'), ("ne", '≠'), ("le", '≤'), ("ge", '≥'), ("asymp", '≈'), ("equiv", '≡'), ("sum", '∑'), ("prod", '∏'),
    ("radic", '√'), ("int", '∫'), ("part", '∂'), ("nabla", '∇'), ("isin", '∈'), ("notin", '∉'), ("cap", '∩'), ("cup", '∪'),
    ("forall", '∀'), ("exist", '∃'), ("empty", '∅'), ("there4", '∴'), ("minus", '−'), ("lowast", '∗'), ("prop", '∝'),
    ("hearts", '♥'), ("spades", '♠'), ("clubs", '♣'), ("diams", '♦'), ("check", '✓'),
    ("alpha", 'α'), ("beta", 'β'), ("gamma", 'γ'), ("delta", 'δ'), ("epsilon", 'ε'), ("zeta", 'ζ'), ("eta", 'η'),
    ("theta", 'θ'), ("iota", 'ι'), ("kappa", 'κ'), ("lambda", 'λ'), ("mu", 'μ'), ("nu", 'ν'), ("xi", 'ξ'),
    ("omicron", 'ο'), ("pi", 'π'), ("rho", 'ρ'), ("sigma", 'σ'), ("tau", 'τ'), ("upsilon", 'υ'), ("phi", 'φ'),
    ("chi", 'χ'), ("psi", 'ψ'), ("omega", 'ω'),
    ("Alpha", 'Α'), ("Beta", 'Β'), ("Gamma", 'Γ'), ("Delta", 'Δ'), ("Theta", 'Θ'), ("Lambda", 'Λ'), ("Pi", 'Π'),
    ("Sigma", 'Σ'), ("Phi", 'Φ'), ("Psi", 'Ψ'), ("Omega", 'Ω'),
];

fn entity_char(name: &str, structural: bool) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse::<u32>().ok()?,
        };
        let c = char::from_u32(code).filter(|c| *c != '\0')?;
        if !structural && matches!(c, '&' | '<' | '>' | '"' | '\'') {
            return None;
        }
        return Some(c);
    }
    if !structural && matches!(name, "amp" | "lt" | "gt" | "quot" | "apos" | "AMP" | "LT" | "GT" | "QUOT") {
        return None;
    }
    // HTML also accepts a few upper-case aliases
    match name {
        "AMP" => return Some('&'),
        "LT" => return Some('<'),
        "GT" => return Some('>'),
        "QUOT" => return Some('"'),
        "COPY" => return Some('©'),
        "REG" => return Some('®'),
        _ => {}
    }
    if let Some(&(_, c)) = SYMBOLS.iter().find(|(n, _)| *n == name) {
        return Some(c);
    }
    if let Some(&(_, c)) = LETTERS.iter().find(|(n, _)| *n == name) {
        return Some(c);
    }
    // Upper-case letter entities (&Eacute; &Ouml; ...) follow the lower-case ones.
    let mut chars = name.chars();
    if let Some(first) = chars.next() {
        if first.is_ascii_uppercase() {
            let lower = format!("{}{}", first.to_ascii_lowercase(), chars.as_str());
            if let Some(&(_, c)) = LETTERS.iter().find(|(n, _)| *n == lower) {
                return c.to_uppercase().next();
            }
        }
    }
    None
}

/// Collapse runs of spaces, trim every line, allow at most one blank line in a row, trim ends.
fn normalize(s: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in s.split('\n') {
        let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() && lines.last().map_or(true, |l| l.is_empty()) {
            continue; // leading blank, or second blank in a row
        }
        lines.push(collapsed);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

// ------------------------------------------------------------------------------------------
// text -> HTML (for Anki export)
// ------------------------------------------------------------------------------------------

pub fn text_to_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    loop {
        let Some(p) = rest.find("[img:") else {
            escape_into(&mut out, rest);
            break;
        };
        escape_into(&mut out, &rest[..p]);
        let after = &rest[p + 5..];
        match after.find(']') {
            Some(e) if e > 0 && !after[..e].contains('\n') => {
                out.push_str("<img src=\"");
                out.push_str(&after[..e].replace('&', "&amp;").replace('"', "&quot;"));
                out.push_str("\">");
                rest = &after[e + 1..];
            }
            _ => {
                escape_into(&mut out, "[img:");
                rest = after;
            }
        }
    }
    out
}

fn escape_into(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => {}
            '\n' => out.push_str("<br>"),
            c => out.push(c),
        }
    }
}

// ------------------------------------------------------------------------------------------
// media tokens
// ------------------------------------------------------------------------------------------

/// Rewrite the file name inside every `[img:..]` / `[sound:..]` token.
pub fn rewrite_media_tokens(text: &str, f: &mut dyn FnMut(&str) -> String) -> String {
    rewrite_media_tokens_opt(text, &mut |n| Some(f(n)))
}

/// Like `rewrite_media_tokens`, but returning `None` removes the whole token.
pub fn rewrite_media_tokens_opt(text: &str, f: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let img = rest.find("[img:");
        let snd = rest.find("[sound:");
        let (p, prefix) = match (img, snd) {
            (None, None) => break,
            (Some(a), None) => (a, "[img:"),
            (None, Some(b)) => (b, "[sound:"),
            (Some(a), Some(b)) => {
                if a <= b {
                    (a, "[img:")
                } else {
                    (b, "[sound:")
                }
            }
        };
        out.push_str(&rest[..p]);
        let after = &rest[p + prefix.len()..];
        match after.find(']') {
            Some(e) if e > 0 && !after[..e].contains('\n') => {
                if let Some(name) = f(&after[..e]) {
                    out.push_str(prefix);
                    out.push_str(&name);
                    out.push(']');
                }
                rest = &after[e + 1..];
            }
            _ => {
                out.push_str(prefix);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// All media file names referenced by a card text.
pub fn media_refs(text: &str) -> Vec<String> {
    let mut v = Vec::new();
    rewrite_media_tokens(text, &mut |n| {
        v.push(n.to_string());
        n.to_string()
    });
    v
}

pub fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A file name that is safe on Windows *and* Linux and cannot escape the media folder.
/// Deterministic: the importer applies it to both the stored file and every reference to it.
pub fn safe_media_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    s = s.trim().trim_end_matches(|c: char| c == '.' || c == ' ').to_string();
    if s.is_empty() || s == "." || s == ".." {
        return "_".into();
    }
    while s.len() > 180 {
        s.pop();
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.insert(0, '_');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tags_and_keeps_line_breaks() {
        assert_eq!(html_to_text("<b>Hello</b><br>world"), "Hello\nworld");
        assert_eq!(html_to_text("<div>one</div><div>two</div>"), "one\ntwo");
        assert_eq!(html_to_text("<ul><li>a</li><li>b</li></ul>"), "• a\n• b");
        assert_eq!(html_to_text("  <hr id=answer>B  "), "B");
    }

    #[test]
    fn decodes_entities_and_ignores_unknown_ones() {
        assert_eq!(html_to_text("Tom &amp; Jerry &lt;3 &#233; &#x4e2d; &nbsp;x"), "Tom & Jerry <3 é 中 x");
        assert_eq!(html_to_text("AT&T and &bogus; stay"), "AT&T and &bogus; stay");
    }

    #[test]
    fn lone_less_than_is_text() {
        assert_eq!(html_to_text("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(html_to_text("a <b"), "a <b");
    }

    #[test]
    fn images_become_tokens_and_remote_images_are_dropped() {
        assert_eq!(html_to_text(r#"x<img src="cat.jpg">y"#), "x[img:cat.jpg]y");
        assert_eq!(html_to_text("<IMG class=a SRC='my pic.png' />"), "[img:my pic.png]");
        assert_eq!(html_to_text(r#"<img src="https://e.com/a.png">"#), "");
        assert_eq!(html_to_text(r#"<img alt="src=x" src="real.png">"#), "[img:real.png]");
    }

    #[test]
    fn script_style_and_comments_are_removed() {
        assert_eq!(html_to_text("a<style>.x{color:red}</style>b<!-- hi -->c<script>alert(1)</script>d"), "abcd");
    }

    #[test]
    fn quoted_gt_inside_attribute_does_not_end_tag() {
        assert_eq!(html_to_text(r#"<a title="a>b">link</a>"#), "link");
    }

    #[test]
    fn cjk_and_emoji_survive() {
        assert_eq!(html_to_text("<div>日本語 😀</div>"), "日本語 😀");
    }

    #[test]
    fn text_to_html_round_trips_with_html_to_text() {
        let t = "a < b & c\nsecond line [img:x y.png] [sound:z.mp3]";
        let h = text_to_html(t);
        assert_eq!(h, "a &lt; b &amp; c<br>second line <img src=\"x y.png\"> [sound:z.mp3]");
        assert_eq!(html_to_text(&h), "a < b & c\nsecond line [img:x y.png] [sound:z.mp3]");
    }

    #[test]
    fn unterminated_img_token_is_literal() {
        assert_eq!(text_to_html("[img:oops"), "[img:oops");
    }

    #[test]
    fn media_refs_finds_both_kinds() {
        assert_eq!(media_refs("[img:a.png] text [sound:b.mp3] [img:c.png"), vec!["a.png", "b.mp3"]);
    }

    #[test]
    fn rewrite_tokens() {
        let r = rewrite_media_tokens("[img:a%20b.png]!", &mut |n| percent_decode(n));
        assert_eq!(r, "[img:a b.png]!");
    }

    #[test]
    fn percent_decode_edges() {
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%41"), "%zzA");
        assert_eq!(percent_decode("%E4%B8%AD"), "中");
        assert_eq!(percent_decode("a%2"), "a%2");
    }

    #[test]
    fn safe_names_block_traversal_and_windows_trouble() {
        assert_eq!(safe_media_name("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(safe_media_name("a:b*c?.png"), "a_b_c_.png");
        assert_eq!(safe_media_name("CON.png"), "_CON.png");
        assert_eq!(safe_media_name("com1"), "_com1");
        assert_eq!(safe_media_name("  "), "_");
        assert_eq!(safe_media_name("name. ."), "name");
        assert_eq!(safe_media_name("日本.png"), "日本.png");
    }

    #[test]
    fn double_encoded_nbsp_and_other_entities_decode() {
        assert_eq!(html_to_text("&amp;nbsp;abash"), "abash"); // the screenshot case
        assert_eq!(html_to_text("a&amp;nbsp;b"), "a b");
        assert_eq!(html_to_text("caf&eacute; &Eacute;t&eacute; &ouml;l &Auml; &szlig; &alpha;&beta;"), "café Été öl Ä ß αβ");
        assert_eq!(html_to_text("5 &ne; 6, &pi; &asymp; 3.14, &euro;5"), "5 ≠ 6, π ≈ 3.14, €5");
        assert_eq!(html_to_text("&#8203;x&shy;y"), "xy"); // invisible characters vanish
    }

    #[test]
    fn deliberate_literal_entities_survive_the_second_pass() {
        assert_eq!(html_to_text("&amp;lt;b&amp;gt;"), "&lt;b&gt;");
        assert_eq!(html_to_text("AT&amp;T"), "AT&T");
    }

    #[test]
    fn invisible_and_bidi_marks_are_dropped_but_zwnj_is_kept() {
        assert_eq!(html_to_text("a\u{200b}b\u{feff}c\u{202e}d"), "abcd");
        assert_eq!(html_to_text("می\u{200c}خواهم"), "می\u{200c}خواهم");
    }

    #[test]
    fn sup_and_sub_never_produce_missing_glyphs() {
        assert_eq!(html_to_text("m<sup>2</sup> x<sup>4</sup> H<sub>2</sub>O CO<sub>2</sub>"), "m² x^4 H_2O CO_2");
        assert_eq!(html_to_text("e<sup>-x</sup>"), "e^(-x)");
    }

    #[test]
    fn mojibake_is_repaired_but_correct_text_is_untouched() {
        assert_eq!(fix_mojibake("cafÃ©"), "café");
        assert_eq!(fix_mojibake("Itâ€™s"), "It’s");
        assert_eq!(fix_mojibake("Ã¡rbol Ã±u"), "árbol ñu");
        assert_eq!(fix_mojibake("Âu châu"), "Âu châu");
        assert_eq!(fix_mojibake("làm bối rối ạ"), "làm bối rối ạ");
        assert_eq!(fix_mojibake("plain ascii"), "plain ascii");
    }

    #[test]
    fn media_tokens_can_be_removed() {
        let r = rewrite_media_tokens_opt("a [img:x.png] b [sound:y.mp3] c", &mut |n| if n == "x.png" { None } else { Some(n.to_string()) });
        assert_eq!(r, "a  b [sound:y.mp3] c");
    }
}
