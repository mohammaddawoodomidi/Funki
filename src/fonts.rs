//! System font fallbacks, loaded on a background thread so the window appears instantly.
//!
//! egui only ships Latin/Greek/Cyrillic fonts. To show Chinese / Japanese / Korean / Thai /
//! Indic / Hebrew / Arabic characters (essential for language-learning decks) we look for fonts
//! that already exist on the user's system and append them as fallbacks. Every candidate is
//! validated with the same parser egui uses, because egui *panics* on a corrupt font file.
//!
//! Persian/Arabic/Hebrew: egui has no shaping or bidi of its own; `rtl.rs` joins the letters and
//! orders each line, which needs a font that contains the Arabic *Presentation Forms* code points
//! (Arial/Tahoma on Windows, Noto Sans Arabic or DejaVu Sans on Linux). Indic scripts still lack
//! conjunct shaping.

use crate::tasks::Msg;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{mpsc::Sender, Arc};

const MAX_FONT_BYTES: u64 = 64 << 20;
const SCAN_ENTRY_LIMIT: usize = 6000;

#[derive(Clone, Copy)]
struct Group {
    label: &'static str,
    files: &'static [&'static str],
    /// Lower-case file-name fragments used by the directory scan if no known file name exists.
    needles: &'static [&'static str],
}

const WINDOWS_GROUPS: &[Group] = &[
    Group { label: "Arabic/Persian", files: &["arial.ttf", "tahoma.ttf", "segoeui.ttf"], needles: &[] },
    Group { label: "Chinese", files: &["msyh.ttc", "msjh.ttc", "simsun.ttc"], needles: &[] },
    Group { label: "Japanese", files: &["YuGothR.ttc", "YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"], needles: &[] },
    Group { label: "Korean", files: &["malgun.ttf"], needles: &[] },
    Group { label: "Thai", files: &["leelawui.ttf", "tahoma.ttf"], needles: &[] },
    Group { label: "Indic", files: &["Nirmala.ttc", "Nirmala.ttf"], needles: &[] },
    Group { label: "Symbols", files: &["seguisym.ttf"], needles: &[] },
];

const LINUX_GROUPS: &[Group] = &[
    Group {
        label: "CJK",
        files: &["NotoSansCJK-Regular.ttc", "NotoSansCJKsc-Regular.otf", "wqy-microhei.ttc", "wqy-zenhei.ttc", "DroidSansFallbackFull.ttf"],
        needles: &["cjk", "wqy", "droidsansfallback"],
    },
    Group { label: "Arabic/Persian", files: &["NotoSansArabic-Regular.ttf", "NotoSansArabicUI-Regular.ttf", "NotoNaskhArabic-Regular.ttf"], needles: &["arabic", "vazir", "sahel"] },
    Group { label: "Hebrew", files: &["NotoSansHebrew-Regular.ttf"], needles: &["hebrew"] },
    Group { label: "Thai", files: &["NotoSansThai-Regular.ttf", "Loma.ttf"], needles: &["thai"] },
    Group { label: "Indic", files: &["NotoSansDevanagari-Regular.ttf"], needles: &["devanagari"] },
    Group { label: "Symbols", files: &["DejaVuSans.ttf"], needles: &["dejavusans.ttf"] },
];

fn font_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        vec![root.join("Fonts")]
    } else {
        [
            "/usr/share/fonts/opentype/noto",
            "/usr/share/fonts/truetype/noto",
            "/usr/share/fonts/noto",
            "/usr/share/fonts/noto-cjk",
            "/usr/share/fonts/truetype/wqy",
            "/usr/share/fonts/wenquanyi/wqy-microhei",
            "/usr/share/fonts/truetype/droid",
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/TTF",
            "/usr/share/fonts/dejavu",
            "/usr/local/share/fonts",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
}

/// Same parser egui uses (`ab_glyph`), so "valid here" means "egui will not panic on it".
fn is_valid_font(bytes: &[u8]) -> bool {
    ab_glyph::FontVec::try_from_vec_and_index(bytes.to_vec(), 0).is_ok()
}

fn read_valid(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_FONT_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    is_valid_font(&bytes).then_some(bytes)
}

/// Bounded breadth-first scan for a font whose file name contains one of `needles`.
fn scan_for(root: &Path, needles: &[&str]) -> Option<Vec<u8>> {
    let mut queue = vec![root.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = queue.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > SCAN_ENTRY_LIMIT {
                return None;
            }
            let path = entry.path();
            if path.is_dir() {
                queue.push(path);
                continue;
            }
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            let is_font = name.ends_with(".ttf") || name.ends_with(".otf") || name.ends_with(".ttc");
            if is_font && needles.iter().any(|n| name.contains(n)) {
                if let Some(bytes) = read_valid(&path) {
                    return Some(bytes);
                }
            }
        }
    }
    None
}

fn find_group(group: &Group, dirs: &[PathBuf]) -> Option<Vec<u8>> {
    for dir in dirs {
        for file in group.files {
            if let Some(bytes) = read_valid(&dir.join(file)) {
                return Some(bytes);
            }
        }
    }
    if !cfg!(windows) && !group.needles.is_empty() {
        return scan_for(Path::new("/usr/share/fonts"), group.needles);
    }
    None
}

fn build() -> Option<(FontDefinitions, Vec<String>)> {
    let dirs = font_dirs();
    let mut defs = FontDefinitions::default();
    let mut labels: Vec<String> = Vec::new();

    // Native UI font on Windows (Segoe UI also covers Greek, Cyrillic, Hebrew and Arabic code points).
    if cfg!(windows) {
        for dir in &dirs {
            if let Some(bytes) = read_valid(&dir.join("segoeui.ttf")) {
                defs.font_data.insert("funki-ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
                if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
                    list.insert(0, "funki-ui".to_owned());
                }
                labels.push("Segoe UI".to_string());
                break;
            }
        }
    }

    let groups = if cfg!(windows) { WINDOWS_GROUPS } else { LINUX_GROUPS };
    for g in groups {
        if let Some(bytes) = find_group(g, &dirs) {
            let name = format!("funki-fallback-{}", g.label.to_lowercase());
            defs.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
            defs.families.entry(FontFamily::Proportional).or_default().push(name.clone());
            defs.families.entry(FontFamily::Monospace).or_default().push(name);
            labels.push(g.label.to_string());
        }
    }
    if labels.is_empty() {
        None
    } else {
        Some((defs, labels))
    }
}

pub fn spawn_loader(ctx: egui::Context, tx: Sender<Msg>) {
    let _ = std::thread::Builder::new().name("funki-fonts".into()).spawn(move || {
        match std::panic::catch_unwind(build) {
            Ok(Some((defs, labels))) => {
                ctx.set_fonts(defs);
                let _ = tx.send(Msg::FontsLoaded(labels));
                ctx.request_repaint();
            }
            Ok(None) => {
                let _ = tx.send(Msg::FontsLoaded(Vec::new()));
                ctx.request_repaint();
            }
            Err(_) => log::warn!("font loader panicked; continuing with built-in fonts"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_not_a_valid_font() {
        assert!(!is_valid_font(b"definitely not a font"));
        assert!(!is_valid_font(&[]));
    }

    #[test]
    fn missing_files_are_skipped() {
        assert!(read_valid(Path::new("/definitely/not/here.ttf")).is_none());
    }
}
