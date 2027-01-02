// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Retention checks: quick random tests over the cards you have already learned, whichever deck
//! they live in. Each card keeps a small memory of how its checks went, so the Retention tab can
//! tell cards that are holding from cards that are fading. This is separate from the schedule of
//! the learning methods: a check never moves a due date.

use super::quiz::Rng;
use serde::{Deserialize, Serialize};

/// The pseudo deck that results of retention checks are filed under.
pub const RETENTION_DECK: u64 = 1;
/// Longest streak level a card can reach.
pub const MAX_LEVEL: u8 = 5;
/// Days a card at each level may go without a check before it counts as fading.
pub const GAP_DAYS: [i64; 6] = [0, 1, 3, 7, 14, 30];
/// Wrong answers a survival run allows.
pub const LIVES: u8 = 3;
/// Cards in a quick check.
pub const QUICK: usize = 10;
/// Most cards in a survival run.
/// How many finished retention checks are kept in the history (older ones are dropped first).
pub const HISTORY_LIMIT: usize = 60;
pub const SURVIVAL_MAX: usize = 60;

const DAY_MS: i64 = 86_400_000;

/// How one card has done in retention checks.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Memory {
    /// 0 = never checked; each right answer adds one (up to [`MAX_LEVEL`]), a wrong one drops it to 1.
    pub level: u8,
    pub checks: u16,
    pub hits: u16,
    pub last_ms: i64,
    pub last_hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Learned but never checked.
    Fresh,
    /// Missed last time, or not checked for longer than its level allows.
    Fading,
    /// Checked lately and answered right.
    Solid,
}

impl Memory {
    pub fn health(&self, now_ms: i64) -> Health {
        if self.checks == 0 || self.level == 0 {
            return Health::Fresh;
        }
        let gap = GAP_DAYS[usize::from(self.level.min(MAX_LEVEL))].saturating_mul(DAY_MS);
        // A clock set back never makes a card look newly checked: negative ages count as zero.
        let age = now_ms.saturating_sub(self.last_ms).max(0);
        if !self.last_hit || age > gap { Health::Fading } else { Health::Solid }
    }

    pub fn record(&mut self, hit: bool, now_ms: i64) {
        self.checks = self.checks.saturating_add(1);
        if hit {
            self.hits = self.hits.saturating_add(1);
            self.level = self.level.saturating_add(1).min(MAX_LEVEL);
        } else {
            self.level = 1;
        }
        self.last_hit = hit;
        self.last_ms = now_ms;
    }
}

/// The numbers at the top of the Retention tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Overview {
    pub total: usize,
    pub learned: usize,
    pub fresh: usize,
    pub fading: usize,
    pub solid: usize,
}

impl Overview {
    pub fn left(&self) -> usize {
        self.total.saturating_sub(self.learned)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Any learned card, with a lean towards the ones that need it.
    Random,
    /// Only fading cards, the most overdue first.
    Fading,
}

/// Chooses up to `count` of the given learned cards. Nothing is picked twice.
pub fn pick(cards: &[(u64, Memory)], count: usize, mode: Pick, now_ms: i64, rng: &mut Rng) -> Vec<u64> {
    match mode {
        Pick::Fading => {
            let mut due: Vec<(u64, i64)> = cards
                .iter()
                .filter(|(_, m)| m.health(now_ms) == Health::Fading)
                .map(|(id, m)| (*id, now_ms.saturating_sub(m.last_ms)))
                .collect();
            // Missed ones first, then by how long they have waited; ties are shuffled first.
            let mut ids: Vec<usize> = (0..due.len()).collect();
            rng.shuffle(&mut ids);
            let shuffled: Vec<(u64, i64)> = ids.into_iter().map(|i| due[i]).collect();
            due = shuffled;
            due.sort_by(|a, b| b.1.cmp(&a.1));
            due.into_iter().take(count).map(|d| d.0).collect()
        }
        Pick::Random => {
            // Weighted sampling without replacement (a random key per card, raised to 1/weight):
            // fading cards are three times as likely as solid ones, new ones twice.
            let mut keyed: Vec<(f64, u64)> = cards
                .iter()
                .map(|(id, m)| {
                    let weight = match m.health(now_ms) {
                        Health::Fading => 3.0,
                        Health::Fresh => 2.0,
                        Health::Solid => 1.0,
                    };
                    let u = ((rng.next() >> 11) as f64 + 1.0) / ((1u64 << 53) as f64 + 1.0);
                    (u.powf(1.0 / weight), *id)
                })
                .collect();
            keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
            keyed.into_iter().take(count).map(|k| k.1).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_climbs_with_right_answers_and_falls_back_on_a_miss() {
        let mut m = Memory::default();
        assert_eq!(m.health(0), Health::Fresh);
        for n in 1..=7 {
            m.record(true, 1000);
            assert_eq!(m.level, n.min(MAX_LEVEL));
        }
        assert_eq!((m.checks, m.hits), (7, 7));
        assert_eq!(m.health(1000), Health::Solid);
        m.record(false, 2000);
        assert_eq!(m.level, 1);
        assert_eq!(m.health(2000), Health::Fading, "a miss is fading at once");
        m.record(true, 3000);
        assert_eq!(m.health(3000), Health::Solid);
    }

    #[test]
    fn solid_cards_fade_after_their_gap_and_a_clock_set_back_changes_nothing() {
        let mut m = Memory::default();
        m.record(true, 0);
        assert_eq!(m.health(DAY_MS), Health::Solid, "level 1 holds for a day");
        assert_eq!(m.health(DAY_MS + 1), Health::Fading);
        m.record(true, 10 * DAY_MS);
        assert_eq!(m.level, 2);
        assert_eq!(m.health(10 * DAY_MS + 3 * DAY_MS), Health::Solid);
        assert_eq!(m.health(10 * DAY_MS + 3 * DAY_MS + 1), Health::Fading);
        assert_eq!(m.health(0), Health::Solid, "negative age is zero");
        assert_eq!(m.health(i64::MIN), Health::Solid, "no overflow");
        let huge = Memory { level: 200, checks: 1, hits: 1, last_ms: i64::MAX, last_hit: true };
        let _ = huge.health(i64::MIN);
    }

    #[test]
    fn counters_never_overflow() {
        let mut m = Memory { level: 5, checks: u16::MAX, hits: u16::MAX, last_ms: 0, last_hit: true };
        m.record(true, 1);
        assert_eq!((m.checks, m.hits, m.level), (u16::MAX, u16::MAX, 5));
    }

    fn deck() -> Vec<(u64, Memory)> {
        let mut out = Vec::new();
        for id in 0..60u64 {
            let mut m = Memory::default();
            match id % 3 {
                0 => {}                             // fresh
                1 => m.record(true, 100 * DAY_MS),   // solid at day 100
                _ => m.record(false, 100 * DAY_MS),  // fading
            }
            out.push((id + 1, m));
        }
        out
    }

    #[test]
    fn random_picks_are_distinct_never_more_than_asked_and_lean_towards_fading() {
        let cards = deck();
        let now = 100 * DAY_MS;
        let mut rng = Rng::new(7);
        let mut fading = 0;
        let mut solid = 0;
        for _ in 0..200 {
            let got = pick(&cards, 10, Pick::Random, now, &mut rng);
            assert_eq!(got.len(), 10);
            let mut sorted = got.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), 10);
            for id in got {
                match cards[(id - 1) as usize].1.health(now) {
                    Health::Fading => fading += 1,
                    Health::Solid => solid += 1,
                    Health::Fresh => {}
                }
            }
        }
        assert!(fading > solid * 2, "fading {fading} vs solid {solid}");
        assert_eq!(pick(&cards, 500, Pick::Random, now, &mut rng).len(), 60, "fewer cards than asked");
        assert!(pick(&[], 10, Pick::Random, now, &mut rng).is_empty());
        assert!(pick(&cards, 0, Pick::Random, now, &mut rng).is_empty());
    }

    #[test]
    fn the_fading_pick_takes_only_fading_cards_longest_waiting_first() {
        let mut cards = deck();
        // One fading card that has waited far longer than the rest.
        cards[1].1.last_ms = 10 * DAY_MS;
        let now = 100 * DAY_MS;
        let got = pick(&cards, 5, Pick::Fading, now, &mut Rng::new(1));
        assert_eq!(got.len(), 5);
        assert_eq!(got[0], cards[1].0);
        assert!(got.iter().all(|id| cards[(*id - 1) as usize].1.health(now) == Health::Fading));
        let solid_only: Vec<(u64, Memory)> = cards.iter().filter(|c| c.1.health(now) == Health::Solid).copied().collect();
        assert!(pick(&solid_only, 5, Pick::Fading, now, &mut Rng::new(1)).is_empty());
    }
}
