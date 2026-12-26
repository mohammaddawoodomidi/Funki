// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
use serde::{Deserialize, Serialize};

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Card {
    pub id: u64,
    /// Stable identity used for Anki import/export (together with `ord`).
    pub guid: String,
    pub ord: u32,
    /// The term. Anki-style HTML.
    pub front: String,
    /// The meaning. Anki-style HTML.
    pub back: String,
    pub tags: Vec<String>,
    pub created: i64,
    pub modified: i64,
    pub source_note: Option<u64>,
    /// The text as imported or first created, kept the first time the learner
    /// edits the card so that a reset can bring it back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<Original>,
    /// Made by the learner here (not imported), so there is no earlier text to go back to.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Original {
    pub front: String,
    pub back: String,
}

impl Card {
    /// The back as it is shown: without a repeat of the front when `hide_echo` is set.
    pub fn shown_back(&self, hide_echo: bool) -> &str {
        if hide_echo { super::html::without_front_echo(&self.front, &self.back) } else { &self.back }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Deck {
    pub id: u64,
    /// Full name; `::` separates sub-decks, as in Anki.
    pub name: String,
    pub description: String,
    pub created: i64,
    /// Which of the soft deck colours this deck wears (1 to `TINTS`); 0 until one is chosen.
    pub tint: u8,
    pub cards: Vec<Card>,
}

/// How many deck colours there are.
pub const TINTS: u8 = 16;

impl Deck {
    pub fn short_name(&self) -> &str {
        self.name.rsplit("::").next().unwrap_or(&self.name)
    }
    pub fn depth(&self) -> usize {
        self.name.matches("::").count()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct CardProgress {
    pub passes: u32,
    pub repeats: u32,
    /// Whether the most recent answer was "pass".
    pub passed: bool,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Note {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub folder: String,
    pub pinned: bool,
    pub created: i64,
    pub modified: i64,
    /// Set while the note is in the trash.
    pub trashed: Option<i64>,
}

impl Note {
    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.trim().to_owned();
        }
        self.body
            .lines()
            .map(|l| l.trim_start_matches(['#', '-', '*', '>', ' ']).trim())
            .find(|l| !l.is_empty())
            .map_or_else(|| "Untitled note".to_owned(), |l| l.chars().take(60).collect())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// How large the text on cards is drawn: the normal size, 20 % smaller or 20 % larger. Only card
/// text changes (study, card viewer, tests), not the rest of the interface. A value this version
/// does not know reads as `Normal`, so a settings file from a newer version still loads.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CardText {
    Smaller,
    Larger,
    #[default]
    #[serde(other)]
    Normal,
}

impl CardText {
    pub const ALL: [CardText; 3] = [CardText::Smaller, CardText::Normal, CardText::Larger];

    /// Factor applied to the size of card text.
    pub fn scale(self) -> f32 {
        match self {
            CardText::Smaller => 0.8,
            CardText::Normal => 1.0,
            CardText::Larger => 1.2,
        }
    }
}

/// Soft pastel colour families. Each one tints the whole interface.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Accent {
    #[default]
    Lavender,
    Sky,
    Mint,
    Peach,
    Rose,
}

impl Accent {
    pub const ALL: [Accent; 5] = [Accent::Lavender, Accent::Sky, Accent::Mint, Accent::Peach, Accent::Rose];
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Language {
    /// Follow the operating system, falling back to English. Also what a
    /// saved language that no longer exists (Persian) turns into.
    #[default]
    #[serde(alias = "Persian")]
    System,
    English,
    German,
    Spanish,
    Turkish,
}

impl Language {
    pub const ALL: [Language; 5] = [
        Language::System,
        Language::English,
        Language::German,
        Language::Spanish,
        Language::Turkish,
    ];

    /// Pick a language from a locale tag such as `de-DE` or `tr_TR.UTF-8`.
    pub fn from_locale(tag: &str) -> Language {
        let code = tag
            .split(['-', '_', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match code.as_str() {
            "de" => Language::German,
            "es" => Language::Spanish,
            "tr" => Language::Turkish,
            _ => Language::English,
        }
    }

    /// Resolve `System` to a concrete language.
    pub fn resolve(self) -> Language {
        match self {
            Language::System => sys_locale::get_locale()
                .map_or(Language::English, |l| Language::from_locale(&l)),
            other => other,
        }
    }

    /// A language's own name, so people can always find theirs.
    pub fn native_name(self) -> Option<&'static str> {
        Some(match self {
            Language::System => return None,
            Language::English => "English",
            Language::German => "Deutsch",
            Language::Spanish => "Español",
            Language::Turkish => "Türkçe",
        })
    }
}

/// Where the window was last, so Funki opens the way it was left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// Outer top-left corner in points; unknown on some Wayland compositors.
    pub x: Option<f32>,
    pub y: Option<f32>,
    /// Inner size in points while not maximised.
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self { x: None, y: None, width: 1120.0, height: 740.0, maximized: false }
    }
}

impl WindowState {
    pub const MIN_SIZE: [f32; 2] = [340.0, 520.0];

    /// Drops values that can't be right (hand-edited or damaged files).
    pub fn sanitized(mut self) -> Self {
        let ok = |v: f32| v.is_finite();
        if !ok(self.width) || !ok(self.height) {
            self = Self::default();
        }
        self.width = self.width.clamp(Self::MIN_SIZE[0], 16000.0);
        self.height = self.height.clamp(Self::MIN_SIZE[1], 16000.0);
        // A minimised Windows window reports -32000; never restore that.
        let sane = |v: Option<f32>| v.filter(|v| v.is_finite() && (-8000.0..=16000.0).contains(v));
        self.x = sane(self.x);
        self.y = sane(self.y);
        if self.x.is_none() || self.y.is_none() {
            self.x = None;
            self.y = None;
        }
        self
    }
}

/// Small choices made on the screens themselves (how notes are listed, which Create section was
/// open, and so on). Kept as plain strings and numbers so the file stays readable and old or
/// newer files never fail to load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    /// "grid" or "list".
    pub notes_view: String,
    /// "modified", "created" or "title".
    pub notes_sort: String,
    /// "write", "split" or "preview".
    pub notes_mode: String,
    /// "all", "pinned", "recent" or "folder:<name>".
    pub notes_section: String,
    /// "notes" or "cards".
    pub create_section: String,
    pub create_deck: Option<u64>,
    /// "cards", "list" or "grid".
    pub deck_view: String,
    /// The learner's own order of top-level decks (by id); decks not listed follow at the end.
    pub deck_order: Vec<u64>,
    /// Decks whose sub-decks are folded away in the Flashcards tab (by id).
    pub deck_collapsed: Vec<u64>,
    /// Tests: show whether each answer was right straight after choosing it.
    pub test_feedback: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            notes_view: "grid".into(),
            notes_sort: "modified".into(),
            notes_mode: "write".into(),
            notes_section: "all".into(),
            create_section: "notes".into(),
            create_deck: None,
            deck_view: "cards".into(),
            deck_order: Vec::new(),
            deck_collapsed: Vec::new(),
            test_feedback: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub accent: Accent,
    pub language: Language,
    pub zoom: f32,
    pub card_text: CardText,
    pub autoplay_audio: bool,
    pub shuffle: bool,
    /// A repeated card comes back after this many other cards (3 to 10).
    pub repeat_gap: u8,
    /// Short synthesized sounds for new cards, repeats, milestones and finished decks.
    pub sound_effects: bool,
    /// Loudness of those sounds, 0 to 100.
    pub sound_volume: u8,
    /// Hide a repeat of the front at the top of the back.
    pub hide_front_echo: bool,
    /// Cards per practice round; `None` until the learner has been asked, `Some(0)` for no goal.
    pub study_goal: Option<u32>,
    /// Skip fades and falling-gem animations.
    pub reduce_motion: bool,
    pub window: Option<WindowState>,
    /// "decks", "deck", "notes", "stats", "tree", "tests" or "settings".
    pub last_screen: String,
    pub last_deck: Option<u64>,
    pub last_note: Option<u64>,
    /// Test options: number of questions and the deck last tested.
    pub test_size: u32,
    pub test_deck: Option<u64>,
    pub ui: UiPrefs,
    /// Makes this learner's tree grow its own way; 0 until the tree is first shown.
    pub tree_seed: u64,
    /// How many learned cards the tree last showed (it grows from there on the next visit).
    pub tree_seen: u32,
    /// Which installation last looked at this data (see `ui::data`); empty if never decided.
    pub install_id: String,
    /// A folder for daily full backups chosen by the learner; empty means off.
    pub backup_dir: String,
    /// The message of the day and the learner's own messages.
    pub daily: super::daily::Daily,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            accent: Accent::Lavender,
            language: Language::System,
            zoom: 1.0,
            card_text: CardText::Normal,
            autoplay_audio: true,
            shuffle: false,
            repeat_gap: 10,
            sound_effects: true,
            sound_volume: 70,
            hide_front_echo: true,
            study_goal: None,
            reduce_motion: false,
            window: None,
            last_screen: String::new(),
            last_deck: None,
            last_note: None,
            test_size: 20,
            test_deck: None,
            ui: UiPrefs::default(),
            tree_seed: 0,
            tree_seen: 0,
            install_id: String::new(),
            backup_dir: String::new(),
            daily: super::daily::Daily::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_text_size_has_three_steps_and_survives_odd_files() {
        assert_eq!(CardText::ALL.map(CardText::scale), [0.8, 1.0, 1.2]);
        let old: Settings = serde_json::from_str(r#"{"zoom":1.2}"#).unwrap();
        assert_eq!(old.card_text, CardText::Normal, "a file from before the setting existed");
        for (text, want) in [("smaller", CardText::Smaller), ("larger", CardText::Larger), ("normal", CardText::Normal), ("huge", CardText::Normal), ("", CardText::Normal)] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"card_text":"{text}"}}"#)).unwrap();
            assert_eq!(s.card_text, want, "{text:?}");
        }
        let json = serde_json::to_string(&Settings { card_text: CardText::Larger, ..Settings::default() }).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.card_text, CardText::Larger);
    }

    #[test]
    fn window_state_is_sanitised() {
        let ok = WindowState { x: Some(100.0), y: Some(50.0), width: 900.0, height: 700.0, maximized: false };
        assert_eq!(ok.sanitized(), ok);
        let bad = WindowState { x: Some(-32000.0), y: Some(-32000.0), width: 10.0, height: f32::NAN, maximized: true };
        let fixed = bad.sanitized();
        assert_eq!((fixed.x, fixed.y), (None, None));
        assert!(fixed.width >= WindowState::MIN_SIZE[0] && fixed.height >= WindowState::MIN_SIZE[1]);
        let half = WindowState { x: Some(5.0), y: None, ..ok }.sanitized();
        assert_eq!((half.x, half.y), (None, None));
        let old: Settings = serde_json::from_str(r#"{"zoom":1.2}"#).expect("old files still load");
        assert!(old.window.is_none() && old.test_size == 20);
        assert_eq!(old.ui, UiPrefs::default(), "files from before the screen choices existed still load");
    }

    #[test]
    fn every_screen_choice_survives_a_save() {
        let mut s = Settings::default();
        s.ui.notes_view = "list".into();
        s.ui.notes_section = "folder:Biology".into();
        s.ui.create_section = "cards".into();
        s.zoom = 1.25;
        s.accent = Accent::Lavender;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).expect("write")).expect("read");
        assert_eq!(back.ui, s.ui);
        assert_eq!(back.zoom, 1.25);
        // A file written by a newer version with extra fields still loads.
        let newer: Settings = serde_json::from_str(r#"{"ui":{"notes_view":"list","from_the_future":1}}"#).expect("unknown fields are ignored");
        assert_eq!(newer.ui.notes_view, "list");
    }

    #[test]
    fn locale_detection() {
        for (tag, want) in [
            ("de_DE.UTF-8", Language::German),
            ("es-MX", Language::Spanish),
            ("tr", Language::Turkish),
            ("fa-IR", Language::English),
            ("fr-FR", Language::English),
            ("", Language::English),
        ] {
            assert_eq!(Language::from_locale(tag), want, "{tag}");
        }
        // A saved Persian choice from an older version still loads.
        let old: Settings = serde_json::from_str(r#"{"language":"Persian"}"#).expect("old language loads");
        assert_eq!(old.language, Language::System);
    }
}
