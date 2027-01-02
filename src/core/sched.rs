// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Optional spaced-repetition schedulers: Anki's classic SM-2 and FSRS.
//!
//! Funki has two answers, Pass and Repeat, so they stand for Anki's Good and Again; there is no
//! Hard or Easy. Everything here is plain arithmetic on a card's saved state, so it can be
//! tested without a screen or a clock: the caller passes the time and the day number.
//!
//! * A card the method has not seen yet is **new**. Its first answers walk through short
//!   **learning steps** (1 minute, then 10 minutes); the last step graduates it to **review**.
//! * A review card comes back after a number of **days**. Repeat sends it to **relearning**
//!   (one step of 10 minutes) and shortens its next interval.
//! * Waits of minutes are only recorded as due times; during a session a card returns after a few
//!   other cards (see [`super::session`]), so nobody sits waiting.
//! * Each method keeps its own state per card, so switching methods never loses or mixes anything.
//!
//! SM-2 follows Anki's classic scheduler (without its random fuzz); FSRS follows the reference
//! implementation `py-fsrs` 6.x with its default parameters (without fuzz), which uses the same
//! formulas as Anki's FSRS. The tests below compare FSRS step by step with outputs of that
//! reference.

use super::model::Algorithm;
use serde::{Deserialize, Serialize};

pub const MIN_RETENTION: u8 = 70;
pub const MAX_RETENTION: u8 = 97;
pub const MAX_NEW_PER_DAY: u16 = 500;
/// Longest wait between two reviews, in days (Anki's default: 100 years).
pub const MAX_INTERVAL: u32 = 36_500;
/// Learning steps in minutes; the first answers of a new card, and of a card that was forgotten.
pub const LEARNING_STEPS: [u32; 2] = [1, 10];
pub const RELEARNING_STEPS: [u32; 1] = [10];
/// Cards in a step that is due within this many minutes are offered in a session already, as
/// Anki's "learn ahead" does.
pub const LEARN_AHEAD_MINUTES: i64 = 20;

const MINUTE_MS: i64 = 60_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Learning,
    Review,
    Relearning,
}

/// What a method remembers about one card.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Sched {
    pub phase: Phase,
    /// Which learning or relearning step comes next.
    pub step: u8,
    /// When a card in a step is due (milliseconds since 1970).
    pub due_ms: i64,
    /// The day a review card is due (see [`super::stats::today`]).
    pub due_day: i32,
    /// The last interval, in days.
    pub interval: u32,
    /// SM-2: the ease factor in thousandths (2500 = 250 %).
    pub ease: u16,
    /// FSRS: how long, in days, the memory lasts until recall drops to 90 %.
    pub stability: f64,
    /// FSRS: how hard the card is, from 1 to 10.
    pub difficulty: f64,
    /// The day of the latest answer.
    pub last_day: i32,
    pub lapses: u32,
    pub reps: u32,
}

/// What the learner can set (besides the method itself).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// FSRS: the wanted chance of remembering a card when it comes back, 0.70 to 0.97.
    pub retention: f64,
}

impl Options {
    pub fn from_percent(percent: u8) -> Self {
        Self { retention: f64::from(percent.clamp(MIN_RETENTION, MAX_RETENTION)) / 100.0 }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::from_percent(90)
    }
}

impl Sched {
    /// Whether the card should be offered at `now_ms` on day `today`.
    pub fn is_due(&self, now_ms: i64, today: i32) -> bool {
        match self.phase {
            Phase::Review => self.due_on(today) <= today,
            Phase::Learning | Phase::Relearning => self.due_ms <= now_ms + LEARN_AHEAD_MINUTES * MINUTE_MS,
        }
    }

    /// The day a review card is due. A clock that was set back must not push cards years away:
    /// a card is never due later than one full interval from today.
    pub fn due_on(&self, today: i32) -> i32 {
        self.due_day.min(today.saturating_add(i32::try_from(self.interval.max(1)).unwrap_or(i32::MAX)))
    }

    /// Days until a review card is due (0 or less: due now).
    pub fn days_left(&self, today: i32) -> i32 {
        self.due_on(today).saturating_sub(today)
    }
}

/// How long until a card comes back after an answer, for showing on the buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Minutes(u32),
    Days(u32),
}

impl Sched {
    pub fn wait(&self, now_ms: i64, today: i32) -> Wait {
        match self.phase {
            Phase::Review => Wait::Days(u32::try_from(self.days_left(today).max(1)).unwrap_or(1)),
            _ => Wait::Minutes(u32::try_from(((self.due_ms - now_ms) / MINUTE_MS).max(1)).unwrap_or(1)),
        }
    }
}

/// The card's state after answering. `prev` is `None` for a card the method has not seen.
/// `today` is the number of the day of `now_ms` on the learner's own calendar.
pub fn review(algo: Algorithm, prev: Option<&Sched>, pass: bool, now_ms: i64, today: i32, opts: &Options) -> Sched {
    match algo {
        Algorithm::Sm2 => sm2(prev, pass, now_ms, today),
        Algorithm::Fsrs => fsrs(prev, pass, now_ms, today, opts),
        Algorithm::Funki => prev.copied().unwrap_or_default(),
    }
}

fn step_due(now_ms: i64, minutes: u32) -> i64 {
    now_ms.saturating_add(i64::from(minutes) * MINUTE_MS)
}

fn review_state(s: &mut Sched, today: i32, interval: u32) {
    s.phase = Phase::Review;
    s.step = 0;
    s.interval = interval.clamp(1, MAX_INTERVAL);
    s.due_day = today.saturating_add(i32::try_from(s.interval).unwrap_or(i32::MAX));
}

// ---------------------------------------------------------------- SM-2 (Anki's classic scheduler)

pub const SM2_START_EASE: u16 = 2500;
pub const SM2_MIN_EASE: u16 = 1300;
const SM2_LAPSE_EASE: u16 = 200;
/// Interval of the first review after learning, and after relearning (Anki's defaults: 1 day).
const SM2_GRADUATING_DAYS: u32 = 1;

fn sm2(prev: Option<&Sched>, pass: bool, now_ms: i64, today: i32) -> Sched {
    let mut s = prev.copied().unwrap_or(Sched { ease: SM2_START_EASE, ..Sched::default() });
    if s.ease == 0 {
        s.ease = SM2_START_EASE;
    }
    let overdue = today.saturating_sub(s.due_day).max(0);
    let was = s.phase;
    s.reps = s.reps.saturating_add(1);
    s.last_day = today;
    match was {
        Phase::Learning | Phase::Relearning => {
            let steps: &[u32] = if was == Phase::Learning { &LEARNING_STEPS } else { &RELEARNING_STEPS };
            if pass && usize::from(s.step) + 1 >= steps.len() {
                // Out of steps: back to normal reviews. A relearned card keeps the interval it was
                // given when it was forgotten.
                let interval = if was == Phase::Learning { SM2_GRADUATING_DAYS } else { s.interval.max(1) };
                review_state(&mut s, today, interval);
            } else {
                s.step = if pass { s.step + 1 } else { 0 };
                s.due_ms = step_due(now_ms, steps[usize::from(s.step).min(steps.len() - 1)]);
            }
        }
        Phase::Review => {
            if pass {
                // Overdue cards get half of the days they waited, as in Anki.
                let grown = ((f64::from(s.interval) + f64::from(overdue) / 2.0) * f64::from(s.ease) / 1000.0).round();
                let grown = if grown.is_finite() { grown.clamp(0.0, f64::from(MAX_INTERVAL)) as u32 } else { MAX_INTERVAL };
                let interval = grown.max(s.interval.saturating_add(1));
                review_state(&mut s, today, interval);
            } else {
                // Forgotten: ease drops, the interval restarts at one day after relearning.
                s.lapses = s.lapses.saturating_add(1);
                s.ease = s.ease.saturating_sub(SM2_LAPSE_EASE).max(SM2_MIN_EASE);
                s.phase = Phase::Relearning;
                s.step = 0;
                s.interval = 1;
                s.due_ms = step_due(now_ms, RELEARNING_STEPS[0]);
            }
        }
    }
    s
}

// ---------------------------------------------------------------- FSRS (reference: py-fsrs 6.x)

/// The default parameters of FSRS 6 (21 numbers).
const W: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835, 0.0614, 0.2629, 1.6483, 0.6014,
    1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];
const STABILITY_MIN: f64 = 0.001;

fn decay() -> f64 {
    -W[20]
}
fn factor() -> f64 {
    0.9_f64.powf(1.0 / decay()) - 1.0
}

/// The chance of remembering a card `elapsed_days` after the last answer.
pub fn retrievability(elapsed_days: i32, stability: f64) -> f64 {
    (1.0 + factor() * f64::from(elapsed_days.max(0)) / stability).powf(decay())
}

fn next_interval(stability: f64, retention: f64) -> u32 {
    let days = (stability / factor() * (retention.powf(1.0 / decay()) - 1.0)).round_ties_even();
    if days.is_finite() { days.clamp(1.0, f64::from(MAX_INTERVAL)) as u32 } else { MAX_INTERVAL }
}

/// `rating` is 1 (Again) or 3 (Good).
fn initial_difficulty(rating: i32, clamp: bool) -> f64 {
    let d = W[4] - (W[5] * f64::from(rating - 1)).exp() + 1.0;
    if clamp { d.clamp(1.0, 10.0) } else { d }
}

fn short_term_stability(stability: f64, rating: i32) -> f64 {
    let mut increase = (W[17] * f64::from(rating - 3) + W[17] * W[18]).exp() * stability.powf(-W[19]);
    if rating >= 2 {
        increase = increase.max(1.0);
    }
    (stability * increase).max(STABILITY_MIN)
}

fn next_difficulty(difficulty: f64, rating: i32) -> f64 {
    let easy = initial_difficulty(4, false);
    let delta = -(W[6] * f64::from(rating - 3));
    let damped = difficulty + (10.0 - difficulty) * delta / 9.0;
    (W[7] * easy + (1.0 - W[7]) * damped).clamp(1.0, 10.0)
}

fn next_stability(difficulty: f64, stability: f64, retrievability: f64, rating: i32) -> f64 {
    let next = if rating == 1 {
        let long_term = W[11] * difficulty.powf(-W[12]) * ((stability + 1.0).powf(W[13]) - 1.0) * ((1.0 - retrievability) * W[14]).exp();
        let short_term = stability / (W[17] * W[18]).exp();
        long_term.min(short_term)
    } else {
        stability * (1.0 + W[8].exp() * (11.0 - difficulty) * stability.powf(-W[9]) * (((1.0 - retrievability) * W[10]).exp() - 1.0))
    };
    next.max(STABILITY_MIN)
}

fn fsrs(prev: Option<&Sched>, pass: bool, now_ms: i64, today: i32, opts: &Options) -> Sched {
    let rating = if pass { 3 } else { 1 };
    let mut s = prev.copied().unwrap_or_default();
    let known = prev.is_some() && s.stability > 0.0 && s.difficulty > 0.0;
    let elapsed = today.saturating_sub(s.last_day).max(0);
    let was = s.phase;
    s.reps = s.reps.saturating_add(1);

    // First, what the answer does to the memory model.
    if !known {
        s.stability = W[(rating - 1) as usize].max(STABILITY_MIN);
        s.difficulty = initial_difficulty(rating, true);
    } else {
        let short = elapsed < 1;
        s.stability = if short {
            short_term_stability(s.stability, rating)
        } else {
            next_stability(s.difficulty, s.stability, retrievability(elapsed, s.stability), rating)
        };
        s.difficulty = next_difficulty(s.difficulty, rating);
    }
    s.last_day = today;

    // Then where the card goes.
    match was {
        Phase::Learning | Phase::Relearning => {
            let steps: &[u32] = if was == Phase::Learning { &LEARNING_STEPS } else { &RELEARNING_STEPS };
            if pass && usize::from(s.step) + 1 >= steps.len() {
                {
                    let days = next_interval(s.stability, opts.retention);
                    review_state(&mut s, today, days);
                }
            } else {
                s.step = if pass { s.step + 1 } else { 0 };
                s.due_ms = step_due(now_ms, steps[usize::from(s.step).min(steps.len() - 1)]);
            }
        }
        Phase::Review => {
            if pass {
                {
                    let days = next_interval(s.stability, opts.retention);
                    review_state(&mut s, today, days);
                }
            } else {
                s.lapses = s.lapses.saturating_add(1);
                s.phase = Phase::Relearning;
                s.step = 0;
                s.due_ms = step_due(now_ms, RELEARNING_STEPS[0]);
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: i64 = 86_400_000;
    fn day_of(ms: i64) -> i32 {
        (ms / DAY_MS) as i32
    }
    const T0: i64 = 1_767_603_600_000; // 2026-01-05 09:00 UTC

    #[test]
    fn sm2_walks_a_new_card_through_its_steps_then_grows_the_interval() {
        let now = T0;
        let today = day_of(now);
        let a = review(Algorithm::Sm2, None, true, now, today, &Options::default());
        assert_eq!((a.phase, a.step), (Phase::Learning, 1));
        assert_eq!(a.due_ms, now + 10 * MINUTE_MS);
        let b = review(Algorithm::Sm2, Some(&a), true, now + 10 * MINUTE_MS, today, &Options::default());
        assert_eq!((b.phase, b.interval, b.ease), (Phase::Review, 1, 2500));
        assert_eq!(b.due_day, today + 1);
        // 1 day -> 3 days (1 x 2.5 rounds up) -> 8 -> 20 -> 50
        let mut s = b;
        let mut day = today + 1;
        let mut seen = Vec::new();
        for _ in 0..4 {
            s = review(Algorithm::Sm2, Some(&s), true, T0 + i64::from(day - today) * DAY_MS, day, &Options::default());
            seen.push(s.interval);
            day = s.due_day;
        }
        assert_eq!(seen, vec![3, 8, 20, 50]);
    }

    #[test]
    fn sm2_repeat_on_a_new_card_starts_the_steps_over() {
        let today = day_of(T0);
        let a = review(Algorithm::Sm2, None, false, T0, today, &Options::default());
        assert_eq!((a.phase, a.step), (Phase::Learning, 0));
        assert_eq!(a.due_ms, T0 + MINUTE_MS);
        let b = review(Algorithm::Sm2, Some(&a), true, T0, today, &Options::default());
        let c = review(Algorithm::Sm2, Some(&b), false, T0, today, &Options::default());
        assert_eq!((c.phase, c.step), (Phase::Learning, 0));
    }

    #[test]
    fn sm2_forgetting_lowers_ease_to_a_floor_and_relearns_for_a_day() {
        let today = day_of(T0);
        let mut s = Sched { phase: Phase::Review, interval: 30, due_day: today, ease: 2500, ..Sched::default() };
        for expected in [2300, 2100, 1900, 1700, 1500, 1300, 1300] {
            s = review(Algorithm::Sm2, Some(&s), false, T0, today, &Options::default());
            assert_eq!(s.ease, expected);
            assert_eq!((s.phase, s.interval), (Phase::Relearning, 1));
            // Passing the relearning step returns it to review for one day.
            s = review(Algorithm::Sm2, Some(&s), true, T0, today, &Options::default());
            assert_eq!((s.phase, s.interval, s.due_day), (Phase::Review, 1, today + 1));
            s.due_day = today;
        }
        assert_eq!(s.lapses, 7);
    }

    #[test]
    fn sm2_gives_overdue_cards_half_their_delay_and_always_grows() {
        let today = day_of(T0);
        let s = Sched { phase: Phase::Review, interval: 10, due_day: today - 4, ease: 2500, ..Sched::default() };
        let r = review(Algorithm::Sm2, Some(&s), true, T0, today, &Options::default());
        assert_eq!(r.interval, 30); // (10 + 4/2) x 2.5
        // Even a minimum ease never gives a shorter or equal interval.
        let low = Sched { phase: Phase::Review, interval: 1, due_day: today, ease: 1300, ..Sched::default() };
        assert_eq!(review(Algorithm::Sm2, Some(&low), true, T0, today, &Options::default()).interval, 2);
        // And the interval never passes the cap.
        let huge = Sched { phase: Phase::Review, interval: MAX_INTERVAL, due_day: today, ease: 2500, ..Sched::default() };
        assert_eq!(review(Algorithm::Sm2, Some(&huge), true, T0, today, &Options::default()).interval, MAX_INTERVAL);
    }

    #[test]
    fn due_dates_survive_a_clock_that_was_set_back() {
        let today = day_of(T0);
        // Answered while the clock said day +400, due 10 days later; now the clock says today.
        let s = Sched { phase: Phase::Review, interval: 10, due_day: today + 410, ..Sched::default() };
        assert!(!s.is_due(T0, today));
        assert_eq!(s.due_on(today), today + 10);
        assert_eq!(s.days_left(today), 10);
        // A card with a zero interval (damaged file) still waits at least a day.
        let odd = Sched { phase: Phase::Review, interval: 0, due_day: today + 3, ..Sched::default() };
        assert_eq!(odd.due_on(today), today + 1);
    }

    #[test]
    fn steps_are_due_a_little_ahead_but_not_much() {
        let s = Sched { phase: Phase::Learning, due_ms: T0 + 10 * MINUTE_MS, ..Sched::default() };
        assert!(s.is_due(T0, day_of(T0)));
        let far = Sched { phase: Phase::Learning, due_ms: T0 + 25 * MINUTE_MS, ..Sched::default() };
        assert!(!far.is_due(T0, day_of(T0)));
    }

    #[test]
    fn retention_is_kept_in_range_and_changes_intervals() {
        assert_eq!(Options::from_percent(5).retention, 0.70);
        assert_eq!(Options::from_percent(255).retention, 0.97);
        let day = day_of(T0);
        let mut a = review(Algorithm::Fsrs, None, true, T0, day, &Options::from_percent(80));
        let mut b = review(Algorithm::Fsrs, None, true, T0, day, &Options::from_percent(95));
        a = review(Algorithm::Fsrs, Some(&a), true, T0, day, &Options::from_percent(80));
        b = review(Algorithm::Fsrs, Some(&b), true, T0, day, &Options::from_percent(95));
        assert!(a.interval > b.interval, "a lower wanted retention means longer waits ({} vs {})", a.interval, b.interval);
    }

    #[test]
    fn fsrs_values_stay_in_range_whatever_the_answers() {
        let mut s: Option<Sched> = None;
        let mut now = T0;
        // A long, ugly history: alternating and repeated answers, with long gaps.
        for n in 0..400 {
            let pass = !(n % 7 == 0 || n % 11 == 0 || n % 13 == 0);
            let today = day_of(now);
            let next = review(Algorithm::Fsrs, s.as_ref(), pass, now, today, &Options::default());
            assert!(next.stability.is_finite() && next.stability >= STABILITY_MIN, "stability {} at {n}", next.stability);
            assert!((1.0..=10.0).contains(&next.difficulty), "difficulty {} at {n}", next.difficulty);
            assert!((1..=MAX_INTERVAL).contains(&next.interval) || next.phase != Phase::Review);
            now = if next.phase == Phase::Review { now + i64::from(next.interval + (n % 3) as u32) * DAY_MS } else { next.due_ms };
            s = Some(next);
        }
    }

    #[test]
    fn a_failed_load_of_odd_state_does_not_panic() {
        // A card with zeros everywhere (a damaged or hand-made file) is handled like a new one.
        let zero = Sched::default();
        for algo in [Algorithm::Sm2, Algorithm::Fsrs] {
            for pass in [true, false] {
                let r = review(algo, Some(&zero), pass, T0, day_of(T0), &Options::default());
                assert!(r.stability.is_finite() && r.difficulty.is_finite());
            }
        }
        let wild = Sched { phase: Phase::Review, interval: u32::MAX, due_day: i32::MAX, stability: f64::MAX, difficulty: 9.0, last_day: i32::MIN, ..Sched::default() };
        for algo in [Algorithm::Sm2, Algorithm::Fsrs] {
            let r = review(algo, Some(&wild), true, T0, day_of(T0), &Options::default());
            assert!(r.interval <= MAX_INTERVAL);
        }
    }

    // Generated from the reference implementation (py-fsrs 6.3.4, fuzz off): 10 card histories of
    // Again/Good answers at the times the reference scheduled them. Each row: Good?, time (ms),
    // phase (1 learning, 2 review, 3 relearning), step, stability, difficulty, days (review only).
    type Row = (bool, i64, u8, i8, f64, f64, i32);
    include!("sched_vectors.in");

    #[test]
    fn fsrs_matches_the_reference_implementation_step_by_step() {
        let mut checked = 0;
        for (n, history) in FSRS_VECTORS.iter().enumerate() {
            let mut state: Option<Sched> = None;
            for (i, &(good, at, phase, step, stability, difficulty, days)) in history.iter().enumerate() {
                let next = review(Algorithm::Fsrs, state.as_ref(), good, at, day_of(at), &Options::default());
                let label = format!("history {n}, answer {i}");
                let want_phase = match phase {
                    1 => Phase::Learning,
                    2 => Phase::Review,
                    _ => Phase::Relearning,
                };
                assert_eq!(next.phase, want_phase, "{label}");
                if phase != 2 {
                    assert_eq!(i32::from(next.step), i32::from(step), "{label}");
                }
                assert!((next.stability - stability).abs() < 1e-9 * stability.max(1.0), "{label}: stability {} vs {stability}", next.stability);
                assert!((next.difficulty - difficulty).abs() < 1e-9, "{label}: difficulty {} vs {difficulty}", next.difficulty);
                if phase == 2 {
                    assert_eq!(i32::try_from(next.interval).expect("small"), days, "{label}: interval");
                }
                state = Some(next);
                checked += 1;
            }
        }
        assert_eq!(checked, 220);
    }
}
