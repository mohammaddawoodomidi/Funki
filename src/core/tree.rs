// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Progress Tree: how big it is (from the cards learned) and how healthy it is (from how
//! recently the learner studied). Pure functions, so the drawing code stays simple and the rules
//! can be tested.

use super::milestones::FULL_TREE;

/// The growth stages, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// One leaf out of the ground.
    Seed,
    /// A stem rises.
    Sprout,
    /// The first leaves.
    Seedling,
    /// Branches.
    Sapling,
    /// A fuller crown.
    Young,
    /// Fruit appears.
    Fruiting,
    /// Fully grown, at 5,000 cards.
    Grown,
    /// Keeps growing beyond that.
    Ancient,
}

pub const STAGES: [(u32, Stage); 8] = [
    (0, Stage::Seed),
    (1, Stage::Sprout),
    (25, Stage::Seedling),
    (150, Stage::Sapling),
    (900, Stage::Young),
    (2_200, Stage::Fruiting),
    (FULL_TREE, Stage::Grown),
    (10_000, Stage::Ancient),
];

impl Stage {
    pub fn index(self) -> usize {
        STAGES.iter().position(|&(_, s)| s == self).unwrap_or(0)
    }
}

pub fn stage_for(learned: u32) -> Stage {
    STAGES.iter().rev().find(|&&(from, _)| learned >= from).map_or(Stage::Seed, |&(_, s)| s)
}

/// The next stage and the cards still needed for it.
pub fn next_stage(learned: u32) -> Option<(Stage, u32)> {
    STAGES.iter().find(|&&(from, _)| learned < from).map(|&(from, s)| (s, from - learned))
}

/// Everything the drawing needs to know about size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Growth {
    pub stage: Stage,
    /// Branch generations that exist: 0 is just a stem, 7 a full crown. Fractions grow in smoothly.
    pub levels: f32,
    /// How tall the trunk is compared with a full-grown one (0 to 1).
    pub trunk: f32,
    /// How full of leaves the tree is (0 to 1).
    pub leaves: f32,
    /// How much fruit it carries (0 to 1).
    pub fruit: f32,
    /// Overall scale: 1 when fully grown, up to 1.25 beyond.
    pub size: f32,
    /// Pairs of leaves along the stem before there are any branches.
    pub leaf_pairs: f32,
}

/// Linear interpolation through `(x, y)` points sorted by x; flat beyond the ends.
fn through(points: &[(f32, f32)], x: f32) -> f32 {
    if x <= points[0].0 {
        return points[0].1;
    }
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    points[points.len() - 1].1
}

pub fn growth(learned: u32) -> Growth {
    let l = learned as f32;
    let levels = through(&[(0.0, 0.0), (40.0, 1.0), (150.0, 2.0), (400.0, 3.0), (900.0, 4.0), (1800.0, 5.0), (3200.0, 6.0), (5000.0, 7.0)], l);
    let trunk = through(&[(0.0, 0.06), (1.0, 0.1), (25.0, 0.3), (150.0, 0.5), (900.0, 0.75), (5000.0, 1.0)], l);
    let leaves = through(&[(0.0, 0.0), (25.0, 0.1), (150.0, 0.3), (900.0, 0.6), (2500.0, 0.85), (5000.0, 1.0)], l);
    let fruit = through(&[(2200.0, 0.0), (5000.0, 1.0)], l);
    // Past full growth the tree keeps getting bigger, slowly, up to a quarter more at 20,000.
    let size = 1.0 + 0.25 * through(&[(5000.0, 0.0), (20000.0, 1.0)], l);
    let leaf_pairs = through(&[(0.0, 0.0), (1.0, 0.5), (25.0, 1.0), (150.0, 2.0)], l);
    Growth { stage: stage_for(learned), levels, trunk, leaves, fruit, size, leaf_pairs }
}

/// How the tree looks after days without study.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Thriving,
    Thirsty,
    Drooping,
    Wilted,
    Withered,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Health {
    /// 1 is lush; 0 is bare and brown.
    pub vigor: f32,
    pub condition: Condition,
    /// Full days since the last day of study (0 if studied today).
    pub dry_days: u32,
    /// Studied today, so the tree has been watered.
    pub watered_today: bool,
    /// Days in a row ending today (or yesterday) with study.
    pub streak: u32,
    /// Studying again after a long gap, so the tree is still recovering.
    pub recovering: bool,
}

/// `active` holds the days (as day numbers) on which the learner studied or took a test.
/// Days after `today` (a clock set back) are ignored.
pub fn health(active: &[i32], today: i32) -> Health {
    let today = i64::from(today);
    let mut days: Vec<i64> = active.iter().map(|&d| i64::from(d)).filter(|&d| d <= today).collect();
    days.sort_unstable();
    days.dedup();
    let Some(&last) = days.last() else {
        // Nothing studied yet: a fresh seed is healthy.
        return Health { vigor: 1.0, condition: Condition::Thriving, dry_days: 0, watered_today: false, streak: 0, recovering: false };
    };
    let dry = (today - last).clamp(0, i64::from(u32::MAX)) as u32;
    let watered_today = last == today;

    // The streak of consecutive days ending at the last study day, and the gap before it.
    let mut streak = 1u32;
    let mut i = days.len() - 1;
    while i > 0 && days[i] - days[i - 1] == 1 {
        streak += 1;
        i -= 1;
    }
    let gap_before = if i > 0 { (days[i] - days[i - 1] - 1).clamp(0, i64::from(u32::MAX)) as u32 } else { 0 };

    let mut vigor = through(&[(0.0, 1.0), (1.0, 1.0), (3.0, 0.8), (7.0, 0.5), (14.0, 0.2), (30.0, 0.0)], dry as f32);
    let mut recovering = false;
    if dry <= 1 && gap_before >= 4 {
        // Back after a long break: health returns over three days of study.
        let cap = match streak {
            1 => 0.55,
            2 => 0.8,
            _ => 1.0,
        };
        if cap < vigor {
            vigor = cap;
            recovering = true;
        }
    }
    let condition = match vigor {
        v if v >= 0.9 => Condition::Thriving,
        v if v >= 0.65 => Condition::Thirsty,
        v if v >= 0.4 => Condition::Drooping,
        v if v >= 0.15 => Condition::Wilted,
        _ => Condition::Withered,
    };
    Health { vigor, condition, dry_days: dry, watered_today, streak: if dry <= 1 { streak } else { 0 }, recovering }
}

/// Minutes after midnight (local time) when the tree's day begins and ends.
pub const DAWN: u32 = 6 * 60;
pub const DUSK: u32 = 18 * 60;

/// Whether the tree scene shows night, from the local time of day in minutes after midnight. The
/// scene follows the clock of the computer, not the colour theme.
pub fn is_night(minutes: u32) -> bool {
    let m = minutes % (24 * 60);
    !(DAWN..DUSK).contains(&m)
}

/// How long the dawn and the dusk last, in minutes. The light changes during this time, centred
/// on [`DAWN`] and [`DUSK`].
pub const TWILIGHT: u32 = 90;

/// How bright the sky is, from 0.0 (night) to 1.0 (day), changing smoothly through dawn and dusk.
/// It is exactly one half at [`DAWN`] and [`DUSK`], so `daylight(m) < 0.5` is [`is_night`].
pub fn daylight(minutes: u32) -> f32 {
    let m = (minutes % (24 * 60)) as f32;
    let half = TWILIGHT as f32 / 2.0;
    let ramp = |from: f32| {
        let t = ((m - from) / TWILIGHT as f32).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let up = ramp(DAWN as f32 - half);
    let down = ramp(DUSK as f32 - half);
    (up - down).clamp(0.0, 1.0)
}

/// How far the sun (by day) or the moon (by night) has travelled across the sky, 0.0 at rising
/// and 1.0 at setting.
pub fn sky_progress(minutes: u32) -> f32 {
    let m = minutes % (24 * 60);
    if (DAWN..DUSK).contains(&m) {
        (m - DAWN) as f32 / (DUSK - DAWN) as f32
    } else {
        let night_length = 24 * 60 - (DUSK - DAWN);
        let since = if m >= DUSK { m - DUSK } else { m + 24 * 60 - DUSK };
        since as f32 / night_length as f32
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn light_changes_smoothly_and_agrees_with_night() {
        use super::*;
        assert!(daylight(0) < 0.001 && daylight(12 * 60) > 0.999 && daylight(23 * 60 + 59) < 0.001);
        assert!((daylight(DAWN) - 0.5).abs() < 1e-5 && (daylight(DUSK) - 0.5).abs() < 1e-5);
        let mut last = daylight(0);
        for m in 1..24 * 60 {
            let now = daylight(m);
            assert!((0.0..=1.0).contains(&now));
            // No jumps: a minute changes the light by a few percent at most.
            assert!((now - last).abs() < 0.05, "jump at minute {m}: {last} -> {now}");
            last = now;
            if m != DAWN && m != DUSK {
                assert_eq!(is_night(m), now < 0.5, "minute {m}");
            }
        }
        assert_eq!(daylight(24 * 60 + 12 * 60), daylight(12 * 60), "the day wraps around");
    }

    #[test]
    fn the_sun_and_moon_cross_the_sky() {
        use super::*;
        assert_eq!(sky_progress(DAWN), 0.0);
        assert!((sky_progress(12 * 60) - 0.5).abs() < 1e-5);
        assert!(sky_progress(DUSK - 1) < 1.0 && sky_progress(DUSK - 1) > 0.99);
        assert_eq!(sky_progress(DUSK), 0.0, "the moon rises at dusk");
        assert!(sky_progress(0) > 0.0 && sky_progress(0) < 1.0);
        assert!(sky_progress(DAWN - 1) > 0.99);
        let mut last = -1.0;
        for m in DAWN..DUSK {
            let p = sky_progress(m);
            assert!(p > last);
            last = p;
        }
    }

    #[test]
    fn night_follows_the_clock() {
        use super::{DAWN, DUSK, is_night};
        assert!(is_night(0));
        assert!(is_night(DAWN - 1));
        assert!(!is_night(DAWN));
        assert!(!is_night(12 * 60));
        assert!(!is_night(DUSK - 1));
        assert!(is_night(DUSK));
        assert!(is_night(23 * 60 + 59));
        assert!(is_night(24 * 60), "a full day wraps around to midnight");
    }

    use super::*;

    #[test]
    fn stages_follow_cards_learned() {
        assert_eq!(stage_for(0), Stage::Seed);
        assert_eq!(stage_for(1), Stage::Sprout);
        assert_eq!(stage_for(24), Stage::Sprout);
        assert_eq!(stage_for(25), Stage::Seedling);
        assert_eq!(stage_for(4_999), Stage::Fruiting);
        assert_eq!(stage_for(5_000), Stage::Grown);
        assert_eq!(stage_for(10_000), Stage::Ancient);
        assert_eq!(stage_for(u32::MAX), Stage::Ancient);
        assert_eq!(next_stage(0), Some((Stage::Sprout, 1)));
        assert_eq!(next_stage(10_000), None);
    }

    #[test]
    fn growth_only_ever_increases() {
        let mut last = growth(0);
        for n in (0..30_000).step_by(37) {
            let g = growth(n);
            assert!(g.levels >= last.levels && g.trunk >= last.trunk && g.leaves >= last.leaves && g.fruit >= last.fruit && g.size >= last.size, "at {n}");
            last = g;
        }
    }

    #[test]
    fn a_new_tree_is_a_single_leaf_and_a_full_tree_is_complete() {
        let seed = growth(0);
        assert_eq!((seed.levels, seed.leaves, seed.fruit), (0.0, 0.0, 0.0));
        assert!(seed.trunk < 0.1);
        let full = growth(5_000);
        assert_eq!((full.levels, full.trunk, full.leaves, full.fruit, full.size), (7.0, 1.0, 1.0, 1.0, 1.0));
        assert!(growth(20_000).size > 1.2 && growth(10_000_000).size <= 1.25 + f32::EPSILON);
        assert_eq!(growth(2_000).fruit, 0.0);
    }

    #[test]
    fn studying_every_day_keeps_the_tree_thriving() {
        let h = health(&[8, 9, 10], 10);
        assert_eq!(h.condition, Condition::Thriving);
        assert!(h.watered_today && !h.recovering);
        assert_eq!(h.streak, 3);
        // Not yet studied today, but yesterday counts.
        let h = health(&[8, 9, 10], 11);
        assert_eq!(h.condition, Condition::Thriving);
        assert!(!h.watered_today);
    }

    #[test]
    fn a_long_break_withers_the_tree() {
        let mut last = 2.0;
        for gap in 0..40 {
            let v = health(&[100], 100 + gap).vigor;
            assert!(v <= last, "vigor never rises as days pass");
            last = v;
        }
        assert_eq!(health(&[100], 103).condition, Condition::Thirsty);
        assert_eq!(health(&[100], 107).condition, Condition::Drooping);
        assert_eq!(health(&[100], 112).condition, Condition::Wilted);
        assert_eq!(health(&[100], 140).condition, Condition::Withered);
        assert_eq!(health(&[100], 140).vigor, 0.0);
    }

    #[test]
    fn the_tree_recovers_over_three_days_of_study() {
        let one = health(&[10, 40], 40);
        assert!(one.recovering && (one.vigor - 0.55).abs() < 1e-6);
        let two = health(&[10, 40, 41], 41);
        assert!(two.recovering && two.vigor > one.vigor);
        let three = health(&[10, 40, 41, 42], 42);
        assert!(!three.recovering && three.vigor == 1.0);
    }

    #[test]
    fn edge_cases_are_calm() {
        // Nothing studied yet: healthy, not withered.
        assert_eq!(health(&[], 100).condition, Condition::Thriving);
        // A clock set back: days in the future are ignored.
        let h = health(&[200, 201], 100);
        assert_eq!(h.condition, Condition::Thriving);
        assert_eq!(h.dry_days, 0);
        // Unsorted, repeated days.
        assert_eq!(health(&[5, 3, 5, 4, 3], 5).streak, 3);
        // Day numbers at the limits do not overflow.
        let _ = health(&[i32::MIN, i32::MAX], i32::MAX);
        let _ = health(&[i32::MIN], i32::MAX);
    }
}
