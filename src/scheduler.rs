//! Funki's two-button study flow.
//!
//! * **Pass**   -> the card is finished for this session; go to the next card.
//! * **Repeat** -> the card comes back after the next `gap` (default 10) cards, again and again,
//!                 until the user finally chooses Pass. If fewer than `gap` cards remain it goes
//!                 to the end of the queue (and if it is the only card left it is shown again).
//!
//! Long-term scheduling is deliberately simple: a short interval ladder. A card passed on the
//! first try climbs one rung; a card that needed any Repeat drops two rungs (minimum rung 1).

use crate::model::{Card, DayNum, Deck, Schedule};
use std::collections::{HashMap, HashSet, VecDeque};
use uuid::Uuid;

/// Days until the next review for ladder rungs 1..=8.
pub const LADDER: [u32; 8] = [1, 3, 7, 14, 30, 60, 120, 240];

pub fn max_step() -> u8 {
    LADDER.len() as u8
}

pub fn interval_days(step: u8) -> u32 {
    let idx = (step as usize).saturating_sub(1).min(LADDER.len() - 1);
    LADDER[idx]
}

/// Record the *final* Pass of a card. `repeats_this_session` is how many times Repeat was chosen
/// for it before this Pass.
pub fn apply_pass(s: &mut Schedule, repeats_this_session: u32, today: DayNum) {
    s.reps = s.reps.saturating_add(1);
    if repeats_this_session == 0 {
        s.step = (s.step + 1).min(max_step());
    } else {
        s.lapses = s.lapses.saturating_add(1);
        s.step = s.step.saturating_sub(2).max(1);
    }
    s.first_seen.get_or_insert(today);
    s.last_review = Some(today);
    s.due = Some(today.saturating_add(interval_days(s.step) as i32));
}

// ---------------------------------------------------------------------------------------------
// Choosing which cards to study
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudyMode {
    /// Due reviews + today's allowance of new cards. Results update the schedule.
    Due,
    /// Every card in the deck ("cram"). Results do NOT touch the schedule.
    All,
}

#[derive(Clone, Debug)]
pub struct StudyOptions {
    pub mode: StudyMode,
    pub new_limit: usize,
    pub shuffle: bool,
}

pub fn select_cards(deck: &Deck, today: DayNum, opts: &StudyOptions, seed: u64) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = match opts.mode {
        StudyMode::All => deck.cards.iter().filter(|c| c.is_studyable()).map(|c| c.id).collect(),
        StudyMode::Due => {
            let mut due: Vec<&Card> =
                deck.cards.iter().filter(|c| c.is_studyable() && c.schedule.is_due(today)).collect();
            due.sort_by_key(|c| (c.schedule.due, c.created));
            // New cards already introduced today count against today's allowance, so
            // restarting a session cannot be used to bypass the limit.
            let introduced = deck.cards.iter().filter(|c| c.schedule.first_seen == Some(today)).count();
            let budget = opts.new_limit.saturating_sub(introduced);
            let new = deck.cards.iter().filter(|c| c.is_studyable() && c.schedule.is_new()).take(budget);
            due.into_iter().chain(new).map(|c| c.id).collect()
        }
    };
    if opts.shuffle {
        shuffle(&mut ids, seed);
    }
    ids
}

/// Tiny xorshift RNG so we don't need the `rand` crate just to shuffle.
fn shuffle<T>(v: &mut [T], seed: u64) {
    let mut x = seed | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

// ---------------------------------------------------------------------------------------------
// The live session
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassOutcome {
    pub card: Uuid,
    /// How many times Repeat was chosen for this card before it was finally passed.
    pub repeats: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Undone {
    pub card: Uuid,
    /// `true` if a Pass was undone (the caller must restore the card's previous schedule).
    pub was_pass: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionSummary {
    pub total: usize,
    pub passed: usize,
    pub first_try: usize,
    pub repeat_presses: usize,
}

#[derive(Clone, Copy, Debug)]
enum Last {
    Pass { card: Uuid, first_try: bool },
    Repeat { card: Uuid, inserted_at: usize },
}

#[derive(Clone, Debug)]
pub struct Session {
    queue: VecDeque<Uuid>,
    repeats: HashMap<Uuid, u32>,
    gap: usize,
    /// If true, outcomes must not be written to the schedule.
    pub cram: bool,
    total: usize,
    passed: usize,
    first_try: usize,
    repeat_presses: usize,
    last: Option<Last>,
}

impl Session {
    pub fn new(ids: Vec<Uuid>, gap: usize, cram: bool) -> Self {
        let mut seen = HashSet::new();
        let queue: VecDeque<Uuid> = ids.into_iter().filter(|id| seen.insert(*id)).collect();
        Session {
            total: queue.len(),
            queue,
            repeats: HashMap::new(),
            gap: gap.max(1),
            cram,
            passed: 0,
            first_try: 0,
            repeat_presses: 0,
            last: None,
        }
    }

    pub fn current(&self) -> Option<Uuid> {
        self.queue.front().copied()
    }

    pub fn is_finished(&self) -> bool {
        self.queue.is_empty()
    }

    /// Cards still waiting (including ones scheduled to come back after a Repeat).
    pub fn remaining(&self) -> usize {
        self.queue.len()
    }

    pub fn repeats_of(&self, card: Uuid) -> u32 {
        self.repeats.get(&card).copied().unwrap_or(0)
    }

    pub fn can_undo(&self) -> bool {
        self.last.is_some()
    }

    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            total: self.total,
            passed: self.passed,
            first_try: self.first_try,
            repeat_presses: self.repeat_presses,
        }
    }

    /// Finish the current card and move on.
    pub fn pass(&mut self) -> Option<PassOutcome> {
        let card = self.queue.pop_front()?;
        let repeats = self.repeats_of(card);
        self.passed += 1;
        if repeats == 0 {
            self.first_try += 1;
        }
        self.last = Some(Last::Pass { card, first_try: repeats == 0 });
        Some(PassOutcome { card, repeats })
    }

    /// Send the current card back; it re-appears after the next `gap` cards.
    pub fn repeat(&mut self) -> Option<Uuid> {
        let card = self.queue.pop_front()?;
        *self.repeats.entry(card).or_insert(0) += 1;
        self.repeat_presses += 1;
        let at = self.gap.min(self.queue.len());
        self.queue.insert(at, card);
        self.last = Some(Last::Repeat { card, inserted_at: at });
        Some(card)
    }

    /// Undo the most recent Pass/Repeat (one level).
    pub fn undo(&mut self) -> Option<Undone> {
        match self.last.take()? {
            Last::Pass { card, first_try } => {
                self.queue.push_front(card);
                self.passed -= 1;
                if first_try {
                    self.first_try -= 1;
                }
                Some(Undone { card, was_pass: true })
            }
            Last::Repeat { card, inserted_at } => {
                if self.queue.get(inserted_at) == Some(&card) {
                    self.queue.remove(inserted_at);
                } else if let Some(p) = self.queue.iter().position(|c| *c == card) {
                    self.queue.remove(p); // defensive: never leave a duplicate behind
                }
                self.queue.push_front(card);
                if let Some(n) = self.repeats.get_mut(&card) {
                    *n -= 1;
                    if *n == 0 {
                        self.repeats.remove(&card);
                    }
                }
                self.repeat_presses -= 1;
                Some(Undone { card, was_pass: false })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<Uuid> {
        (0..n).map(|_| Uuid::new_v4()).collect()
    }

    #[test]
    fn repeat_returns_after_exactly_gap_other_cards() {
        let v = ids(15);
        let mut s = Session::new(v.clone(), 10, false);
        assert_eq!(s.repeat(), Some(v[0]));
        for expect in &v[1..=10] {
            assert_eq!(s.current(), Some(*expect));
            s.pass();
        }
        assert_eq!(s.current(), Some(v[0]), "card must return after 10 other cards");
    }

    #[test]
    fn repeat_with_short_queue_goes_to_end() {
        let v = ids(3);
        let mut s = Session::new(v.clone(), 10, false);
        s.repeat();
        s.pass();
        s.pass();
        assert_eq!(s.current(), Some(v[0]));
        assert_eq!(s.remaining(), 1);
    }

    #[test]
    fn single_card_repeat_shows_it_again() {
        let v = ids(1);
        let mut s = Session::new(v.clone(), 10, false);
        s.repeat();
        assert_eq!(s.current(), Some(v[0]));
        let out = s.pass().unwrap();
        assert_eq!(out.repeats, 1);
        assert!(s.is_finished());
    }

    #[test]
    fn repeated_card_keeps_coming_back_until_passed() {
        let v = ids(12);
        let mut s = Session::new(v.clone(), 10, false);
        s.repeat(); // v0 -> after 10 cards
        for _ in 0..10 {
            s.pass();
        }
        assert_eq!(s.current(), Some(v[0]));
        s.repeat(); // again
        assert_eq!(s.repeats_of(v[0]), 2);
        // only v11 left besides v0, so v0 is now last
        assert_eq!(s.current(), Some(v[11]));
        s.pass();
        let out = s.pass().unwrap();
        assert_eq!((out.card, out.repeats), (v[0], 2));
        assert_eq!(s.summary().first_try, 11, "v1..=v10 and v11 passed first try; v0 did not");
    }

    #[test]
    fn undo_restores_queue_and_counters() {
        let v = ids(4);
        let mut s = Session::new(v.clone(), 2, false);
        s.repeat();
        assert!(s.undo().is_some());
        assert_eq!(s.current(), Some(v[0]));
        assert_eq!(s.repeats_of(v[0]), 0);
        assert_eq!(s.summary().repeat_presses, 0);
        s.pass();
        let u = s.undo().unwrap();
        assert!(u.was_pass);
        assert_eq!(s.summary().passed, 0);
        assert_eq!(s.remaining(), 4);
        assert!(!s.can_undo());
    }

    #[test]
    fn duplicates_are_removed_and_gap_is_at_least_one() {
        let a = Uuid::new_v4();
        let s = Session::new(vec![a, a, a], 0, false);
        assert_eq!(s.remaining(), 1);
    }

    #[test]
    fn ladder_progression() {
        let mut sc = Schedule::default();
        apply_pass(&mut sc, 0, 100);
        assert_eq!((sc.step, sc.due), (1, Some(101)));
        apply_pass(&mut sc, 0, 101);
        assert_eq!((sc.step, sc.due), (2, Some(104)));
        for _ in 0..20 {
            apply_pass(&mut sc, 0, 200);
        }
        assert_eq!(sc.step, max_step());
        assert_eq!(sc.due, Some(200 + 240));
    }

    #[test]
    fn lapse_drops_two_rungs_but_never_below_one() {
        let mut sc = Schedule { step: 5, ..Default::default() };
        apply_pass(&mut sc, 3, 10);
        assert_eq!((sc.step, sc.lapses), (3, 1));
        let mut fresh = Schedule::default();
        apply_pass(&mut fresh, 2, 10);
        assert_eq!(fresh.step, 1);
        assert_eq!(fresh.first_seen, Some(10));
    }

    #[test]
    fn selection_puts_due_before_new_and_respects_daily_limit() {
        let mut d = Deck::new("t");
        for i in 0..5 {
            d.cards.push(Card::new(format!("n{i}"), "x"));
        }
        let mut due = Card::new("due", "x");
        due.schedule.due = Some(50);
        due.schedule.step = 1;
        let due_id = due.id;
        d.cards.push(due);
        let opts = StudyOptions { mode: StudyMode::Due, new_limit: 3, shuffle: false };
        let sel = select_cards(&d, 50, &opts, 1);
        assert_eq!(sel.len(), 4);
        assert_eq!(sel[0], due_id);

        // One new card already introduced today -> only 2 more allowed.
        d.cards[0].schedule.first_seen = Some(50);
        d.cards[0].schedule.due = Some(51);
        let sel = select_cards(&d, 50, &opts, 1);
        assert_eq!(sel.len(), 1 + 2);
    }

    #[test]
    fn blank_front_cards_are_skipped_and_cram_takes_everything_else() {
        let mut d = Deck::new("t");
        d.cards.push(Card::new("  ", "back"));
        d.cards.push(Card::new("ok", ""));
        let opts = StudyOptions { mode: StudyMode::All, new_limit: 0, shuffle: true };
        assert_eq!(select_cards(&d, 1, &opts, 42).len(), 1);
    }
}
