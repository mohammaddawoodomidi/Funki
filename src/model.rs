//! Core data model: decks, cards, notes and their scheduling state.
//!
//! Card text convention (so that Anki round-tripping stays lossless-enough):
//!  * `front` / `back` are plain text with `\n` newlines.
//!  * Media is referenced inline as `[img:filename]` and `[sound:filename]`
//!    (the Anki importer/exporter converts from/to `<img src>` and `[sound:..]`).
//!  * All new fields use `#[serde(default)]` so old files keep loading after upgrades.

use chrono::Datelike;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const FORMAT_VERSION: u32 = 1;
const MAX_NAME_CHARS: usize = 120;

/// A calendar day as "days since 0001-01-01" in the user's *local* timezone.
/// Using local days means "due today" matches what the user sees on their clock.
pub type DayNum = i32;

pub fn today() -> DayNum {
    chrono::Local::now().date_naive().num_days_from_ce()
}

/// Seconds since the Unix epoch (0 if the clock is before 1970).
pub fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Collapse whitespace, trim and cap length. Never returns an empty string.
pub fn normalize_name(raw: &str, fallback: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let capped: String = collapsed.chars().take(MAX_NAME_CHARS).collect();
    if capped.is_empty() {
        fallback.to_string()
    } else {
        capped
    }
}

// ---------------------------------------------------------------------------------------------
// Scheduling state
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Schedule {
    /// 0 = never passed yet; otherwise 1-based position on the interval ladder.
    pub step: u8,
    /// Day the card is next due. `None` means the card is still new.
    pub due: Option<DayNum>,
    /// Day the card was first studied (used to enforce the daily new-card limit).
    pub first_seen: Option<DayNum>,
    pub last_review: Option<DayNum>,
    /// Number of completed passes.
    pub reps: u32,
    /// Number of sessions in which the card needed at least one "Repeat".
    pub lapses: u32,
}

impl Schedule {
    pub fn is_new(&self) -> bool {
        self.due.is_none()
    }
    pub fn is_due(&self, today: DayNum) -> bool {
        matches!(self.due, Some(d) if d <= today)
    }
}

// ---------------------------------------------------------------------------------------------
// Cards and decks
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: Uuid,
    pub front: String,
    pub back: String,
    pub tags: Vec<String>,
    pub schedule: Schedule,
    pub created: i64,
    pub modified: i64,
    /// The note this card was extracted from, if any.
    pub source_note: Option<Uuid>,
    /// Anki note GUID, kept so re-importing an updated deck can merge instead of duplicate.
    pub anki_guid: Option<String>,
}

impl Default for Card {
    fn default() -> Self {
        let now = now_ts();
        Card {
            id: Uuid::new_v4(),
            front: String::new(),
            back: String::new(),
            tags: Vec::new(),
            schedule: Schedule::default(),
            created: now,
            modified: now,
            source_note: None,
            anki_guid: None,
        }
    }
}

impl Card {
    pub fn new(front: impl Into<String>, back: impl Into<String>) -> Self {
        Card { front: front.into(), back: back.into(), ..Default::default() }
    }

    /// A card can only be studied if it has something on the front to click.
    pub fn is_studyable(&self) -> bool {
        !self.front.trim().is_empty()
    }

    pub fn touch(&mut self) {
        self.modified = now_ts();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeckStats {
    pub total: usize,
    pub new: usize,
    pub due: usize,
    /// Cards that have been passed at least once and are not due today.
    pub learned: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Deck {
    pub format_version: u32,
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub created: i64,
    pub modified: i64,
    /// Sub-folder of the app's `media/` directory holding this deck's images/audio.
    pub media_dir: Option<String>,
    pub cards: Vec<Card>,
}

impl Default for Deck {
    fn default() -> Self {
        let now = now_ts();
        Deck {
            format_version: FORMAT_VERSION,
            id: Uuid::new_v4(),
            name: "Untitled deck".into(),
            description: String::new(),
            created: now,
            modified: now,
            media_dir: None,
            cards: Vec::new(),
        }
    }
}

impl Deck {
    pub fn new(name: &str) -> Self {
        Deck { name: normalize_name(name, "Untitled deck"), ..Default::default() }
    }

    pub fn touch(&mut self) {
        self.modified = now_ts();
    }

    pub fn card(&self, id: Uuid) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn card_mut(&mut self, id: Uuid) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.id == id)
    }

    pub fn remove_card(&mut self, id: Uuid) -> Option<Card> {
        let pos = self.cards.iter().position(|c| c.id == id)?;
        self.touch();
        Some(self.cards.remove(pos))
    }

    /// (cards studied at least once, cards on the 30-day rung or higher).
    pub fn introduced_mature(&self) -> (usize, usize) {
        let mut introduced = 0;
        let mut mature = 0;
        for c in &self.cards {
            if !c.schedule.is_new() {
                introduced += 1;
                if c.schedule.step >= 5 {
                    mature += 1;
                }
            }
        }
        (introduced, mature)
    }

    pub fn stats(&self, today: DayNum) -> DeckStats {
        let mut s = DeckStats { total: self.cards.len(), ..Default::default() };
        for c in &self.cards {
            if c.schedule.is_new() {
                s.new += 1;
            } else if c.schedule.is_due(today) {
                s.due += 1;
            } else {
                s.learned += 1;
            }
        }
        s
    }
}

// ---------------------------------------------------------------------------------------------
// Notes (free-form notetaking area; deliberately separate from flashcards)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub format_version: u32,
    pub id: Uuid,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub created: i64,
    pub modified: i64,
}

impl Default for Note {
    fn default() -> Self {
        let now = now_ts();
        Note {
            format_version: FORMAT_VERSION,
            id: Uuid::new_v4(),
            title: String::new(),
            body: String::new(),
            tags: Vec::new(),
            pinned: false,
            created: now,
            modified: now,
        }
    }
}

impl Note {
    pub fn touch(&mut self) {
        self.modified = now_ts();
    }

    /// Title for lists: the title, else the first non-empty body line, else "Untitled note".
    pub fn display_title(&self) -> String {
        let t = self.title.trim();
        if !t.is_empty() {
            return t.to_string();
        }
        self.body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(|l| l.chars().take(60).collect())
            .unwrap_or_else(|| "Untitled note".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_name_handles_edge_cases() {
        assert_eq!(normalize_name("   ", "Fallback"), "Fallback");
        assert_eq!(normalize_name("  a   b\t c ", "x"), "a b c");
        assert_eq!(normalize_name(&"é".repeat(500), "x").chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn note_title_falls_back_to_first_line() {
        let mut n = Note::default();
        assert_eq!(n.display_title(), "Untitled note");
        n.body = "\n\n  Hello world \nmore".into();
        assert_eq!(n.display_title(), "Hello world");
        n.title = "Real".into();
        assert_eq!(n.display_title(), "Real");
    }

    #[test]
    fn old_files_with_missing_fields_still_load() {
        let json = r#"{"id":"67e55044-10b1-426f-9247-bb680e5fe0c8","name":"Old","cards":[{"front":"a","back":"b"}]}"#;
        let d: Deck = serde_json::from_str(json).unwrap();
        assert_eq!(d.cards.len(), 1);
        assert!(d.cards[0].schedule.is_new());
    }

    #[test]
    fn stats_split_new_due_learned() {
        let mut d = Deck::new("t");
        d.cards.push(Card::new("a", "b"));
        let mut due = Card::new("c", "d");
        due.schedule.due = Some(10);
        let mut later = Card::new("e", "f");
        later.schedule.due = Some(20);
        d.cards.push(due);
        d.cards.push(later);
        assert_eq!(d.stats(10), DeckStats { total: 3, new: 1, due: 1, learned: 1 });
    }
}
