// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Pass / Repeat study queue.
//!
//! * **Pass** removes the card from this session and moves on.
//! * **Repeat** brings the card back after the next `gap` cards (3 to 10, the learner's
//!   choice; [`REPEAT_GAP`] by default), again and again, until it is passed. If fewer
//!   other cards than that are left, it returns after all of them.

use super::model::{Algorithm, CardProgress};
use super::sched::Sched;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

pub const REPEAT_GAP: usize = 10;
pub const MIN_GAP: usize = 3;
pub const MAX_GAP: usize = 10;
const UNDO_LIMIT: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoEntry {
    pub card: u64,
    pub passed: bool,
    pub previous: Option<CardProgress>,
    pub was_repeating: bool,
    /// Whether this answer earned a gem and counted towards the day's study (older saves: yes).
    #[serde(default = "yes")]
    pub rewarded: bool,
    /// A scheduled pass that put the card into its next learning step: it stays in the session.
    #[serde(default)]
    pub stepped: bool,
    /// What the scheduler remembered about the card before this answer (scheduled sessions).
    #[serde(default)]
    pub sched: Option<SchedUndo>,
    /// The day the answer was recorded on (0: not known, as in sessions saved by older versions).
    /// An undo after midnight must take the answer back from that day, not from the new one.
    #[serde(default)]
    pub day: i32,
}

/// What undoing a scheduled answer must put back.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SchedUndo {
    pub algo: Algorithm,
    /// The card's state before the answer; `None` when the method had not seen the card.
    pub previous: Option<Sched>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Session {
    queue: VecDeque<u64>,
    /// The cards this session started with (empty for sessions saved by older versions).
    initial: Vec<u64>,
    total: usize,
    passed: usize,
    pub repeat_presses: usize,
    /// Other cards shown before a repeated card returns; 0 (older saves) means the default.
    gap: usize,
    /// Cards that were sent back and have not been passed yet.
    repeating: HashSet<u64>,
    history: Vec<UndoEntry>,
    /// Practice that follows a scheduling method (see [`super::sched`]): answers also update the
    /// cards' schedules. `Funki` for the plain Pass / Repeat rounds.
    algo: Algorithm,
}

impl Session {
    /// Screenshot hook: bring the card at `index` to the front.
    #[doc(hidden)]
    #[cfg(feature = "dev")]
    pub fn dev_skip(&mut self, index: usize) {
        if index < self.queue.len() {
            self.queue.rotate_left(index);
        }
    }

    /// A session whose repeated cards return after `gap` other cards (kept between 3 and 10).
    pub fn with_gap(cards: Vec<u64>, gap: usize) -> Self {
        let mut s = Self::new(cards);
        s.set_gap(gap);
        s
    }

    /// A session over the cards that are due under `algo`.
    pub fn scheduled(cards: Vec<u64>, gap: usize, algo: Algorithm) -> Self {
        let mut s = Self::with_gap(cards, gap);
        s.algo = algo;
        s
    }

    /// The method this session schedules with, if any.
    pub fn algorithm(&self) -> Algorithm {
        self.algo
    }

    pub fn is_scheduled(&self) -> bool {
        self.algo.is_scheduled()
    }

    pub fn set_gap(&mut self, gap: usize) {
        self.gap = gap.clamp(MIN_GAP, MAX_GAP);
    }

    /// How many other cards come before a repeated card returns.
    pub fn gap(&self) -> usize {
        if self.gap == 0 { REPEAT_GAP } else { self.gap.clamp(MIN_GAP, MAX_GAP) }
    }

    pub fn new(cards: Vec<u64>) -> Self {
        let mut seen = HashSet::new();
        let queue: VecDeque<u64> = cards.into_iter().filter(|c| seen.insert(*c)).collect();
        Self {
            total: queue.len(),
            initial: queue.iter().copied().collect(),
            queue,
            ..Self::default()
        }
    }

    /// The cards this session started with, in their original order.
    pub fn initial(&self) -> &[u64] {
        &self.initial
    }

    pub fn current(&self) -> Option<u64> {
        self.queue.front().copied()
    }
    pub fn total(&self) -> usize {
        self.total
    }
    pub fn passed(&self) -> usize {
        self.passed
    }
    pub fn remaining(&self) -> usize {
        self.queue.len()
    }
    pub fn repeating(&self) -> usize {
        self.repeating.len()
    }
    pub fn is_repeating(&self, card: u64) -> bool {
        self.repeating.contains(&card)
    }
    pub fn is_finished(&self) -> bool {
        self.queue.is_empty()
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    #[cfg(test)]
    /// How many other cards will be shown before a repeated current card returns.
    pub fn gap_for_current(&self) -> usize {
        self.queue.len().saturating_sub(1).min(self.gap())
    }
    #[cfg(test)]
    pub fn upcoming(&self) -> impl Iterator<Item = u64> + '_ {
        self.queue.iter().copied()
    }

    /// Answer the current card. `previous` is its progress before this answer,
    /// kept so that [`Session::undo`] can restore it.
    pub fn answer(&mut self, pass: bool, previous: Option<CardProgress>) -> Option<u64> {
        let card = self.queue.pop_front()?;
        let was_repeating = self.repeating.contains(&card);
        if pass {
            self.passed += 1;
            self.repeating.remove(&card);
        } else {
            self.repeat_presses += 1;
            self.repeating.insert(card);
            let at = self.gap().min(self.queue.len());
            self.queue.insert(at, card);
        }
        self.history.push(UndoEntry {
            card,
            passed: pass,
            previous,
            was_repeating,
            rewarded: true,
            stepped: false,
            sched: None,
            day: 0,
        });
        if self.history.len() > UNDO_LIMIT {
            self.history.remove(0);
        }
        Some(card)
    }

    /// A Pass in a scheduled session that moves the card to its next learning step: it is not
    /// passed yet, so it comes back after a few other cards like a repeated card, without being
    /// counted as a Repeat.
    pub fn answer_step(&mut self, previous: Option<CardProgress>) -> Option<u64> {
        let card = self.queue.pop_front()?;
        let was_repeating = self.repeating.contains(&card);
        let at = self.gap().min(self.queue.len());
        self.queue.insert(at, card);
        self.history.push(UndoEntry { card, passed: false, previous, was_repeating, rewarded: true, stepped: true, sched: None, day: 0 });
        if self.history.len() > UNDO_LIMIT {
            self.history.remove(0);
        }
        Some(card)
    }

    /// Remember what the scheduler held for the card before the answer just given.
    pub fn note_schedule(&mut self, undo: SchedUndo) {
        if let Some(last) = self.history.last_mut() {
            last.sched = Some(undo);
        }
    }

    /// The answer just given did not earn anything (it was too quick to be genuine).
    pub fn note_day(&mut self, day: i32) {
        if let Some(last) = self.history.last_mut() {
            last.day = day;
        }
    }

    pub fn mark_unrewarded(&mut self) {
        if let Some(last) = self.history.last_mut() {
            last.rewarded = false;
        }
    }

    pub fn undo(&mut self) -> Option<UndoEntry> {
        let entry = self.history.pop()?;
        if entry.passed {
            self.passed = self.passed.saturating_sub(1);
        } else {
            if !entry.stepped {
                self.repeat_presses = self.repeat_presses.saturating_sub(1);
            }
            if let Some(at) = self.queue.iter().position(|&c| c == entry.card) {
                self.queue.remove(at);
            }
        }
        if entry.was_repeating {
            self.repeating.insert(entry.card);
        } else {
            self.repeating.remove(&entry.card);
        }
        self.queue.push_front(entry.card);
        Some(entry)
    }

    /// Drop cards that no longer exist (deleted or moved elsewhere).
    pub fn retain(&mut self, exists: &HashSet<u64>) {
        let before = self.queue.len();
        self.queue.retain(|c| exists.contains(c));
        let gone_pending = before - self.queue.len();
        self.repeating.retain(|c| exists.contains(c));
        self.history.retain(|h| exists.contains(&h.card));
        self.total = self.total.saturating_sub(gone_pending);
        self.passed = self.passed.min(self.total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(n: u64) -> Session {
        Session::new((1..=n).collect())
    }

    #[test]
    fn repeated_card_returns_after_exactly_ten_others() {
        let mut s = session(30);
        s.answer(false, None);
        let mut between = 0;
        while s.current() != Some(1) {
            s.answer(true, None);
            between += 1;
        }
        assert_eq!(between, REPEAT_GAP);
    }

    #[test]
    fn the_learner_can_choose_any_gap_from_three_to_ten() {
        for gap in 3..=10 {
            let mut s = Session::with_gap((1..=30).collect(), gap);
            assert_eq!(s.gap(), gap);
            assert_eq!(s.answer(false, None), Some(1));
            let mut between = 0;
            while s.current() != Some(1) {
                s.answer(true, None);
                between += 1;
            }
            assert_eq!(between, gap, "card returns after exactly {gap} other cards");
        }
        assert_eq!(Session::with_gap(vec![1], 1).gap(), 3, "too small is raised to 3");
        assert_eq!(Session::with_gap(vec![1], 99).gap(), 10, "too big is lowered to 10");
        assert_eq!(Session::default().gap(), 10, "sessions saved by older versions keep the old gap");
    }

    #[test]
    fn keeps_returning_every_ten_until_passed() {
        let mut s = session(60);
        for _ in 0..3 {
            s.answer(false, None);
            for _ in 0..REPEAT_GAP {
                assert_ne!(s.current(), Some(1));
                s.answer(true, None);
            }
            assert_eq!(s.current(), Some(1));
        }
        s.answer(true, None);
        assert!(!s.upcoming().any(|c| c == 1));
        assert_eq!(s.repeating(), 0);
    }

    /// Every card that was repeated, in a random run, comes back after exactly
    /// `min(10, others available)` other cards.
    #[test]
    fn gap_holds_for_many_overlapping_repeats() {
        for seed in 1..400u64 {
            let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let n = 1 + x % 40;
            let mut s = session(n);
            let mut due: std::collections::HashMap<u64, usize> = Default::default();
            let mut step = 0;
            while let Some(card) = s.current() {
                if let Some(expected) = due.remove(&card) {
                    assert_eq!(step, expected, "seed {seed} card {card}");
                }
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let pass = x % 3 != 0 || step > 500;
                if !pass {
                    due.insert(card, step + 1 + s.gap_for_current());
                }
                s.answer(pass, None);
                // Passing cards can shrink the queue below the gap; a card that
                // is closer to the end than its slot is not possible because
                // every card between must be shown first.
                step += 1;
            }
            assert_eq!(s.passed(), n as usize);
        }
    }

    #[test]
    fn short_queue_returns_after_all_others() {
        let mut s = session(3);
        s.answer(false, None);
        assert_eq!(s.current(), Some(2));
        s.answer(true, None);
        s.answer(true, None);
        assert_eq!(s.current(), Some(1));
    }

    #[test]
    fn single_card_repeats_until_pass() {
        let mut s = session(1);
        for _ in 0..5 {
            s.answer(false, None);
            assert_eq!(s.current(), Some(1));
        }
        s.answer(true, None);
        assert!(s.is_finished());
    }

    #[test]
    fn undo_restores_exact_state() {
        let mut s = session(25);
        s.answer(true, None);
        let before: Vec<u64> = s.upcoming().collect();
        for pass in [true, false] {
            s.answer(pass, None);
            s.undo();
            assert_eq!(s.upcoming().collect::<Vec<_>>(), before);
            assert_eq!(s.passed(), 1);
            assert_eq!(s.repeating(), 0);
        }
    }

    #[test]
    fn deleting_cards_keeps_counts_consistent() {
        let mut s = session(5);
        s.answer(true, None);
        s.retain(&HashSet::from([1, 3, 4]));
        assert_eq!((s.total(), s.passed(), s.remaining()), (3, 1, 2));
        assert_eq!(s.current(), Some(3));
    }

    #[test]
    fn empty_and_duplicate_input() {
        let mut s = Session::new(vec![]);
        assert!(s.is_finished() && s.answer(true, None).is_none() && s.undo().is_none());
        assert_eq!(Session::new(vec![7, 7, 7]).total(), 1);
    }
}
