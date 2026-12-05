//! Interface translations: English (built in), German, Spanish, Turkish and Persian.
//!
//! English text is the lookup key: `tr("New deck")`. A missing translation falls back to English, so
//! a forgotten string can never crash or blank the UI. `{name}` placeholders are filled by `trf`.
//!
//! Persian output goes through the shaping + bidi pipeline in `rtl.rs`:
//!   * `tr` / `trf`   - short single-line text, returned in *visual* order, ready to draw;
//!   * `trl` / `trfl` - *logical* text for paragraphs, to be wrapped by `widgets::block`.

use crate::i18n_data::TABLE;
use crate::rtl;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    En,
    De,
    Es,
    Tr,
    Fa,
}

impl Lang {
    pub const ALL: [Lang; 5] = [Lang::En, Lang::De, Lang::Es, Lang::Tr, Lang::Fa];

    /// Name in its own language (logical text; pass through `visual` before drawing).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::De => "Deutsch",
            Lang::Es => "Español",
            Lang::Tr => "Türkçe",
            Lang::Fa => "فارسی",
        }
    }

    pub fn is_rtl(self) -> bool {
        self == Lang::Fa
    }

    /// Column in the translation table (English has none).
    fn column(self) -> Option<usize> {
        match self {
            Lang::En => None,
            Lang::De => Some(0),
            Lang::Es => Some(1),
            Lang::Tr => Some(2),
            Lang::Fa => Some(3),
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::De,
        2 => Lang::Es,
        3 => Lang::Tr,
        4 => Lang::Fa,
        _ => Lang::En,
    }
}

#[cfg(windows)]
fn system_locale() -> Option<String> {
    let mut buf = [0u16; 85];
    // SAFETY: `buf` is a valid writable buffer of the length we pass.
    let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..(n as usize - 1)]))
}

#[cfg(not(windows))]
fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
}

pub fn from_locale_tag(tag: &str) -> Lang {
    let t = tag.to_lowercase();
    if t.starts_with("de") {
        Lang::De
    } else if t.starts_with("es") {
        Lang::Es
    } else if t.starts_with("tr") {
        Lang::Tr
    } else if t.starts_with("fa") {
        Lang::Fa
    } else {
        Lang::En
    }
}

pub fn detect_system() -> Lang {
    from_locale_tag(&system_locale().unwrap_or_default())
}

fn table() -> &'static HashMap<&'static str, [&'static str; 4]> {
    static T: OnceLock<HashMap<&'static str, [&'static str; 4]>> = OnceLock::new();
    T.get_or_init(|| TABLE.iter().map(|&(k, v)| (k, v)).collect())
}

thread_local! {
    static VISUAL_CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Visual (draw-ready) form of a logical string; identity unless it contains RTL letters. Cached.
pub fn visual(s: String) -> String {
    if !rtl::has_rtl(&s) {
        return s;
    }
    VISUAL_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 4000 {
            c.clear();
        }
        c.entry(s.clone()).or_insert_with(|| rtl::visual_line(&s)).clone()
    })
}

/// Translated *logical* text.
pub fn trl(key: &str) -> String {
    match lang().column() {
        None => key.to_string(),
        Some(i) => table().get(key).map(|t| t[i]).filter(|s| !s.is_empty()).unwrap_or(key).to_string(),
    }
}

pub fn trfl(key: &str, args: &[(&str, String)]) -> String {
    let mut s = trl(key);
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

pub fn tr(key: &str) -> String {
    visual(trl(key))
}

pub fn trf(key: &str, args: &[(&str, String)]) -> String {
    visual(trfl(key, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_tags_map_to_languages() {
        assert_eq!(from_locale_tag("de_DE.UTF-8"), Lang::De);
        assert_eq!(from_locale_tag("es-MX"), Lang::Es);
        assert_eq!(from_locale_tag("tr_TR"), Lang::Tr);
        assert_eq!(from_locale_tag("fa-IR"), Lang::Fa);
        assert_eq!(from_locale_tag("en_US"), Lang::En);
        assert_eq!(from_locale_tag(""), Lang::En);
    }

    #[test]
    fn every_table_entry_is_complete_and_keeps_its_placeholders() {
        for (key, cols) in TABLE {
            for (i, t) in cols.iter().enumerate() {
                assert!(!t.is_empty(), "empty translation {i} for {key:?}");
                for ph in key.split('{').skip(1).filter_map(|r| r.split('}').next()) {
                    assert!(t.contains(&format!("{{{ph}}}")), "placeholder {{{ph}}} missing in column {i} of {key:?}");
                }
            }
        }
    }

    #[test]
    fn lookup_fallback_and_persian_output() {
        // `lang` is process-global and tests run in parallel, so every assertion that depends on it
        // lives in this single test.
        set_lang(Lang::De);
        assert_eq!(trl("definitely not a key"), "definitely not a key");
        assert!(trfl("{n} cards", &[("n", "7".into())]).contains('7'));
        set_lang(Lang::Fa);
        let v = tr("Decks");
        assert!(rtl::has_rtl(&v));
        assert!(!v.contains('\u{200C}'));
        set_lang(Lang::En);
        assert_eq!(tr("Decks"), "Decks");
    }
}
