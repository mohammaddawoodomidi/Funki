//! Study statistics and rewards, kept in `stats.json` next to the decks.
//!
//! * per-day counters (cards passed, passed on the first try, repeats pressed, seconds studied);
//! * per-deck totals and the reward bucket (a gem for every Pass, a sparkle for every 5-in-a-row).

use crate::model::DayNum;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Gems needed to fill one reward bucket (a "level").
pub const BUCKET_SIZE: u64 = 50;
/// A sparkle is awarded after this many consecutive passes in a session.
pub const STREAK_FOR_STAR: u32 = 5;
const MAX_DAYS_KEPT: usize = 800;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DayStat {
    pub day: DayNum,
    pub passed: u32,
    pub first_try: u32,
    pub repeats: u32,
    pub seconds: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DeckStat {
    pub passed: u64,
    pub first_try: u64,
    pub repeats: u64,
    pub gems: u64,
    pub stars: u64,
    pub last_day: DayNum,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsData {
    pub days: Vec<DayStat>,
    pub decks: HashMap<Uuid, DeckStat>,
}

/// (completed levels, fill 0..1 of the current bucket, gems inside the current bucket)
pub fn bucket(gems: u64) -> (u64, f32, u64) {
    let inside = gems % BUCKET_SIZE;
    (gems / BUCKET_SIZE, inside as f32 / BUCKET_SIZE as f32, inside)
}

impl StatsData {
    fn day_mut(&mut self, day: DayNum) -> &mut DayStat {
        if let Some(i) = self.days.iter().position(|d| d.day == day) {
            return &mut self.days[i];
        }
        self.days.push(DayStat { day, ..Default::default() });
        self.days.sort_by_key(|d| d.day);
        if self.days.len() > MAX_DAYS_KEPT {
            let excess = self.days.len() - MAX_DAYS_KEPT;
            self.days.drain(..excess);
        }
        let i = self.days.iter().position(|d| d.day == day).unwrap_or(0);
        &mut self.days[i]
    }

    pub fn record_pass(&mut self, deck: Uuid, day: DayNum, first_try: bool, seconds: u32) {
        let d = self.day_mut(day);
        d.passed += 1;
        d.seconds += seconds;
        if first_try {
            d.first_try += 1;
        }
        let k = self.decks.entry(deck).or_default();
        k.passed += 1;
        k.gems += 1;
        k.last_day = day;
        if first_try {
            k.first_try += 1;
        }
    }

    pub fn record_repeat(&mut self, deck: Uuid, day: DayNum, seconds: u32) {
        let d = self.day_mut(day);
        d.repeats += 1;
        d.seconds += seconds;
        let k = self.decks.entry(deck).or_default();
        k.repeats += 1;
        k.last_day = day;
    }

    pub fn record_star(&mut self, deck: Uuid) {
        self.decks.entry(deck).or_default().stars += 1;
    }

    /// Reverse a `record_pass` (Undo). `star` removes the sparkle that pass had earned.
    pub fn undo_pass(&mut self, deck: Uuid, day: DayNum, first_try: bool, star: bool, seconds: u32) {
        let d = self.day_mut(day);
        d.passed = d.passed.saturating_sub(1);
        d.seconds = d.seconds.saturating_sub(seconds);
        if first_try {
            d.first_try = d.first_try.saturating_sub(1);
        }
        let k = self.decks.entry(deck).or_default();
        k.passed = k.passed.saturating_sub(1);
        k.gems = k.gems.saturating_sub(1);
        if first_try {
            k.first_try = k.first_try.saturating_sub(1);
        }
        if star {
            k.stars = k.stars.saturating_sub(1);
        }
    }

    pub fn undo_repeat(&mut self, deck: Uuid, day: DayNum, seconds: u32) {
        let d = self.day_mut(day);
        d.repeats = d.repeats.saturating_sub(1);
        d.seconds = d.seconds.saturating_sub(seconds);
        let k = self.decks.entry(deck).or_default();
        k.repeats = k.repeats.saturating_sub(1);
    }

    pub fn gems(&self, deck: Uuid) -> u64 {
        self.decks.get(&deck).map_or(0, |d| d.gems)
    }

    pub fn deck(&self, deck: Uuid) -> DeckStat {
        self.decks.get(&deck).cloned().unwrap_or_default()
    }

    pub fn day(&self, day: DayNum) -> DayStat {
        self.days.iter().find(|d| d.day == day).cloned().unwrap_or(DayStat { day, ..Default::default() })
    }

    /// Consecutive days with at least one pass, ending today (or yesterday if nothing yet today).
    pub fn streak(&self, today: DayNum) -> u32 {
        let active = |day: DayNum| self.days.iter().any(|d| d.day == day && d.passed > 0);
        let mut day = if active(today) { today } else { today - 1 };
        let mut n = 0;
        while active(day) {
            n += 1;
            day -= 1;
        }
        n
    }

    /// Cards passed on each of the last `n` days, oldest first (zeros included).
    pub fn last_days(&self, today: DayNum, n: usize) -> Vec<(DayNum, u32)> {
        (0..n as i32).rev().map(|back| (today - back, self.day(today - back).passed)).collect()
    }

    pub fn total_passed(&self) -> u64 {
        self.days.iter().map(|d| d.passed as u64).sum()
    }

    pub fn total_seconds(&self) -> u64 {
        self.days.iter().map(|d| d.seconds as u64).sum()
    }

    pub fn total_gems(&self) -> u64 {
        self.decks.values().map(|d| d.gems).sum()
    }

    /// Share of cards passed on the first try over the last 30 days (0..=100), if any.
    pub fn first_try_rate(&self, today: DayNum) -> Option<u32> {
        let (mut passed, mut first) = (0u64, 0u64);
        for d in self.days.iter().filter(|d| d.day > today - 30 && d.day <= today) {
            passed += d.passed as u64;
            first += d.first_try as u64;
        }
        (passed > 0).then(|| (first * 100 / passed) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_repeat_undo_round_trip() {
        let mut s = StatsData::default();
        let deck = Uuid::new_v4();
        s.record_pass(deck, 100, true, 5);
        s.record_repeat(deck, 100, 3);
        s.record_pass(deck, 100, false, 4);
        assert_eq!((s.day(100).passed, s.day(100).first_try, s.day(100).repeats, s.day(100).seconds), (2, 1, 1, 12));
        assert_eq!(s.gems(deck), 2);
        s.undo_pass(deck, 100, false, false, 4);
        s.undo_repeat(deck, 100, 3);
        assert_eq!((s.day(100).passed, s.day(100).repeats, s.day(100).seconds), (1, 0, 5));
        assert_eq!(s.gems(deck), 1);
        s.undo_pass(deck, 100, true, false, 5);
        s.undo_pass(deck, 100, true, false, 5); // never goes below zero
        assert_eq!((s.day(100).passed, s.gems(deck)), (0, 0));
    }

    #[test]
    fn buckets_fill_and_level_up() {
        assert_eq!(bucket(0), (0, 0.0, 0));
        assert_eq!(bucket(25), (0, 0.5, 25));
        assert_eq!(bucket(50), (1, 0.0, 0));
        assert_eq!(bucket(137), (2, 37.0 / 50.0, 37));
    }

    #[test]
    fn streak_counts_consecutive_days() {
        let mut s = StatsData::default();
        let deck = Uuid::new_v4();
        for day in [97, 98, 99, 100] {
            s.record_pass(deck, day, true, 1);
        }
        assert_eq!(s.streak(100), 4);
        assert_eq!(s.streak(101), 4); // nothing yet today: yesterday still counts
        assert_eq!(s.streak(102), 0); // a whole day missed
        s.record_pass(deck, 95, true, 1);
        assert_eq!(s.streak(100), 4, "a gap ends the streak");
    }

    #[test]
    fn last_days_includes_zero_days_oldest_first() {
        let mut s = StatsData::default();
        let deck = Uuid::new_v4();
        s.record_pass(deck, 10, true, 1);
        s.record_pass(deck, 10, true, 1);
        s.record_pass(deck, 12, false, 1);
        assert_eq!(s.last_days(12, 3), vec![(10, 2), (11, 0), (12, 1)]);
    }

    #[test]
    fn first_try_rate_and_old_days_are_pruned() {
        let mut s = StatsData::default();
        let deck = Uuid::new_v4();
        assert_eq!(s.first_try_rate(100), None);
        s.record_pass(deck, 100, true, 1);
        s.record_pass(deck, 100, false, 1);
        s.record_pass(deck, 100, false, 1);
        s.record_pass(deck, 100, false, 1);
        assert_eq!(s.first_try_rate(100), Some(25));
        for d in 0..(MAX_DAYS_KEPT as i32 + 20) {
            s.record_pass(deck, 1000 + d, true, 1);
        }
        assert!(s.days.len() <= MAX_DAYS_KEPT);
    }

    #[test]
    fn old_files_load_with_missing_fields() {
        let s: StatsData = serde_json::from_str(r#"{"days":[{"day":5,"passed":3}]}"#).unwrap();
        assert_eq!(s.day(5).passed, 3);
        assert!(s.decks.is_empty());
    }
}
