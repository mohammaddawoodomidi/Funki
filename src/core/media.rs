// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Files referenced by cards live in one folder, addressed by safe base names.

use sha1::{Digest, Sha1};
use std::io;
use std::path::Path;

pub const MAX_MEDIA_BYTES: u64 = 256 * 1024 * 1024;

/// Reduce an untrusted name to a base name that is valid on Windows and Linux.
pub fn sanitize_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut clean: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*[]".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    clean = clean.trim_matches([' ', '.']).to_owned();
    if clean.is_empty() {
        return None;
    }
    // Keep under common file-system limits, preserving the extension.
    if clean.len() > 120 {
        let (stem, ext) = split_extension(&clean);
        let ext: String = ext.chars().take(12).collect();
        let mut short = String::new();
        for c in stem.chars() {
            if short.len() + c.len_utf8() > 100 {
                break;
            }
            short.push(c);
        }
        clean = format!("{short}{ext}");
    }
    let stem = clean.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    Some(if reserved { format!("_{clean}") } else { clean })
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// A forgiving comparison key for file names: percent-escapes and HTML
/// entities undone, folders dropped, Unicode composed and case ignored. Decks
/// written on other systems often refer to a file in a slightly different spelling.
pub fn fold_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let text = html_escape::decode_html_entities(name);
    let decoded = percent_decode(&text);
    let base = decoded.rsplit(['/', '\\']).next().unwrap_or("");
    base.nfc().collect::<String>().to_lowercase().trim().to_owned()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

pub fn short_hash(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .take(5)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Store `bytes` under `wanted`. If a different file already has that name the
/// new one gets a content-derived suffix. Returns the name actually used.
pub fn store(dir: &Path, wanted: &str, bytes: &[u8]) -> io::Result<String> {
    let name = sanitize_name(wanted).unwrap_or_else(|| "file".to_owned());
    std::fs::create_dir_all(dir)?;
    let (stem, ext) = split_extension(&name);
    for attempt in 0..100 {
        let candidate = match attempt {
            0 => name.clone(),
            1 => format!("{stem}-{}{ext}", short_hash(bytes)),
            n => format!("{stem}-{}-{n}{ext}", short_hash(bytes)),
        };
        match std::fs::read(dir.join(&candidate)) {
            Ok(existing) if existing == bytes => return Ok(candidate),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                super::store::atomic_write(&dir.join(&candidate), bytes, false)?;
                return Ok(candidate);
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("could not find a free media file name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_reserved_names() {
        assert_eq!(sanitize_name("../../etc/passwd").as_deref(), Some("passwd"));
        assert_eq!(sanitize_name("..\\..\\x.png").as_deref(), Some("x.png"));
        assert_eq!(sanitize_name("CON.png").as_deref(), Some("_CON.png"));
        assert_eq!(sanitize_name(".."), None);
        assert!(sanitize_name(&"é".repeat(300)).is_some_and(|n| n.len() <= 120));
    }

    #[test]
    fn fold_key_ignores_spelling_differences() {
        assert_eq!(fold_key("My%20File.MP3"), fold_key("my file.mp3"));
        assert_eq!(fold_key("caf\u{e9}.mp3"), fold_key("cafe\u{301}.mp3"));
        assert_eq!(fold_key("a&amp;b.ogg"), fold_key("A&B.ogg"));
        assert_eq!(fold_key("dir/x.wav"), "x.wav");
        assert_ne!(fold_key("a.mp3"), fold_key("b.mp3"));
        assert_eq!(fold_key("100%.mp3"), "100%.mp3");
    }

    #[test]
    fn collisions_keep_both_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let a = store(dir.path(), "a.png", b"one").expect("a");
        let b = store(dir.path(), "a.png", b"two").expect("b");
        assert_ne!(a, b);
        assert_eq!(store(dir.path(), "a.png", b"two").expect("c"), b);
    }
}
