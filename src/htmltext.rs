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
    for ch in decode_entities(s).chars() {
        match ch {
            '\r' | '\n' | '\t' | '\u{a0}' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        let semi = after.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        match semi.and_then(|e| entity_char(&after[..e]).map(|ch| (ch, e))) {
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

fn entity_char(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse::<u32>().ok()?,
        };
        return char::from_u32(code).filter(|c| *c != '\0');
    }
    Some(match name.to_ascii_lowercase().as_str() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "laquo" => '«',
        "raquo" => '»',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "bull" => '•',
        "middot" => '·',
        "euro" => '€',
        "times" => '×',
        "deg" => '°',
        "rarr" => '→',
        "larr" => '←',
        _ => return None,
    })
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
                out.push_str(prefix);
                out.push_str(&f(&after[..e]));
                out.push(']');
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
}
