//! User preferences that must survive restarts. Window size/position is persisted separately by
//! eframe's own storage (see `main.rs`); everything else about "remember my last state" lives here.

use crate::i18n::Lang;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Soft colour schemes. Each one defines tinted backgrounds and a pastel accent for both
/// the light and the dark theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaletteId {
    #[default]
    Lavender,
    Mint,
    Sky,
    Peach,
    Rose,
    Sand,
}

impl PaletteId {
    pub const ALL: [PaletteId; 6] = [PaletteId::Lavender, PaletteId::Mint, PaletteId::Sky, PaletteId::Peach, PaletteId::Rose, PaletteId::Sand];

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn from_index(i: u8) -> PaletteId {
        Self::ALL.get(i as usize).copied().unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            PaletteId::Lavender => "Lavender",
            PaletteId::Mint => "Mint",
            PaletteId::Sky => "Sky",
            PaletteId::Peach => "Peach",
            PaletteId::Rose => "Rose",
            PaletteId::Sand => "Sand",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    #[default]
    Decks,
    Study,
    Notes,
    Stats,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub palette: PaletteId,
    /// `None` = follow the system language.
    pub language: Option<Lang>,
    /// Play `[sound:..]` clips automatically when a card side appears.
    pub autoplay_audio: bool,
    /// Multiplier for the whole UI (accessibility / HiDPI taste). Clamped to 0.75..=2.0.
    pub ui_scale: f32,
    /// Max new cards introduced per deck per day.
    pub new_per_day: u32,
    /// A card marked "Repeat" returns after this many other cards.
    pub repeat_gap: usize,
    pub shuffle: bool,
    pub last_view: View,
    pub last_deck: Option<Uuid>,
    pub last_note: Option<Uuid>,
    /// Was the deck editor open when the app closed? (restored on next start)
    pub editor_open: bool,
    pub last_card: Option<Uuid>,
    /// Keep Anki review progress when importing .apkg files.
    pub import_keep_progress: bool,
    pub notes_sidebar_width: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            palette: PaletteId::Lavender,
            language: None,
            autoplay_audio: true,
            ui_scale: 1.0,
            new_per_day: 20,
            repeat_gap: 10,
            shuffle: false,
            last_view: View::Decks,
            last_deck: None,
            last_note: None,
            editor_open: false,
            last_card: None,
            import_keep_progress: true,
            notes_sidebar_width: 260.0,
        }
    }
}

impl Settings {
    /// Repair out-of-range values (hand-edited or corrupted files must never crash the UI).
    pub fn sanitize(&mut self) {
        if !self.ui_scale.is_finite() {
            self.ui_scale = 1.0;
        }
        self.ui_scale = self.ui_scale.clamp(0.75, 2.0);
        self.new_per_day = self.new_per_day.min(10_000);
        self.repeat_gap = self.repeat_gap.clamp(1, 100);
        if !self.notes_sidebar_width.is_finite() {
            self.notes_sidebar_width = 260.0;
        }
        self.notes_sidebar_width = self.notes_sidebar_width.clamp(160.0, 520.0);
        // Study needs a live session, which cannot exist right after launch.
        if self.last_view == View::Study {
            self.last_view = View::Decks;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_repairs_bad_values() {
        let mut s = Settings { ui_scale: f32::NAN, repeat_gap: 0, new_per_day: u32::MAX, ..Default::default() };
        s.sanitize();
        assert_eq!((s.ui_scale, s.repeat_gap, s.new_per_day), (1.0, 1, 10_000));
    }

    #[test]
    fn unknown_or_missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"Dark"}"#).unwrap();
        assert_eq!(s.theme, ThemeMode::Dark);
        assert_eq!(s.repeat_gap, 10);
    }
}
