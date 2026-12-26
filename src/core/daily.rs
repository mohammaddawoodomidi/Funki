// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The message of the day: one short, encouraging sentence per day, taken from the messages
//! that come with Funki and from the ones the learner wrote.
//!
//! A day's pick is remembered, so the message stays the same all day however often the app is
//! opened or the list is edited. Every message is shown once before any repeats.

use serde::{Deserialize, Serialize};

/// Longest message, in characters.
pub const MAX_LEN: usize = 200;
/// Most messages a learner can keep (a safety net for the settings file, not a target).
pub const MAX_CUSTOM: usize = 1000;
/// How many messages come with Funki (their texts are in the language tables, `daily.0` and up).
pub const BUILT_IN: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: u64,
    pub text: String,
}

/// Which message a day shows: `b:N` is a built-in one, `c:N` one of the learner's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub day: i32,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Empty,
    TooLong,
    Duplicate,
    Full,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Daily {
    /// Show the message on the Flashcards tab.
    pub show: bool,
    /// Mix in the messages that come with Funki.
    pub built_in: bool,
    pub custom: Vec<Message>,
    next_id: u64,
    pick: Option<Pick>,
    /// Messages already shown in this round (a round ends when all have been shown).
    used: Vec<String>,
}

impl Default for Daily {
    fn default() -> Self {
        Self { show: true, built_in: true, custom: Vec::new(), next_id: 1, pick: None, used: Vec::new() }
    }
}

/// One line of plain text: whitespace (including line breaks) becomes single spaces, and
/// control characters and the invisible marks that can reorder text are dropped.
pub fn clean(text: &str) -> Result<String, Problem> {
    let kept: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{fffd}'))
        .collect();
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        Err(Problem::Empty)
    } else if line.chars().count() > MAX_LEN {
        Err(Problem::TooLong)
    } else {
        Ok(line)
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Mixes a day number and the learner's seed into a number with no visible pattern.
fn scramble(day: i32, seed: u64) -> u64 {
    let mut x = (day as i64 as u64) ^ seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

impl Daily {
    pub fn add(&mut self, text: &str) -> Result<u64, Problem> {
        let text = clean(text)?;
        if self.custom.len() >= MAX_CUSTOM {
            return Err(Problem::Full);
        }
        if self.custom.iter().any(|m| same(&m.text, &text)) {
            return Err(Problem::Duplicate);
        }
        let id = self.fresh_id();
        self.custom.push(Message { id, text });
        Ok(id)
    }

    pub fn edit(&mut self, id: u64, text: &str) -> Result<(), Problem> {
        let text = clean(text)?;
        if self.custom.iter().any(|m| m.id != id && same(&m.text, &text)) {
            return Err(Problem::Duplicate);
        }
        self.custom.iter_mut().find(|m| m.id == id).map(|m| m.text = text).ok_or(Problem::Missing)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.custom.len();
        self.custom.retain(|m| m.id != id);
        before != self.custom.len()
    }

    pub fn text_of(&self, id: u64) -> Option<&str> {
        self.custom.iter().find(|m| m.id == id).map(|m| m.text.as_str())
    }

    fn fresh_id(&mut self) -> u64 {
        // Ids are never reused, and a damaged counter cannot hand out one that is taken.
        let taken = self.custom.iter().map(|m| m.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(taken + 1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Everything that can be shown now.
    fn pool(&self) -> Vec<String> {
        let mut pool: Vec<String> = Vec::new();
        if self.built_in {
            pool.extend((0..BUILT_IN).map(|i| format!("b:{i}")));
        }
        pool.extend(self.custom.iter().map(|m| format!("c:{}", m.id)));
        pool
    }

    /// Repairs what a damaged or hand-edited settings file could contain.
    pub fn sanitize(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.custom.retain(|m| seen.insert(m.id));
        for m in &mut self.custom {
            m.text = clean(&m.text).unwrap_or_default();
        }
        self.custom.retain(|m| !m.text.is_empty());
        self.custom.truncate(MAX_CUSTOM);
        self.next_id = self.next_id.max(self.custom.iter().map(|m| m.id).max().unwrap_or(0) + 1);
        self.used.truncate(MAX_CUSTOM + BUILT_IN);
    }

    /// The key of the message for `day`, choosing one if the day has none yet. `None` when there
    /// is nothing to show (no built-in messages and none of the learner's own). The second value
    /// says whether anything had to be saved.
    pub fn today(&mut self, day: i32, seed: u64) -> (Option<String>, bool) {
        let pool = self.pool();
        if pool.is_empty() {
            let changed = self.pick.take().is_some();
            return (None, changed);
        }
        if let Some(p) = &self.pick
            && p.day == day
            && pool.contains(&p.key)
        {
            return (Some(p.key.clone()), false);
        }
        // Forget what no longer exists, and start a new round when everything has been shown.
        self.used.retain(|k| pool.contains(k));
        let latest = self.pick.as_ref().map(|p| p.key.clone());
        let mut fresh: Vec<&String> = pool.iter().filter(|k| !self.used.contains(k)).collect();
        if fresh.is_empty() {
            self.used.clear();
            fresh = pool.iter().filter(|k| pool.len() < 2 || Some(*k) != latest.as_ref()).collect();
        }
        let key = fresh[(scramble(day, seed) % fresh.len() as u64) as usize].clone();
        self.used.push(key.clone());
        self.pick = Some(Pick { day, key: key.clone() });
        (Some(key), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cleaned_and_checked() {
        assert_eq!(clean("  Keep\n going\t now  "), Ok("Keep going now".to_owned()));
        assert_eq!(clean(" \n\t "), Err(Problem::Empty));
        assert_eq!(clean("\u{202e}evil\u{2066}"), Ok("evil".to_owned()), "text-reordering marks are dropped");
        assert_eq!(clean("a\u{0}b\u{7}c"), Ok("abc".to_owned()));
        assert_eq!(clean(&"x".repeat(MAX_LEN)).map(|s| s.len()), Ok(MAX_LEN));
        assert_eq!(clean(&"x".repeat(MAX_LEN + 1)), Err(Problem::TooLong));
        // Length counts characters, not bytes.
        assert!(clean(&"é".repeat(MAX_LEN)).is_ok());
        // Languages written right to left, joiners and emoji survive.
        assert_eq!(clean("به پیش! 🌱"), Ok("به پیش! 🌱".to_owned()));
        assert_eq!(clean("می\u{200c}خواهم"), Ok("می\u{200c}خواهم".to_owned()));
    }

    #[test]
    fn messages_can_be_added_edited_and_removed() {
        let mut d = Daily::default();
        let a = d.add("Go on").expect("add");
        assert_eq!(d.add("go ON"), Err(Problem::Duplicate), "case does not make a new message");
        let b = d.add("Stay curious").expect("add");
        assert_eq!(d.edit(b, "GO on"), Err(Problem::Duplicate));
        assert_eq!(d.edit(b, "Stay kind"), Ok(()));
        assert_eq!(d.edit(b, "Go on"), Err(Problem::Duplicate));
        assert_eq!(d.edit(a, "Go on!"), Ok(()));
        assert_eq!(d.edit(99, "x"), Err(Problem::Missing));
        assert!(d.remove(a));
        assert!(!d.remove(a));
        // An id is never handed out twice, even after deleting the newest message.
        assert!(d.remove(b));
        let c = d.add("Again").expect("add");
        assert!(c > b);
    }

    #[test]
    fn the_list_has_a_limit() {
        let mut d = Daily::default();
        for i in 0..MAX_CUSTOM {
            d.add(&format!("message {i}")).expect("room");
        }
        assert_eq!(d.add("one more"), Err(Problem::Full));
    }

    #[test]
    fn a_day_keeps_its_message_however_often_it_is_asked() {
        let mut d = Daily::default();
        let (first, saved) = d.today(1000, 7);
        assert!(saved);
        for _ in 0..5 {
            assert_eq!(d.today(1000, 7), (first.clone(), false));
        }
        // Adding or editing messages does not change today's pick.
        d.add("Mine").expect("add");
        assert_eq!(d.today(1000, 7).0, first);
        // A new day picks again.
        assert!(d.today(1001, 7).1);
    }

    #[test]
    fn every_message_is_shown_before_any_repeats() {
        let mut d = Daily::default();
        d.add("Mine").expect("add");
        let total = BUILT_IN + 1;
        let mut seen = std::collections::HashSet::new();
        for day in 0..total as i32 {
            let key = d.today(20_000 + day, 3).0.expect("a message");
            assert!(seen.insert(key), "repeated before the round ended (day {day})");
        }
        // The next round starts, and it never repeats the previous day's message straight away.
        let last = d.today(20_000 + total as i32 - 1, 3).0;
        let next = d.today(20_000 + total as i32, 3).0;
        assert_ne!(next, last);
    }

    #[test]
    fn a_deleted_pick_is_replaced_and_the_clock_going_back_is_harmless() {
        let mut d = Daily { built_in: false, ..Daily::default() };
        let a = d.add("One").expect("add");
        let b = d.add("Two").expect("add");
        let key = d.today(50, 1).0.expect("pick");
        let picked = if key == format!("c:{a}") { a } else { b };
        d.remove(picked);
        let again = d.today(50, 1).0.expect("replacement");
        assert_ne!(again, format!("c:{picked}"));
        // The date goes backwards (clock changed): a message is chosen for that day, no panic.
        assert!(d.today(10, 1).0.is_some());
        // Negative or huge day numbers are fine too.
        assert!(d.today(i32::MIN, u64::MAX).0.is_some());
        assert!(d.today(i32::MAX, 0).0.is_some());
    }

    #[test]
    fn nothing_to_show_is_reported_not_invented() {
        let mut d = Daily { built_in: false, ..Daily::default() };
        assert_eq!(d.today(5, 1), (None, false));
        d.add("Only mine").expect("add");
        let (key, _) = d.today(5, 1);
        assert!(key.is_some());
        let id = d.custom[0].id;
        d.remove(id);
        assert_eq!(d.today(5, 1), (None, true), "the stale pick is forgotten");
        // One message only: it is shown every day.
        d.add("Solo").expect("add");
        assert!(d.today(6, 1).0.is_some() && d.today(7, 1).0.is_some() && d.today(8, 1).0.is_some());
    }

    #[test]
    fn a_damaged_list_is_repaired() {
        let json = r#"{"show":true,"built_in":false,"custom":[{"id":4,"text":"  ok  "},{"id":4,"text":"twin id"},{"id":5,"text":"   "},{"id":6,"text":"fine"}],"next_id":0,"pick":{"day":3,"key":"c:5"},"used":["zzz"]}"#;
        let mut d: Daily = serde_json::from_str(json).expect("parse");
        d.sanitize();
        assert_eq!(d.custom.iter().map(|m| (m.id, m.text.as_str())).collect::<Vec<_>>(), vec![(4, "ok"), (6, "fine")]);
        let id = d.add("new").expect("add");
        assert!(id > 6);
        let (key, _) = d.today(3, 1);
        assert_ne!(key.as_deref(), Some("c:5"), "a pick that points at nothing is replaced");
        // Missing fields and old files use the defaults.
        let d: Daily = serde_json::from_str("{}").expect("parse");
        assert!(d.show && d.built_in && d.custom.is_empty());
    }
}
