// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Learning milestones: how many different cards the learner has really learned, and the five
//! labels earned along the way. The Progress Tree grows from the same count.
//!
//! The count lives in its own small file (`milestones.json`), apart from study progress, so
//! resetting a deck or deleting cards never lowers it. A card is credited once, and only for a
//! genuine pass: the card was turned over, it stayed on screen for a moment, it is not a copy of
//! a card already credited, the learner has been studying long enough to have seen that many
//! cards today, and the system clock did not go backwards. Every record is chained to the one
//! before it, so a hand-edited file is noticed and the records after the edit are ignored.
//!
//! This is a local, offline app: nothing here can stop someone who is determined to rewrite
//! their own files. The aim is to make the top label impossible to reach by accident, by
//! clicking through cards, or by simple tricks such as bulk-made cards or changing the date.

use super::model::now_ms;
use super::store::{self, LoadError};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::path::Path;

/// Cards needed for each label, lowest first.
pub const THRESHOLDS: [u32; 5] = [500, 1_000, 2_000, 3_500, 5_000];
/// The count at which the Progress Tree is fully grown.
pub const FULL_TREE: u32 = 5_000;

/// A pass counts only if the card stayed on screen this long.
pub const MIN_DWELL_MS: i64 = 1_500;
/// At most one new card per this many seconds of study time that day (plus a small allowance).
pub const SECONDS_PER_CARD: u32 = 4;
const ALLOWANCE: u32 = 5;
/// No matter how long the learner studies, this many new cards count per day.
pub const DAILY_CAP: u32 = 250;
/// How far the clock may jump back (for example daylight-saving changes) before credit pauses.
const CLOCK_SLACK_MS: i64 = 6 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Entry(u32, u32, i32, u32);

impl Entry {
    fn id(self) -> u32 {
        self.0
    }
    fn content(self) -> u32 {
        self.1
    }
    fn day(self) -> i32 {
        self.2
    }
    fn chain(self) -> u32 {
        self.3
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    entries: Vec<Entry>,
    last_ms: i64,
    resets: u32,
}

/// Why a pass did not add to the count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skipped {
    /// The card was not turned over before it was passed.
    NotRevealed,
    /// Passed too quickly to have been read.
    TooFast,
    /// This card, or one with the same text, has already been credited.
    Counted,
    /// The card has hardly any text.
    TooShort,
    /// Today's limit (by time studied, or the daily maximum) is used up.
    DailyLimit,
    /// The system clock is earlier than a previous record.
    ClockBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credit {
    /// Counted. `label` is the index of a label this card just earned.
    Counted { label: Option<usize> },
    Skipped(Skipped),
}

/// What the learner did on this pass.
#[derive(Debug, Clone, Copy)]
pub struct Pass<'a> {
    pub guid: &'a str,
    pub ord: u32,
    pub front: &'a str,
    pub back: &'a str,
    pub dwell_ms: i64,
    pub revealed: bool,
    pub now_ms: i64,
    pub day: i32,
    /// Study time recorded so far today, in seconds.
    pub seconds_today: u32,
}

#[derive(Debug, Default)]
pub struct Milestones {
    entries: Vec<Entry>,
    ids: HashSet<u32>,
    contents: HashSet<u32>,
    last_ms: i64,
    resets: u32,
    /// The card credited most recently, so undoing that pass can take the credit back.
    last_card: Option<u64>,
    dirty: bool,
}

/// Kept after a reset so the learner can undo it.
pub struct Backup(Stored);

fn digest(parts: &[&[u8]]) -> u32 {
    let mut h = Sha1::new();
    for p in parts {
        h.update((p.len() as u32).to_le_bytes());
        h.update(p);
    }
    let out = h.finalize();
    u32::from_le_bytes([out[0], out[1], out[2], out[3]])
}

fn link(previous: u32, id: u32, content: u32, day: i32) -> u32 {
    digest(&[&previous.to_le_bytes(), &id.to_le_bytes(), &content.to_le_bytes(), &day.to_le_bytes(), b"funki-milestones"])
}

/// The text of a card side with markup, case and spacing removed, for spotting copies.
fn normalised(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if in_tag => {}
            c if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.extend(c.to_lowercase()),
        }
    }
    out.trim().to_owned()
}

impl Milestones {
    pub fn load(root: &Path, warnings: &mut Vec<String>) -> Result<Self, LoadError> {
        let stored: Stored = store::load_json(&root.join("milestones.json"), warnings)?.unwrap_or_default();
        let mut me = Milestones { last_ms: stored.last_ms, resets: stored.resets, ..Default::default() };
        let mut previous = 0;
        for entry in stored.entries {
            let expected = link(previous, entry.id(), entry.content(), entry.day());
            if entry.chain() != expected || self_has(&me, entry) {
                warnings.push("Some milestone records didn't match and were ignored.".to_owned());
                me.dirty = true;
                break;
            }
            previous = entry.chain();
            me.ids.insert(entry.id());
            me.contents.insert(entry.content());
            me.entries.push(entry);
        }
        Ok(me)
    }

    pub fn save(&mut self, root: &Path) -> std::io::Result<()> {
        let stored = Stored { entries: self.entries.clone(), last_ms: self.last_ms, resets: self.resets };
        store::save_json(&root.join("milestones.json"), &stored)?;
        self.dirty = false;
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Cards learned so far.
    pub fn count(&self) -> u32 {
        self.entries.len() as u32
    }

    pub fn resets(&self) -> u32 {
        self.resets
    }

    /// Index (0 to 4) of the highest label earned, if any.
    pub fn label(&self) -> Option<usize> {
        label_for(self.count())
    }

    /// New cards credited on `day`.
    pub fn credited_on(&self, day: i32) -> u32 {
        self.entries.iter().rev().take_while(|e| e.day() >= day).filter(|e| e.day() == day).count() as u32
    }

    /// The most cards that may be credited on a day when `seconds` were studied.
    pub fn allowed_today(seconds: u32) -> u32 {
        (ALLOWANCE + seconds / SECONDS_PER_CARD).min(DAILY_CAP)
    }

    pub fn credit(&mut self, card: u64, pass: &Pass) -> Credit {
        if !pass.revealed {
            return Credit::Skipped(Skipped::NotRevealed);
        }
        if pass.dwell_ms < MIN_DWELL_MS {
            return Credit::Skipped(Skipped::TooFast);
        }
        let newest_day = self.entries.last().map_or(i32::MIN, |e| e.day());
        if pass.now_ms + CLOCK_SLACK_MS < self.last_ms || pass.day < newest_day {
            return Credit::Skipped(Skipped::ClockBack);
        }
        let (front, back) = (normalised(pass.front), normalised(pass.back));
        let (front, back) = if front.is_empty() || back.is_empty() { (pass.front.trim().to_lowercase(), pass.back.trim().to_lowercase()) } else { (front, back) };
        if front.is_empty() || back.is_empty() || front == back || front.chars().count() + back.chars().count() < 3 {
            return Credit::Skipped(Skipped::TooShort);
        }
        let id = digest(&[pass.guid.as_bytes(), &pass.ord.to_le_bytes()]);
        let content = digest(&[front.as_bytes(), back.as_bytes()]);
        if self.ids.contains(&id) || self.contents.contains(&content) {
            return Credit::Skipped(Skipped::Counted);
        }
        if self.credited_on(pass.day) >= Self::allowed_today(pass.seconds_today) {
            return Credit::Skipped(Skipped::DailyLimit);
        }
        let before = self.label();
        let previous = self.entries.last().map_or(0, |e| e.chain());
        self.entries.push(Entry(id, content, pass.day, link(previous, id, content, pass.day)));
        self.ids.insert(id);
        self.contents.insert(content);
        self.last_ms = self.last_ms.max(pass.now_ms);
        self.last_card = Some(card);
        self.dirty = true;
        let after = self.label();
        Credit::Counted { label: if after > before { after } else { None } }
    }

    /// Takes back the credit of the pass that was just undone.
    pub fn revoke(&mut self, card: u64) -> bool {
        if self.last_card != Some(card) {
            return false;
        }
        self.last_card = None;
        let Some(entry) = self.entries.pop() else { return false };
        self.ids.remove(&entry.id());
        self.contents.remove(&entry.content());
        self.dirty = true;
        true
    }

    /// Forgets all milestones. Returns what is needed to undo it.
    pub fn reset(&mut self) -> Backup {
        let old = Stored { entries: std::mem::take(&mut self.entries), last_ms: self.last_ms, resets: self.resets };
        self.ids.clear();
        self.contents.clear();
        self.last_card = None;
        self.resets = self.resets.saturating_add(1);
        self.dirty = true;
        Backup(old)
    }

    pub fn restore(&mut self, backup: Backup) {
        let Stored { entries, last_ms, resets } = backup.0;
        self.ids = entries.iter().map(|e| e.id()).collect();
        self.contents = entries.iter().map(|e| e.content()).collect();
        self.entries = entries;
        self.last_ms = self.last_ms.max(last_ms);
        self.resets = resets;
        self.last_card = None;
        self.dirty = true;
    }

    /// Development builds only: fill the ledger with `n` made-up cards, spread over earlier days.
    #[cfg(feature = "dev")]
    pub fn dev_fill(&mut self, n: u32, today: i32) {
        self.entries.clear();
        self.ids.clear();
        self.contents.clear();
        let mut previous = 0;
        for k in 0..n {
            let day = today - ((n - 1 - k) / 40) as i32;
            let (id, content) = (digest(&[b"dev-id", &k.to_le_bytes()]), digest(&[b"dev-content", &k.to_le_bytes()]));
            let chain = link(previous, id, content, day);
            self.entries.push(Entry(id, content, day, chain));
            self.ids.insert(id);
            self.contents.insert(content);
            previous = chain;
        }
        self.last_ms = now_ms();
        self.dirty = true;
    }

    /// Timestamp of the last credit, for display.
    pub fn last_credit_ms(&self) -> i64 {
        self.last_ms
    }

    /// Cards learned in each of the last `days` days up to and including `today`, oldest first.
    pub fn recent(&self, today: i32, days: usize) -> Vec<u32> {
        let mut out = vec![0; days];
        for e in self.entries.iter().rev() {
            let age = today - e.day();
            if age >= days as i32 {
                break;
            }
            if age >= 0 {
                out[days - 1 - age as usize] += 1;
            }
        }
        out
    }
}

fn self_has(me: &Milestones, entry: Entry) -> bool {
    me.ids.contains(&entry.id()) || me.contents.contains(&entry.content())
}

/// Index of the highest label reached with `count` cards.
pub fn label_for(count: u32) -> Option<usize> {
    THRESHOLDS.iter().rposition(|&t| count >= t)
}

/// The next label to aim for, as (index, cards still needed).
pub fn next_label(count: u32) -> Option<(usize, u32)> {
    THRESHOLDS.iter().position(|&t| count < t).map(|i| (i, THRESHOLDS[i] - count))
}

/// The time the file was last changed, as a convenience for tests and callers.
pub fn stamp() -> i64 {
    now_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass<'a>(guid: &'a str, front: &'a str, back: &'a str, day: i32, seconds: u32) -> Pass<'a> {
        Pass { guid, ord: 0, front, back, dwell_ms: 3_000, revealed: true, now_ms: 1_000_000 + i64::from(day) * 86_400_000, day, seconds_today: seconds }
    }

    #[test]
    fn labels_follow_the_thresholds() {
        assert_eq!(label_for(0), None);
        assert_eq!(label_for(499), None);
        assert_eq!(label_for(500), Some(0));
        assert_eq!(label_for(1_999), Some(1));
        assert_eq!(label_for(4_999), Some(3));
        assert_eq!(label_for(5_000), Some(4));
        assert_eq!(label_for(50_000), Some(4));
        assert_eq!(next_label(0), Some((0, 500)));
        assert_eq!(next_label(5_000), None);
    }

    #[test]
    fn a_genuine_pass_counts_once() {
        let mut m = Milestones::default();
        assert_eq!(m.credit(1, &pass("g1", "der Apfel", "apple", 10, 60)), Credit::Counted { label: None });
        assert_eq!(m.count(), 1);
        // Same card again, and a different card with the same text.
        assert_eq!(m.credit(1, &pass("g1", "der Apfel", "apple", 10, 60)), Credit::Skipped(Skipped::Counted));
        assert_eq!(m.credit(2, &pass("g2", "Der  APFEL", "<b>apple</b>", 10, 60)), Credit::Skipped(Skipped::Counted));
        assert_eq!(m.count(), 1);
    }

    #[test]
    fn clicking_through_does_not_count() {
        let mut m = Milestones::default();
        let mut p = pass("a", "one", "eins", 10, 60);
        p.revealed = false;
        assert_eq!(m.credit(1, &p), Credit::Skipped(Skipped::NotRevealed));
        p.revealed = true;
        p.dwell_ms = 200;
        assert_eq!(m.credit(1, &p), Credit::Skipped(Skipped::TooFast));
        assert_eq!(m.count(), 0);
    }

    #[test]
    fn near_empty_cards_do_not_count() {
        let mut m = Milestones::default();
        assert_eq!(m.credit(1, &pass("a", "x", "x", 10, 60)), Credit::Skipped(Skipped::TooShort));
        assert_eq!(m.credit(2, &pass("b", "", "answer", 10, 60)), Credit::Skipped(Skipped::TooShort));
        assert_eq!(m.credit(3, &pass("c", "a", "b", 10, 60)), Credit::Skipped(Skipped::TooShort));
        assert_eq!(m.credit(4, &pass("d", "<img src=\"a.png\">", "cat", 10, 60)), Credit::Counted { label: None });
    }

    #[test]
    fn the_pace_is_limited_by_time_studied() {
        let mut m = Milestones::default();
        // 40 seconds of study allows 5 + 10 = 15 cards.
        let mut counted = 0;
        for n in 0..40 {
            let (g, f) = (format!("g{n}"), format!("front {n}"));
            if matches!(m.credit(n, &pass(&g, &f, "back", 10, 40)), Credit::Counted { .. }) {
                counted += 1;
            }
        }
        assert_eq!(counted, 15);
        // The next day starts fresh, but never beyond the daily maximum.
        let mut counted = 0;
        for n in 100..1_000 {
            let (g, f) = (format!("g{n}"), format!("front {n}"));
            if matches!(m.credit(n, &pass(&g, &f, "back", 11, 100_000)), Credit::Counted { .. }) {
                counted += 1;
            }
        }
        assert_eq!(counted, DAILY_CAP);
    }

    #[test]
    fn a_clock_set_back_earns_nothing() {
        let mut m = Milestones::default();
        assert!(matches!(m.credit(1, &pass("a", "front", "back", 50, 100)), Credit::Counted { .. }));
        assert_eq!(m.credit(2, &pass("b", "front2", "back2", 40, 100)), Credit::Skipped(Skipped::ClockBack));
        // The same day with a clock a few hours earlier (daylight saving) is fine.
        let mut p = pass("c", "front3", "back3", 50, 100);
        p.now_ms -= 2 * 60 * 60 * 1000;
        assert!(matches!(m.credit(3, &p), Credit::Counted { .. }));
    }

    #[test]
    fn undo_takes_back_only_the_latest_credit() {
        let mut m = Milestones::default();
        m.credit(1, &pass("a", "front", "back", 10, 100));
        m.credit(2, &pass("b", "front2", "back2", 10, 100));
        assert!(!m.revoke(1), "an older card's credit stays");
        assert!(m.revoke(2));
        assert_eq!(m.count(), 1);
        // The card can be credited again after undoing.
        assert!(matches!(m.credit(2, &pass("b", "front2", "back2", 10, 100)), Credit::Counted { .. }));
    }

    #[test]
    fn a_label_is_reported_when_it_is_earned() {
        let mut m = Milestones::default();
        for n in 0..499u32 {
            let (g, f) = (format!("g{n}"), format!("front {n}"));
            let day = 10 + (n / 200) as i32;
            assert_eq!(m.credit(u64::from(n), &pass(&g, &f, "back", day, 100_000)), Credit::Counted { label: None });
        }
        assert_eq!(m.credit(999, &pass("last", "front last", "back", 13, 100_000)), Credit::Counted { label: Some(0) });
        assert_eq!(m.label(), Some(0));
    }

    #[test]
    fn saving_loading_and_tampering() {
        let dir = tempfile::tempdir().expect("dir");
        let mut m = Milestones::default();
        for n in 0..6u32 {
            let (g, f) = (format!("g{n}"), format!("front {n}"));
            m.credit(u64::from(n), &pass(&g, &f, "back", 10, 100));
        }
        m.save(dir.path()).expect("save");
        let mut warnings = Vec::new();
        let again = Milestones::load(dir.path(), &mut warnings).expect("load");
        assert_eq!(again.count(), 6);
        assert!(warnings.is_empty());

        // Edit the middle of the file: everything from the edit on is dropped.
        let path = dir.path().join("milestones.json");
        let text = std::fs::read_to_string(&path).expect("read");
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        let mut value = value;
        value["data"]["entries"][3][2] = serde_json::json!(999);
        std::fs::write(&path, serde_json::to_vec(&value).expect("ser")).expect("write");
        // Also remove the backup so the edit is what loads.
        let _ = std::fs::remove_file(dir.path().join("milestones.json.bak"));
        let mut warnings = Vec::new();
        let edited = Milestones::load(dir.path(), &mut warnings).expect("load");
        assert_eq!(edited.count(), 3);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn reset_and_undo_reset() {
        let mut m = Milestones::default();
        m.credit(1, &pass("a", "front", "back", 10, 100));
        let backup = m.reset();
        assert_eq!(m.count(), 0);
        assert_eq!(m.resets(), 1);
        // After a reset the same card can be learned again.
        assert!(matches!(m.credit(1, &pass("a", "front", "back", 10, 100)), Credit::Counted { .. }));
        m.restore(backup);
        assert_eq!(m.count(), 1);
        assert_eq!(m.resets(), 0);
    }

    #[test]
    fn recent_days_are_counted() {
        let mut m = Milestones::default();
        m.credit(1, &pass("a", "front", "back", 10, 100));
        m.credit(2, &pass("b", "front2", "back2", 10, 100));
        m.credit(3, &pass("c", "front3", "back3", 12, 100));
        assert_eq!(m.recent(12, 4), vec![0, 2, 0, 1]);
    }
}
