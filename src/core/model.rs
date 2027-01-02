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

/// How cards come back for practice. A value this version does not know reads as `Funki`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Hash)]
pub enum Algorithm {
    /// Anki's classic scheduler (SM-2): growing intervals and an ease factor per card.
    Sm2,
    /// FSRS, the memory-model scheduler of recent Anki versions.
    Fsrs,
    /// Pass / Repeat rounds. No due dates: the learner chooses what to practise.
    #[default]
    #[serde(other)]
    Funki,
}

impl Algorithm {
    pub const ALL: [Algorithm; 3] = [Algorithm::Funki, Algorithm::Sm2, Algorithm::Fsrs];

    /// Whether cards have due dates under this method.
    pub fn is_scheduled(self) -> bool {
        self != Algorithm::Funki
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
    Periwinkle,
    Aqua,
    Sage,
    Lemon,
    Coral,
    Orchid,
}

impl Accent {
    /// In the order shown in Settings: cool colours, greens, warm colours, then pinks and purples.
    pub const ALL: [Accent; 11] = [
        Accent::Lavender,
        Accent::Periwinkle,
        Accent::Sky,
        Accent::Aqua,
        Accent::Mint,
        Accent::Sage,
        Accent::Lemon,
        Accent::Peach,
        Accent::Coral,
        Accent::Rose,
        Accent::Orchid,
    ];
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
    /// Pixels per point of the screen the window was on (1.0, 1.25, 2.0 ...), so the position can
    /// be turned back into pixels when the screens are checked at start-up.
    pub scale: Option<f32>,
}

impl Default for WindowState {
    fn default() -> Self {
        Self { x: None, y: None, width: 1120.0, height: 740.0, maximized: false, scale: None }
    }
}

impl WindowState {
    pub const MIN_SIZE: [f32; 2] = [340.0, 520.0];

    /// The state to save for a window seen by egui, whose points are scaled by Funki's zoom.
    /// Saved values are in the points the window is created with, which know nothing of the zoom:
    /// the size and position are multiplied by it, and rounded so they do not wobble by fractions.
    pub fn from_zoomed_points(zoom: f32, pos: Option<[f32; 2]>, size: [f32; 2], scale: Option<f32>) -> Self {
        let zoom = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
        let points = |v: f32| (v * zoom).round();
        Self { x: pos.map(|p| points(p[0])), y: pos.map(|p| points(p[1])), width: points(size[0]), height: points(size[1]), maximized: false, scale }
    }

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
        self.scale = self.scale.filter(|s| s.is_finite() && (0.5..=8.0).contains(s));
        if self.x.is_none() || self.y.is_none() {
            self.x = None;
            self.y = None;
        }
        self
    }

    /// Whether enough of the window's title bar lies on one of the screens (`screens` is the
    /// bounding box of all of them in pixels: left, top, right, bottom) for the learner to see and
    /// grab it. A window saved on a screen that has since been unplugged fails this, and is then
    /// opened where the system puts it instead of somewhere nobody can reach.
    pub fn reachable_on(&self, screens: [f32; 4]) -> bool {
        let (Some(x), Some(y)) = (self.x, self.y) else { return true };
        let scale = self.scale.unwrap_or(1.0);
        let [left, top, right, bottom] = screens;
        let (x0, y0) = (x * scale, y * scale);
        let x1 = x0 + self.width * scale;
        // At least 120 px of the title bar side by side with the screens, and the bar itself
        // above the bottom edge.
        let overlap = x1.min(right) - x0.max(left);
        overlap >= 120.0_f32.min(self.width * scale) && y0 >= top - 4.0 && y0 <= bottom - 40.0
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
    /// The side bar shows icons and names (true) or icons only (false). Kept until changed.
    pub sidebar_open: bool,
    /// Tests: taken as a strict exam (true) or as practice.
    pub test_exam: bool,
    pub test_style: super::quiz::AnswerStyle,
    /// Exam time limit in minutes; 0 for none.
    pub test_limit: u32,
    /// Exam pass mark in percent.
    pub test_pass: u8,
    /// How Retention checks are answered.
    pub retention_style: super::quiz::AnswerStyle,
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
            sidebar_open: true,
            test_exam: false,
            test_style: super::quiz::AnswerStyle::Choose,
            test_limit: 0,
            test_pass: 70,
            retention_style: super::quiz::AnswerStyle::Choose,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// The colour in the light theme, and in the dark theme too until one is chosen for it.
    pub accent: Accent,
    /// The colour chosen while the dark theme was showing; `None` follows `accent`. Each theme
    /// remembers its own colour, so switching themes brings back what was chosen there.
    pub accent_dark: Option<Accent>,
    pub language: Language,
    pub zoom: f32,
    pub card_text: CardText,
    pub autoplay_audio: bool,
    pub shuffle: bool,
    /// How cards come back for practice (see [`Algorithm`]).
    pub algorithm: Algorithm,
    /// New cards introduced per day by the scheduled methods; 0 introduces none.
    pub new_per_day: u16,
    /// FSRS: the share of cards you want to remember when they come back, in percent (70 to 97).
    pub retention: u8,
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
    /// "decks", "deck", "create", "tests", "retention", "stats", "tree" or "settings".
    pub last_screen: String,
    pub last_deck: Option<u64>,
    /// Test options: number of questions and the deck last tested.
    pub test_size: u32,
    pub test_deck: Option<u64>,
    /// Let tests ask about cards that have not been studied yet. Off by default: a test then asks
    /// only about studied cards (unstudied ones can still be wrong answers to choose from).
    pub test_unlearned: bool,
    pub ui: UiPrefs,
    /// Makes this learner's tree grow its own way; 0 until the tree is first shown.
    pub tree_seed: u64,
    /// Which installation last looked at this data (see `ui::data`); empty if never decided.
    pub install_id: String,
    /// A folder for daily full backups chosen by the learner; empty means off.
    pub backup_dir: String,
    /// The message of the day and the learner's own messages.
    pub daily: super::daily::Daily,
}

impl Settings {
    /// The colour for the light or the dark theme.
    pub fn accent_for(&self, dark: bool) -> Accent {
        if dark { self.accent_dark.unwrap_or(self.accent) } else { self.accent }
    }

    /// Choose the colour for the light or the dark theme, leaving the other theme's colour as it was.
    pub fn set_accent_for(&mut self, dark: bool, accent: Accent) {
        if dark {
            self.accent_dark = Some(accent);
        } else {
            // A dark theme that was following the light colour keeps following it only if it
            // never had a colour of its own; one that was chosen stays as it is.
            self.accent = accent;
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            accent: Accent::Lavender,
            accent_dark: None,
            language: Language::System,
            zoom: 1.0,
            card_text: CardText::Normal,
            autoplay_audio: true,
            shuffle: false,
            algorithm: Algorithm::Funki,
            new_per_day: 20,
            retention: 90,
            repeat_gap: 10,
            sound_effects: true,
            sound_volume: 70,
            hide_front_echo: true,
            study_goal: None,
            reduce_motion: false,
            window: None,
            last_screen: String::new(),
            last_deck: None,
            test_size: 20,
            test_unlearned: false,
            test_deck: None,
            ui: UiPrefs::default(),
            tree_seed: 0,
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
    fn the_window_keeps_its_size_over_many_starts_at_any_zoom() {
        // The window as the system sees it: 1200 x 800 in its own points, at 241, 157.
        let (real_w, real_h) = (1200.0_f32, 800.0_f32);
        for zoom in [0.95_f32, 1.0, 1.3, 0.8, 2.0] {
            let mut saved = WindowState::default();
            saved.width = real_w;
            saved.height = real_h;
            for start in 0..6 {
                // The window opens at the saved size; egui then reports it divided by the zoom.
                let (open_w, open_h) = (saved.width, saved.height);
                let seen = WindowState::from_zoomed_points(zoom, Some([241.0 / zoom, 157.0 / zoom]), [open_w / zoom, open_h / zoom], Some(1.0)).sanitized();
                assert_eq!((seen.width, seen.height), (real_w, real_h), "zoom {zoom}, start {start}");
                assert_eq!((seen.x, seen.y), (Some(241.0), Some(157.0)), "zoom {zoom}, start {start}");
                saved = seen;
            }
        }
        assert_eq!(WindowState::from_zoomed_points(f32::NAN, None, [900.0, 700.0], None).width, 900.0);
        assert_eq!(WindowState::from_zoomed_points(0.0, None, [900.0, 700.0], None).width, 900.0);
    }

    #[test]
    fn a_window_saved_on_an_unplugged_screen_is_not_restored_out_of_reach() {
        let one_screen = [0.0, 0.0, 1920.0, 1080.0];
        let at = |x: f32, y: f32| WindowState { x: Some(x), y: Some(y), width: 1000.0, height: 700.0, ..Default::default() };
        assert!(at(100.0, 50.0).reachable_on(one_screen));
        assert!(!at(2400.0, 100.0).reachable_on(one_screen), "it was on a second screen to the right");
        assert!(!at(-1800.0, 100.0).reachable_on(one_screen), "or one to the left");
        assert!(!at(100.0, 1075.0).reachable_on(one_screen), "title bar below the bottom edge");
        assert!(at(1850.0 - 120.0, 100.0).reachable_on(one_screen), "partly off the side is fine");
        assert!(at(-1800.0, 100.0).reachable_on([-1920.0, 0.0, 1920.0, 1080.0]), "the left screen is plugged in");
        // Positions are points; a 200% screen has twice as many pixels.
        let hidpi = WindowState { scale: Some(2.0), ..at(1500.0, 100.0) };
        assert!(!hidpi.reachable_on(one_screen));
        assert!(WindowState { x: None, y: None, ..at(0.0, 0.0) }.reachable_on(one_screen), "no position, nothing to check");
    }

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
        let ok = WindowState { x: Some(100.0), y: Some(50.0), width: 900.0, height: 700.0, maximized: false, scale: Some(1.0) };
        assert_eq!(ok.sanitized(), ok);
        let bad = WindowState { x: Some(-32000.0), y: Some(-32000.0), width: 10.0, height: f32::NAN, maximized: true, scale: Some(f32::NAN) };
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
    fn each_theme_remembers_its_own_colour() {
        let mut s = Settings::default();
        // Nothing chosen for the dark theme: it follows the light one.
        s.set_accent_for(false, Accent::Rose);
        assert_eq!((s.accent_for(false), s.accent_for(true)), (Accent::Rose, Accent::Rose));
        // A colour chosen in the dark theme stays there, and the light theme keeps its own.
        s.set_accent_for(true, Accent::Aqua);
        assert_eq!((s.accent_for(false), s.accent_for(true)), (Accent::Rose, Accent::Aqua));
        s.set_accent_for(false, Accent::Sage);
        assert_eq!((s.accent_for(false), s.accent_for(true)), (Accent::Sage, Accent::Aqua));
        // Both survive a save, and files from before this existed still load.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).expect("write")).expect("read");
        assert_eq!((back.accent_for(false), back.accent_for(true)), (Accent::Sage, Accent::Aqua));
        let old: Settings = serde_json::from_str(r#"{"accent":"Peach"}"#).expect("old file");
        assert_eq!((old.accent_for(false), old.accent_for(true)), (Accent::Peach, Accent::Peach));
        // A colour name this version does not know cannot be read; every name written now can.
        for a in Accent::ALL {
            let json = serde_json::to_string(&a).expect("write");
            assert_eq!(serde_json::from_str::<Accent>(&json).expect("read"), a);
        }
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
