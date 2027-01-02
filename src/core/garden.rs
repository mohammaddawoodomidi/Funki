// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The care the learner gives the Progress Tree. Studying earns the right to look after it:
//! a day of study earns one watering, and every card learned is plant food the tree can take in.
//! The learner does both by hand, so the tree only grows as far as it has been fed and only stays
//! healthy while it is watered. Pure rules, kept apart from the drawing so they can be tested.

use serde::{Deserialize, Serialize};

/// The kinds of fruit a tree can bear. Which one a learner gets is chosen at random, once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Fruit {
    #[default]
    Apple,
    Orange,
    Banana,
    Cherry,
    Lemon,
    Pear,
    Peach,
    Plum,
}

impl Fruit {
    pub const ALL: [Fruit; 8] = [Fruit::Apple, Fruit::Orange, Fruit::Banana, Fruit::Cherry, Fruit::Lemon, Fruit::Pear, Fruit::Peach, Fruit::Plum];

    /// Any number picks a kind; equal chances.
    pub fn from_entropy(entropy: u64) -> Fruit {
        // Mix the bits first so that nearby numbers (a clock) do not give nearby fruit.
        let mut x = entropy ^ 0x9E37_79B9_7F4A_7C15;
        x ^= x >> 33;
        x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        x ^= x >> 33;
        Self::ALL[(x % Self::ALL.len() as u64) as usize]
    }
}

/// What a day of genuine learning is worth a watering. A day of plain study needs this many
/// answers that really counted (the card turned over, kept on screen long enough, within the time
/// that could have been studied) *and* this many seconds with the learner actually at the screen.
pub const WATER_ANSWERS: u32 = 10;
pub const WATER_SECONDS: u32 = 120;
/// A test earns the watering instead if it has this many questions, was answered at no faster than
/// this pace, and got at least this share right (guessing four choices at random seldom reaches it).
pub const WATER_TEST_QUESTIONS: u32 = 10;
pub const WATER_TEST_SECONDS_PER_QUESTION: u32 = 3;
pub const WATER_TEST_PERCENT: u32 = 60;

/// How far today's learning is towards earning a watering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WaterProgress {
    pub answers: u32,
    pub seconds: u32,
    /// A test taken today that was good enough.
    pub test: bool,
}

impl WaterProgress {
    pub fn earned(&self) -> bool {
        self.test || (self.answers >= WATER_ANSWERS && self.seconds >= WATER_SECONDS)
    }
}

/// Days of watering that are remembered; the tree only looks back about a month.
const WATER_HISTORY: usize = 60;
/// Most fruit a full-grown tree holds ripe at once.
pub const MAX_RIPE: u32 = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Garden {
    /// Whether the seed has been chosen. Saves from before the tree needed care start here.
    pub planted: bool,
    pub fruit: Fruit,
    /// How many learned cards the tree has taken in as plant food. It never exceeds the cards learned.
    pub fed: u32,
    /// The days (local day numbers, oldest first) on which the learner watered the tree.
    pub watered: Vec<i32>,
    /// Fruit picked over the life of the tree; it is the learner's to keep.
    pub harvested: u32,
    /// Fruit picked on `picked_day`; ripe fruit grows back the next day.
    pub picked_day: i32,
    pub picked: u8,
}

impl Garden {
    /// Brings the garden in line with the cards learned: plants the seed the first time
    /// (a tree that already existed keeps its size) and never lets the tree hold more
    /// than has been learned. Returns whether anything changed, so the caller can save.
    pub fn sync(&mut self, learned: u32, entropy: u64) -> bool {
        let before = (self.planted, self.fed, self.watered.clone());
        // A file edited by hand or damaged may hold the days out of order.
        self.watered.sort_unstable();
        self.watered.dedup();
        if !self.planted {
            self.planted = true;
            self.fruit = Fruit::from_entropy(entropy);
            self.fed = learned;
        }
        self.fed = self.fed.min(learned);
        before != (self.planted, self.fed, self.watered.clone())
    }

    /// Starts again with a new seed (the learner reset their milestones). The basket stays.
    pub fn replant(&mut self, entropy: u64) {
        let harvested = self.harvested;
        *self = Garden { planted: true, fruit: Fruit::from_entropy(entropy), harvested, ..Garden::default() };
    }

    /// Learned cards the tree has not yet taken in.
    pub fn pending(&self, learned: u32) -> u32 {
        learned.saturating_sub(self.fed)
    }

    pub fn watered_on(&self, day: i32) -> bool {
        self.watered.binary_search(&day).is_ok()
    }

    /// A watering is earned by studying today, and one a day is all the tree needs.
    pub fn can_water(&self, studied_today: bool, today: i32) -> bool {
        studied_today && !self.watered_on(today)
    }

    /// Plant food only works on moist soil: the tree must have been watered today, which in turn
    /// needed genuine learning today.
    pub fn can_feed(&self, learned: u32, today: i32) -> bool {
        self.pending(learned) > 0 && self.watered_on(today)
    }

    /// Waters the tree today. Returns false if that was not allowed (not studied, or done already).
    pub fn water(&mut self, studied_today: bool, today: i32) -> bool {
        if !self.can_water(studied_today, today) {
            return false;
        }
        let at = self.watered.partition_point(|&d| d < today);
        self.watered.insert(at, today);
        // Keep only the recent past. Days ahead of today (a clock set back) are dropped too,
        // so a mistaken date cannot leave the tree looking watered for a month.
        self.watered.retain(|&d| d <= today);
        if self.watered.len() > WATER_HISTORY {
            let extra = self.watered.len() - WATER_HISTORY;
            self.watered.drain(..extra);
        }
        true
    }

    /// Feeds the tree everything learned so far. Returns how many cards' worth it took in.
    pub fn feed(&mut self, learned: u32, today: i32) -> u32 {
        if !self.watered_on(today) {
            return 0;
        }
        let n = self.pending(learned);
        self.fed += n;
        n
    }

    /// Ripe fruit still on a tree whose fruit load is `load` (0 to 1), counting today's picking.
    pub fn ripe(&self, load: f32, today: i32) -> u32 {
        let total = (load.clamp(0.0, 1.0) * MAX_RIPE as f32).round() as u32;
        total.saturating_sub(self.picked_today(today))
    }

    pub fn picked_today(&self, today: i32) -> u32 {
        if self.picked_day == today { u32::from(self.picked) } else { 0 }
    }

    /// Picks one piece of fruit. Returns false if none is ripe.
    pub fn harvest(&mut self, load: f32, today: i32) -> bool {
        if self.ripe(load, today) == 0 {
            return false;
        }
        if self.picked_day != today {
            self.picked_day = today;
            self.picked = 0;
        }
        self.picked = self.picked.saturating_add(1);
        self.harvested = self.harvested.saturating_add(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_fruit_can_come_up_and_the_choice_is_roughly_even() {
        let mut counts = [0u32; 8];
        for n in 0..8000u64 {
            let f = Fruit::from_entropy(n.wrapping_mul(1_000_003));
            counts[Fruit::ALL.iter().position(|&x| x == f).unwrap()] += 1;
        }
        assert!(counts.iter().all(|&c| c > 800 && c < 1200), "{counts:?}");
        // Nearby numbers (a clock reading) do not give a run of the same fruit.
        let run: Vec<Fruit> = (0..16u64).map(|n| Fruit::from_entropy(1_700_000_000_000 + n)).collect();
        assert!(run.windows(2).any(|w| w[0] != w[1]));
    }

    #[test]
    fn the_first_visit_plants_a_seed_and_a_tree_that_already_existed_keeps_its_size() {
        let mut g = Garden::default();
        assert!(g.sync(0, 7));
        assert!(g.planted && g.fed == 0);
        let fruit = g.fruit;
        assert!(!g.sync(0, 99), "planting happens once");
        assert_eq!(g.fruit, fruit, "the fruit never changes by itself");

        let mut old = Garden::default();
        assert!(old.sync(1_240, 5));
        assert_eq!(old.fed, 1_240, "someone who learned cards before this existed keeps a grown tree");
        assert_eq!(old.pending(1_240), 0);
    }

    #[test]
    fn a_watering_needs_a_day_of_genuine_learning() {
        let p = |answers, seconds, test| WaterProgress { answers, seconds, test };
        assert!(!p(0, 0, false).earned());
        assert!(!p(3, 30, false).earned(), "three quick answers are not a day of learning");
        assert!(!p(WATER_ANSWERS, WATER_SECONDS - 1, false).earned(), "answers without the time at the screen");
        assert!(!p(WATER_ANSWERS - 1, 3_600, false).earned(), "time without the answers");
        assert!(p(WATER_ANSWERS, WATER_SECONDS, false).earned());
        assert!(p(0, 0, true).earned(), "a good test earns it too");
    }

    #[test]
    fn feeding_takes_in_what_was_learned_and_never_more() {
        let mut g = Garden::default();
        g.sync(0, 1);
        assert_eq!(g.feed(0, 9), 0);
        assert_eq!(g.pending(40), 40);
        assert_eq!(g.feed(40, 9), 0, "dry soil takes in nothing");
        assert!(!g.can_feed(40, 9));
        assert!(g.water(true, 9));
        assert!(g.can_feed(40, 9));
        assert_eq!(g.feed(40, 9), 40);
        assert_eq!((g.fed, g.pending(40)), (40, 0));
        assert_eq!(g.feed(40, 9), 0, "nothing new, nothing to feed");
        assert!(!g.can_feed(40, 9));
        assert_eq!(g.feed(75, 9), 35);
        assert_eq!(g.feed(90, 10), 0, "the next day it must be watered again");
        // Fewer learned than fed (progress restored from an older backup): the tree is not ahead of the learner.
        assert!(g.sync(10, 3));
        assert_eq!(g.fed, 10);
        assert_eq!(g.pending(10), 0);
        assert_eq!(g.pending(0), 0, "no underflow");
    }

    #[test]
    fn watering_needs_study_today_and_happens_once_a_day() {
        let mut g = Garden::default();
        assert!(!g.can_water(false, 100) && !g.water(false, 100), "no study, no water");
        assert!(g.water(true, 100));
        assert!(!g.can_water(true, 100) && !g.water(true, 100), "once a day");
        assert!(g.water(true, 101));
        assert_eq!(g.watered, vec![100, 101]);
        assert!(g.watered_on(100) && !g.watered_on(102));
    }

    #[test]
    fn the_watering_log_stays_short_sorted_and_free_of_future_days() {
        let mut g = Garden::default();
        for d in 0..200 {
            assert!(g.water(true, d));
        }
        assert_eq!(g.watered.len(), WATER_HISTORY);
        assert_eq!(*g.watered.last().unwrap(), 199);
        assert!(g.watered.windows(2).all(|w| w[0] < w[1]));
        // The clock was wrong for a day and put a far-away date in the log; today's watering clears it.
        let mut g = Garden { watered: vec![5, 9_000], ..Garden::default() };
        assert!(g.water(true, 10));
        assert_eq!(g.watered, vec![5, 10]);
    }

    #[test]
    fn fruit_is_picked_one_at_a_time_and_grows_back_the_next_day() {
        let mut g = Garden::default();
        assert_eq!(g.ripe(0.0, 1), 0, "a young tree bears nothing");
        assert!(!g.harvest(0.0, 1));
        assert_eq!(g.ripe(1.0, 1), MAX_RIPE);
        for i in 1..=MAX_RIPE {
            assert!(g.harvest(1.0, 1));
            assert_eq!(g.ripe(1.0, 1), MAX_RIPE - i);
        }
        assert!(!g.harvest(1.0, 1), "all picked for today");
        assert_eq!(g.harvested, MAX_RIPE);
        assert_eq!(g.ripe(1.0, 2), MAX_RIPE, "ripe again tomorrow");
        assert!(g.harvest(1.0, 2));
        assert_eq!((g.harvested, g.picked_today(2), g.picked_today(1)), (MAX_RIPE + 1, 1, 0));
        // A load that is not a clean number, or one out of range, still gives a sensible count.
        assert_eq!(Garden::default().ripe(f32::NAN, 1), 0);
        assert_eq!(Garden::default().ripe(7.0, 1), MAX_RIPE);
        assert_eq!(Garden::default().ripe(-3.0, 1), 0);
    }

    #[test]
    fn replanting_gives_a_new_seed_and_keeps_the_basket() {
        let mut g = Garden::default();
        g.sync(300, 1);
        g.water(true, 5);
        g.harvested = 9;
        g.replant(123_456);
        assert!(g.planted && g.fed == 0 && g.watered.is_empty());
        assert_eq!(g.harvested, 9);
    }

    #[test]
    fn a_damaged_save_cannot_break_the_rules() {
        let g: Garden = serde_json::from_str("{}").unwrap();
        assert_eq!(g, Garden::default());
        let g: Garden = serde_json::from_str(r#"{"planted":true,"fruit":"Banana","fed":5,"watered":[3,1,2],"picked":250,"picked_day":4}"#).unwrap();
        assert_eq!(g.fruit, Fruit::Banana);
        // Unsorted days are put in order on the next sync, and nothing panics on the way.
        let mut g = g;
        assert!(g.sync(5, 1));
        assert_eq!(g.watered, vec![1, 2, 3]);
        assert!(g.water(true, 10));
        assert!(!g.harvest(1.0, 4), "a picked count beyond any real load means nothing is ripe");
        assert_eq!(g.ripe(1.0, 4), 0);
        g.picked = 255;
        g.picked_day = 5;
        assert!(g.harvest(1.0, 6) && g.picked == 1);
    }

    #[test]
    fn a_save_from_before_the_garden_existed_loads_and_keeps_its_tree() {
        let progress: super::super::library::Progress = serde_json::from_str(r#"{"best_run":3}"#).unwrap();
        assert_eq!(progress.garden, Garden::default());
        let mut g = progress.garden;
        assert!(g.sync(2_000, 11));
        assert_eq!(g.fed, 2_000);
        // Saved and loaded again, nothing changes.
        let again: Garden = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(again, g);
    }

    #[test]
    fn huge_numbers_and_a_clock_far_in_either_direction_do_not_overflow() {
        let mut g = Garden::default();
        assert!(g.sync(u32::MAX, 1));
        assert_eq!(g.fed, u32::MAX);
        assert_eq!(g.feed(u32::MAX, 5), 0);
        g.harvested = u32::MAX;
        g.picked = 0;
        assert!(g.harvest(1.0, i32::MAX));
        assert_eq!(g.harvested, u32::MAX, "the basket count stops at its limit");
        assert!(g.water(true, i32::MIN + 1));
        assert!(g.water(true, i32::MAX));
        assert!(g.watered.len() <= WATER_HISTORY);
        assert_eq!(g.ripe(f32::NAN, 0), 0);
        assert_eq!(g.ripe(f32::INFINITY, 0), MAX_RIPE);
        assert_eq!(g.ripe(-3.0, 0), 0);
    }

    #[test]
    fn an_undo_snapshot_brings_the_whole_garden_back() {
        let mut g = Garden::default();
        g.sync(300, 4);
        g.water(true, 100);
        g.feed(300, 100);
        let snapshot = g.clone();
        g.replant(77);
        assert_ne!(g, snapshot);
        g = snapshot.clone();
        assert_eq!(g, snapshot);
        assert_eq!((g.fed, g.watered.clone()), (300, vec![100]));
    }

    /// A long run of random care, learning, clock changes and resets. Whatever order things
    /// happen in, the rules hold after every step.
    #[test]
    fn random_care_never_breaks_the_rules() {
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for run in 0..40 {
            let mut g = Garden::default();
            let (mut learned, mut today, mut harvested_before) = (0u32, 20_000i32, 0u32);
            for _ in 0..600 {
                match next() % 10 {
                    0 | 1 => learned += (next() % 400) as u32,
                    2 => learned = learned.saturating_sub((next() % 500) as u32),
                    3 => today += 1,
                    4 => today += (next() % 5) as i32 - 2, // the clock jumps either way
                    5 => {
                        g.water(next() % 3 != 0, today);
                    }
                    6 => {
                        g.feed(learned, today);
                    }
                    7 | 8 => {
                        let load = (next() % 1000) as f32 / 900.0;
                        let ripe = g.ripe(load, today);
                        let did = g.harvest(load, today);
                        assert_eq!(did, ripe > 0, "run {run}: picking works exactly when something is ripe");
                    }
                    _ => {
                        if next() % 4 == 0 {
                            let basket = g.harvested;
                            g.replant(next());
                            assert_eq!(g.harvested, basket);
                            assert_eq!(g.fed, 0);
                        }
                    }
                }
                g.sync(learned, next());
                assert!(g.planted);
                assert!(g.fed <= learned, "run {run}: the tree is never ahead of the learner");
                assert!(g.watered.windows(2).all(|w| w[0] < w[1]), "run {run}: the log is sorted without repeats");
                assert!(g.watered.len() <= WATER_HISTORY);
                assert!(g.picked_today(today) <= MAX_RIPE);
                assert!(g.ripe(1.0, today) <= MAX_RIPE);
                assert!(g.harvested >= harvested_before, "run {run}: the basket never shrinks");
                harvested_before = g.harvested;
            }
        }
    }
}
