// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Which cards a test asks about.
//!
//! A test is made for the learning method in use, from what that method knows about each card:
//!
//! * **Funki method**: cards you miss often, missed last time, or have not seen for a while.
//! * **SM-2**: cards in (re)learning, overdue ones, low-ease ones and ones you have lapsed on.
//! * **FSRS**: cards with the lowest chance of being remembered today, measured against your
//!   retention goal, with harder cards counting a little more.
//!
//! Two restrictions apply. Only cards you have **already studied** are asked, since a test about
//! cards you never met says nothing (unless the learner allows it in the settings). And the cards
//! come from the chosen deck and its sub-decks only; other decks, and the unstudied cards of this
//! one, still supply wrong answers to choose from. Fewer studied cards than questions wanted
//! just means a shorter test; with none, there is no test.
//!
//! The choice is a weighted draw, so what needs work comes up more often but never every time, and
//! no two tests are the same. An exam flattens the weights, so that it stays a fair sample of
//! everything studied and not only of what is weak.

use super::model::{Algorithm, CardProgress};
use super::sched::{self, Phase, Sched};
use std::collections::HashMap;


/// How much a card needs testing, from 0 (solid) to 1 (most at risk); `None` if the learner has
/// not studied it with this method (see [`Plan`] for cards studied with another one).
pub fn need(
    algo: Algorithm,
    progress: Option<&CardProgress>,
    scheduled: Option<&Sched>,
    now_ms: i64,
    today: i32,
    opts: &sched::Options,
) -> Option<f32> {
    let n = match algo {
        Algorithm::Funki => {
            let p = progress.filter(|p| p.passes + p.repeats > 0)?;
            let answers = f64::from(p.passes + p.repeats);
            let miss_rate = f64::from(p.repeats) / answers;
            let missed_last = if p.passed { 0.0 } else { 0.35 };
            let idle_days = ((now_ms - p.last_seen).max(0) as f64) / 86_400_000.0;
            0.4 * miss_rate + missed_last + 0.25 * (idle_days / 30.0).min(1.0)
        }
        Algorithm::Sm2 => {
            let s = scheduled?;
            if s.phase != Phase::Review {
                0.9
            } else {
                let overdue = f64::from((today - s.due_on(today)).max(0)) / f64::from(s.interval.max(1));
                let ease = (f64::from(2500_i32 - i32::from(s.ease.clamp(1300, 2500))) / 1200.0).clamp(0.0, 1.0);
                let lapsed = (f64::from(s.lapses) / f64::from(s.reps.max(1))).min(1.0);
                0.1 + 0.35 * overdue.min(1.0) + 0.3 * ease + 0.25 * lapsed
            }
        }
        Algorithm::Fsrs => {
            let s = scheduled?;
            if s.phase != Phase::Review || s.stability <= 0.0 || !s.stability.is_finite() {
                0.9
            } else {
                let recall = sched::retrievability(today.saturating_sub(s.last_day), s.stability);
                // At the retention goal the risk is one half; lower recall pushes it towards one.
                let risk = ((1.0 - recall) / (1.0 - opts.retention).max(0.01)).clamp(0.0, 2.0) / 2.0;
                let hard = ((s.difficulty - 1.0) / 9.0).clamp(0.0, 1.0);
                0.8 * risk + 0.2 * hard
            }
        }
    };
    Some(if n.is_finite() { n.clamp(0.0, 1.0) as f32 } else { 0.5 })
}

/// What a card with no record under the current method weighs when it was studied with another.
pub const OTHER_METHOD_NEED: f32 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Each card that may be asked, with its weight. Cards not listed are not asked.
    pub weights: HashMap<u64, f32>,
    /// How many of the deck's usable cards had been studied.
    pub studied: usize,
}

/// Weights for the cards of a test. `cards` holds each usable card of the chosen deck with its
/// [`need`] (`None` for a card never studied). `size` is the number of questions wanted; `exam`
/// makes the weights flatter; `allow_unstudied` lets never-studied cards in (at an average weight,
/// so they mix with the rest) instead of leaving them out.
pub fn plan(cards: impl IntoIterator<Item = (u64, Option<f32>)>, exam: bool, allow_unstudied: bool) -> Plan {
    let floor = if exam { 0.6 } else { 0.15 };
    let mut weights = HashMap::new();
    let mut studied = 0;
    for (id, need) in cards {
        match need {
            Some(n) => {
                studied += 1;
                weights.insert(id, floor + n.clamp(0.0, 1.0));
            }
            None if allow_unstudied => {
                weights.insert(id, floor + OTHER_METHOD_NEED);
            }
            None => {}
        }
    }
    Plan { weights, studied }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn review(ease: u16, interval: u32, due_day: i32, last_day: i32, stability: f64, difficulty: f64, lapses: u32, reps: u32) -> Sched {
        Sched { phase: Phase::Review, ease, interval, due_day, last_day, stability, difficulty, lapses, reps, ..Sched::default() }
    }

    const DAY: i64 = 86_400_000;

    #[test]
    fn the_funki_method_looks_at_misses_and_time_since_seen() {
        let opts = sched::Options::default();
        let now = 100 * DAY;
        let go = |p: CardProgress| need(Algorithm::Funki, Some(&p), None, now, 100, &opts);
        assert_eq!(need(Algorithm::Funki, None, None, now, 100, &opts), None, "never answered");
        assert_eq!(go(CardProgress::default()), None);
        let solid = go(CardProgress { passes: 9, repeats: 0, passed: true, last_seen: now }).unwrap();
        let shaky = go(CardProgress { passes: 3, repeats: 3, passed: true, last_seen: now }).unwrap();
        let missed = go(CardProgress { passes: 3, repeats: 3, passed: false, last_seen: now }).unwrap();
        let stale = go(CardProgress { passes: 9, repeats: 0, passed: true, last_seen: now - 60 * DAY }).unwrap();
        assert!(solid < shaky && shaky < missed, "{solid} {shaky} {missed}");
        assert!(solid < stale);
        assert!(missed <= 1.0 && solid >= 0.0);
    }

    #[test]
    fn sm2_looks_at_learning_state_lateness_ease_and_lapses() {
        let opts = sched::Options::default();
        let today = 500;
        let go = |s: Sched| need(Algorithm::Sm2, None, Some(&s), 0, today, &opts).unwrap();
        let fine = go(review(2500, 20, today + 10, today - 10, 0.0, 0.0, 0, 8));
        let overdue = go(review(2500, 20, today - 20, today - 40, 0.0, 0.0, 0, 8));
        let hard = go(review(1300, 20, today + 10, today - 10, 0.0, 0.0, 0, 8));
        let lapsed = go(review(2500, 20, today + 10, today - 10, 0.0, 0.0, 4, 8));
        let learning = go(Sched { phase: Phase::Learning, ..Sched::default() });
        assert!(fine < overdue && fine < hard && fine < lapsed);
        assert!(learning > overdue);
        assert!(need(Algorithm::Sm2, Some(&CardProgress { passes: 5, ..Default::default() }), None, 0, today, &opts).is_none(), "SM-2 only counts cards SM-2 has seen");
    }

    #[test]
    fn fsrs_asks_most_about_what_you_are_least_likely_to_remember() {
        let today = 1000;
        let go = |last: i32, stability: f64, difficulty: f64, retention: u8| {
            let opts = sched::Options::from_percent(retention);
            need(Algorithm::Fsrs, None, Some(&review(0, 30, today, last, stability, difficulty, 0, 5)), 0, today, &opts).unwrap()
        };
        let fresh = go(today, 30.0, 5.0, 90);
        let aging = go(today - 30, 30.0, 5.0, 90);
        let forgotten = go(today - 400, 30.0, 5.0, 90);
        assert!(fresh < aging && aging < forgotten, "{fresh} {aging} {forgotten}");
        assert!(go(today - 30, 30.0, 9.0, 90) > go(today - 30, 30.0, 2.0, 90), "difficulty counts a little");
        assert!(go(today - 20, 30.0, 5.0, 97) > go(today - 20, 30.0, 5.0, 70), "a higher goal makes the same gap riskier");
        // Corrupt numbers never give NaN or an out-of-range weight.
        for bad in [f64::NAN, -1.0, 0.0, f64::INFINITY] {
            let n = go(today - 5, bad, bad, 90);
            assert!((0.0..=1.0).contains(&n), "{bad} gave {n}");
        }
    }

    #[test]
    fn only_studied_cards_are_asked_unless_the_learner_allows_more() {
        let cards: Vec<(u64, Option<f32>)> = (0..10).map(|i| (i, (i < 6).then_some(0.5))).collect();
        let p = plan(cards.clone(), false, false);
        assert_eq!(p.studied, 6);
        assert_eq!(p.weights.len(), 6);
        assert!(p.weights.keys().all(|id| *id < 6));
        // Even one studied card is enough for a (short) test, and three are not topped up.
        let few: Vec<(u64, Option<f32>)> = (0..10).map(|i| (i, (i < 3).then_some(0.5))).collect();
        let p = plan(few, false, false);
        assert!(p.studied == 3 && p.weights.len() == 3);
        // Nothing studied at all: nothing to ask.
        let none = plan(vec![(1, None), (2, None)], false, false);
        assert!(none.studied == 0 && none.weights.is_empty());
        // With the option on, unstudied cards join, at an average weight.
        let all = plan(cards, false, true);
        assert_eq!(all.studied, 6);
        assert_eq!(all.weights.len(), 10);
        assert!((all.weights[&9] - (0.15 + OTHER_METHOD_NEED)).abs() < 1e-6);
        assert!(plan(Vec::<(u64, Option<f32>)>::new(), true, false).weights.is_empty());
    }

    #[test]
    fn an_exam_is_flatter_than_practice() {
        let cards = vec![(1, Some(0.0)), (2, Some(1.0)), (3, Some(0.5)), (4, Some(0.5)), (5, Some(0.5))];
        let practice = plan(cards.clone(), false, false);
        let exam = plan(cards, true, false);
        let ratio = |p: &Plan| p.weights[&2] / p.weights[&1];
        assert!(ratio(&practice) > 5.0 && ratio(&exam) < 3.0, "{} {}", ratio(&practice), ratio(&exam));
    }
}
