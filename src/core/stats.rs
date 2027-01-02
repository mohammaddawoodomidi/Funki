// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Study activity: daily counts, streaks and rewards.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Gems needed to fill one jar.
pub const GEMS_PER_LEVEL: u64 = 25;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct DayActivity {
    pub passes: u32,
    pub repeats: u32,
    pub seconds: u32,
    /// Answers that were genuine (card turned over, on screen long enough, enough study time).
    /// `None` on days recorded before Funki checked this: those count as they were.
    pub real: Option<u32>,
    /// Cards a scheduled method introduced on this day (counted against the daily limit).
    pub new_cards: u32,
}

/// Genuine answers a day needs before it counts as a day of study (a streak day, a watered tree).
pub const MIN_REAL_ANSWERS: u32 = 3;

impl DayActivity {
    /// Did the learner really study on this day?
    pub fn studied(&self) -> bool {
        match self.real {
            None => self.answers() > 0,
            Some(n) => n >= MIN_REAL_ANSWERS,
        }
    }

    pub fn answers(&self) -> u32 {
        self.passes.saturating_add(self.repeats)
    }
}

pub type Activity = BTreeMap<i32, DayActivity>;

/// Days since 0001-01-01 in the local time zone (a stable integer day number).
pub fn today() -> i32 {
    use chrono::Datelike;
    chrono::Local::now().date_naive().num_days_from_ce()
}

pub fn day_label(day: i32) -> (u32, u32) {
    use chrono::Datelike;
    chrono::NaiveDate::from_num_days_from_ce_opt(day)
        .map_or((0, 0), |d| (d.day(), d.month()))
}

/// `(current, best)` run of consecutive days with at least one answer. The
/// current run stays alive through today, so it doesn't read zero in the morning.
pub fn streaks(activity: &Activity, today: i32) -> (u32, u32) {
    let active: Vec<i32> = activity
        .iter()
        .filter(|(_, a)| a.studied())
        .map(|(d, _)| *d)
        .collect();
    let mut best = 0;
    let mut run = 0;
    let mut previous = i32::MIN;
    for &d in &active {
        run = if previous != i32::MIN && d == previous + 1 { run + 1 } else { 1 };
        best = best.max(run);
        previous = d;
    }
    let mut current = 0;
    let mut day = if active.last() == Some(&today) { today } else { today - 1 };
    while active.binary_search(&day).is_ok() {
        current += 1;
        day -= 1;
    }
    (current, best)
}

/// The last `n` days, oldest first, including days without activity.
pub fn recent(activity: &Activity, today: i32, n: usize) -> Vec<(i32, DayActivity)> {
    (0..n as i32)
        .rev()
        .map(|back| {
            let day = today - back;
            (day, activity.get(&day).copied().unwrap_or_default())
        })
        .collect()
}

/// Jar number (0-based), gems in the current jar, and gems still missing.
pub fn jar(gems: u64) -> (u64, u64, u64) {
    (gems / GEMS_PER_LEVEL, gems % GEMS_PER_LEVEL, GEMS_PER_LEVEL - gems % GEMS_PER_LEVEL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(days: &[i32]) -> Activity {
        days.iter()
            .map(|&d| (d, DayActivity { passes: 1, ..Default::default() }))
            .collect()
    }

    #[test]
    fn streaks_count_runs() {
        assert_eq!(streaks(&act(&[]), 100), (0, 0));
        assert_eq!(streaks(&act(&[98, 99, 100]), 100), (3, 3));
        // Nothing yet today: yesterday's run still counts.
        assert_eq!(streaks(&act(&[97, 98, 99]), 100), (3, 3));
        // Missed a whole day: the run is broken, the best is kept.
        assert_eq!(streaks(&act(&[90, 91, 92, 93, 98]), 100), (0, 4));
        let mut a = act(&[100]);
        a.insert(99, DayActivity::default()); // a day with zero answers breaks it
        assert_eq!(streaks(&a, 100), (1, 1));
    }

    #[test]
    fn recent_fills_gaps() {
        let r = recent(&act(&[99]), 100, 3);
        assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), [98, 99, 100]);
        assert_eq!(r.iter().map(|x| x.1.passes).collect::<Vec<_>>(), [0, 1, 0]);
    }

    #[test]
    fn jars_fill_and_roll_over() {
        assert_eq!(jar(0), (0, 0, GEMS_PER_LEVEL));
        assert_eq!(jar(GEMS_PER_LEVEL - 1), (0, GEMS_PER_LEVEL - 1, 1));
        assert_eq!(jar(GEMS_PER_LEVEL), (1, 0, GEMS_PER_LEVEL));
    }

    #[test]
    fn today_is_plausible() {
        assert!(today() > 739_000); // after 2024
        assert!(day_label(today()).0 >= 1);
    }
}
