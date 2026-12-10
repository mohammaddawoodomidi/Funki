//! Self-tests (multiple choice) and the analytics built on their results.
//!
//! * Every question picks ONE side of a card at random (front or back) as the prompt and asks for
//!   the other side, so both sides are assessed.
//! * Distractors come from the same deck. A candidate is rejected if its answer text equals the
//!   correct one, or if its *prompt* equals this card's prompt (otherwise the question would have
//!   two right answers).
//! * Results are stored per test (`tests.json`) so the statistics can rank the hardest tests and the
//!   hardest flashcards (a card = its front and back together).

use crate::htmltext::rewrite_media_tokens_opt;
use crate::model::{Card, DayNum, Deck};
use crate::note_cards::fold;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub const MAX_RECORDS: usize = 300;
pub const OPTION_MAX_CHARS: usize = 240;
pub const LENGTHS: [usize; 3] = [20, 50, 100];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    #[default]
    Front,
    Back,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Front => Side::Back,
            Side::Back => Side::Front,
        }
    }
}

/// Small xorshift64* generator (no `rand` dependency needed).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

/// Text of a card side without `[img:..]` / `[sound:..]` tokens and with tidy whitespace.
pub fn plain(s: &str) -> String {
    let stripped = rewrite_media_tokens_opt(s, &mut |_| None);
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(s: &str) -> String {
    if s.chars().count() <= OPTION_MAX_CHARS {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(OPTION_MAX_CHARS).collect();
        t.push('…');
        t
    }
}

struct Prep {
    id: Uuid,
    front_raw: String,
    back_raw: String,
    front_plain: String,
    back_plain: String,
    front_fold: String,
    back_fold: String,
}

fn prepare(card: &Card) -> Option<Prep> {
    let (front_raw, back_raw) = (card.front.trim().to_string(), card.back.trim().to_string());
    if front_raw.is_empty() || back_raw.is_empty() {
        return None;
    }
    let (front_plain, back_plain) = (plain(&front_raw), plain(&back_raw));
    if front_plain.is_empty() && back_plain.is_empty() {
        return None; // a card that is only pictures/sounds on both sides cannot be offered as text
    }
    Some(Prep { id: card.id, front_fold: fold(&front_plain), back_fold: fold(&back_plain), front_raw, back_raw, front_plain, back_plain })
}

/// Cards of the deck that can take part in a test.
pub fn testable_count(deck: &Deck) -> usize {
    deck.cards.iter().filter(|c| prepare(c).is_some()).count()
}

#[derive(Clone, Debug)]
pub struct Question {
    pub card: Uuid,
    pub deck: Uuid,
    pub prompt_side: Side,
    /// Raw prompt text (may contain image / sound tokens that the UI renders).
    pub prompt: String,
    pub options: Vec<String>,
    pub correct: usize,
}

pub struct Source<'a> {
    pub deck: Uuid,
    pub cards: &'a [Card],
}

pub enum Selection {
    Random,
    Cards(Vec<Uuid>),
}

fn pick_distractors(preps: &[Prep], idx: usize, prompt_side: Side, answer_fold: &str, prompt_fold: &str, rng: &mut Rng) -> Vec<String> {
    let mut order: Vec<usize> = if preps.len() <= 120 {
        let mut v: Vec<usize> = (0..preps.len()).collect();
        rng.shuffle(&mut v);
        v
    } else {
        (0..240).map(|_| rng.below(preps.len())).collect() // random probes keep huge decks fast
    };
    order.retain(|&i| i != idx);
    let mut seen: HashSet<&str> = HashSet::new();
    seen.insert(answer_fold);
    let mut out = Vec::new();
    for i in order {
        let p = &preps[i];
        let (ans_plain, ans_fold, prm_fold) = match prompt_side {
            Side::Front => (&p.back_plain, &p.back_fold, &p.front_fold),
            Side::Back => (&p.front_plain, &p.front_fold, &p.back_fold),
        };
        if ans_plain.is_empty() || prm_fold == prompt_fold || !seen.insert(ans_fold.as_str()) {
            continue;
        }
        out.push(clip(ans_plain));
        if out.len() == 3 {
            break;
        }
    }
    out
}

fn make_question(deck: Uuid, preps: &[Prep], idx: usize, rng: &mut Rng) -> Option<Question> {
    let c = &preps[idx];
    let mut sides = [Side::Front, Side::Back];
    rng.shuffle(&mut sides);
    for prompt_side in sides {
        let (prompt_raw, prompt_fold, answer_plain, answer_fold) = match prompt_side {
            Side::Front => (&c.front_raw, &c.front_fold, &c.back_plain, &c.back_fold),
            Side::Back => (&c.back_raw, &c.back_fold, &c.front_plain, &c.front_fold),
        };
        if answer_plain.is_empty() {
            continue;
        }
        let distractors = pick_distractors(preps, idx, prompt_side, answer_fold, prompt_fold, rng);
        if distractors.is_empty() {
            continue;
        }
        let mut options = distractors;
        options.push(clip(answer_plain));
        let correct_text = options.last().cloned().unwrap_or_default();
        rng.shuffle(&mut options);
        let correct = options.iter().position(|o| *o == correct_text).unwrap_or(0);
        return Some(Question { card: c.id, deck, prompt_side, prompt: prompt_raw.clone(), options, correct });
    }
    None
}

/// Build up to `n` questions, one per distinct card (identical cards are only asked once).
pub fn build(sources: &[Source], selection: &Selection, n: usize, seed: u64) -> Vec<Question> {
    let mut rng = Rng::new(seed);
    let prepared: Vec<(Uuid, Vec<Prep>)> = sources.iter().map(|s| (s.deck, s.cards.iter().filter_map(prepare).collect())).collect();
    let wanted: Option<HashSet<Uuid>> = match selection {
        Selection::Random => None,
        Selection::Cards(ids) => Some(ids.iter().copied().collect()),
    };
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for (di, (_, preps)) in prepared.iter().enumerate() {
        for (pi, p) in preps.iter().enumerate() {
            if wanted.as_ref().map_or(true, |w| w.contains(&p.id)) {
                candidates.push((di, pi));
            }
        }
    }
    rng.shuffle(&mut candidates);
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut out = Vec::new();
    for (di, pi) in candidates {
        if out.len() >= n {
            break;
        }
        let (deck, preps) = (&prepared[di].0, &prepared[di].1);
        let key = (preps[pi].front_fold.clone(), preps[pi].back_fold.clone());
        if !seen.insert(key) {
            continue;
        }
        if let Some(q) = make_question(*deck, preps, pi, &mut rng) {
            out.push(q);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// results
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TestItem {
    pub card: Uuid,
    pub deck: Uuid,
    pub prompt_side: Side,
    pub correct: bool,
    pub answered: bool,
    pub secs: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TestRecord {
    pub id: Uuid,
    pub ts: i64,
    pub day: DayNum,
    pub deck: Option<Uuid>,
    /// Deck name at the time of the test (kept even if the deck is later renamed or deleted).
    pub title: String,
    pub total: u32,
    pub correct: u32,
    pub answered: u32,
    pub seconds: u32,
    pub items: Vec<TestItem>,
}

pub fn pct(num: u32, den: u32) -> u32 {
    if den == 0 {
        0
    } else {
        (num * 100 + den / 2) / den
    }
}

impl TestRecord {
    pub fn score(&self) -> u32 {
        pct(self.correct, self.total)
    }
}

pub fn make_record(title: &str, deck: Option<Uuid>, qs: &[Question], answers: &[Option<usize>], secs: &[u32], ts: i64, day: DayNum) -> TestRecord {
    let items: Vec<TestItem> = qs
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let given = answers.get(i).copied().flatten();
            TestItem { card: q.card, deck: q.deck, prompt_side: q.prompt_side, correct: given == Some(q.correct), answered: given.is_some(), secs: secs.get(i).copied().unwrap_or(0) }
        })
        .collect();
    TestRecord {
        id: Uuid::new_v4(),
        ts,
        day,
        deck,
        title: title.to_string(),
        total: items.len() as u32,
        correct: items.iter().filter(|i| i.correct).count() as u32,
        answered: items.iter().filter(|i| i.answered).count() as u32,
        seconds: items.iter().map(|i| i.secs).sum(),
        items,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TestLog {
    pub records: Vec<TestRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overall {
    pub tests: usize,
    pub avg: u32,
    pub best: u32,
    pub worst: u32,
    pub questions: u32,
    pub seconds: u64,
}

#[derive(Clone, Debug)]
pub struct CardDifficulty {
    pub card: Uuid,
    pub deck: Uuid,
    pub attempts: u32,
    pub misses: u32,
    pub miss_pct: u32,
    pub last_ts: i64,
    pub front_prompt_misses: u32,
    pub back_prompt_misses: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckScore {
    pub deck: Uuid,
    pub title: String,
    pub tests: u32,
    pub avg: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Insight {
    NotEnoughData,
    Improving { delta: u32 },
    Declining { delta: u32 },
    WeakestDeck { title: String, avg: u32 },
    DirectionGap { stronger: Side, gap: u32 },
    RepeatMisses { count: u32 },
    Slow { secs: u32 },
}

impl TestLog {
    pub fn push(&mut self, rec: TestRecord) {
        self.records.push(rec);
        if self.records.len() > MAX_RECORDS {
            let excess = self.records.len() - MAX_RECORDS;
            self.records.drain(..excess);
        }
    }

    pub fn remove_deck(&mut self, deck: Uuid) {
        self.records.retain(|r| r.deck != Some(deck));
    }

    pub fn overall(&self) -> Option<Overall> {
        let valid: Vec<&TestRecord> = self.records.iter().filter(|r| r.total > 0).collect();
        if valid.is_empty() {
            return None;
        }
        let scores: Vec<u32> = valid.iter().map(|r| r.score()).collect();
        Some(Overall {
            tests: valid.len(),
            avg: (scores.iter().sum::<u32>() as f32 / scores.len() as f32).round() as u32,
            best: *scores.iter().max().unwrap_or(&0),
            worst: *scores.iter().min().unwrap_or(&0),
            questions: valid.iter().map(|r| r.total).sum(),
            seconds: valid.iter().map(|r| r.seconds as u64).sum(),
        })
    }

    /// Scores of the last `n` tests, oldest first.
    pub fn trend(&self, n: usize) -> Vec<(i64, u32)> {
        let valid: Vec<&TestRecord> = self.records.iter().filter(|r| r.total > 0).collect();
        let start = valid.len().saturating_sub(n);
        valid[start..].iter().map(|r| (r.ts, r.score())).collect()
    }

    /// The lowest-scoring tests (lowest first; on ties the longer, then the more recent one).
    pub fn hardest_tests(&self, n: usize, min_questions: u32) -> Vec<&TestRecord> {
        let mut v: Vec<&TestRecord> = self.records.iter().filter(|r| r.total >= min_questions).collect();
        v.sort_by(|a, b| a.score().cmp(&b.score()).then(b.total.cmp(&a.total)).then(b.ts.cmp(&a.ts)));
        v.truncate(n);
        v
    }

    /// Most difficult flashcards. A flashcard is front + back together: attempts and misses of both
    /// directions are pooled. Ranking uses a smoothed miss rate `(misses + 1) / (attempts + 2)`, so a
    /// single lucky/unlucky answer cannot outrank a card that was missed repeatedly.
    pub fn difficult_cards(&self, n: usize) -> Vec<CardDifficulty> {
        let mut agg: HashMap<Uuid, CardDifficulty> = HashMap::new();
        for rec in &self.records {
            for it in &rec.items {
                let e = agg.entry(it.card).or_insert(CardDifficulty {
                    card: it.card,
                    deck: it.deck,
                    attempts: 0,
                    misses: 0,
                    miss_pct: 0,
                    last_ts: 0,
                    front_prompt_misses: 0,
                    back_prompt_misses: 0,
                });
                e.attempts += 1;
                e.last_ts = e.last_ts.max(rec.ts);
                if !it.correct {
                    e.misses += 1;
                    match it.prompt_side {
                        Side::Front => e.front_prompt_misses += 1,
                        Side::Back => e.back_prompt_misses += 1,
                    }
                }
            }
        }
        let mut v: Vec<CardDifficulty> = agg.into_values().filter(|c| c.misses > 0).collect();
        for c in v.iter_mut() {
            c.miss_pct = pct(c.misses, c.attempts);
        }
        let rank = |c: &CardDifficulty| (c.misses as f32 + 1.0) / (c.attempts as f32 + 2.0);
        v.sort_by(|a, b| rank(b).total_cmp(&rank(a)).then(b.attempts.cmp(&a.attempts)).then(b.last_ts.cmp(&a.last_ts)).then(a.card.cmp(&b.card)));
        v.truncate(n);
        v
    }

    /// (correct, total) when the prompt was the front / the back.
    pub fn direction_accuracy(&self) -> ((u32, u32), (u32, u32)) {
        let (mut f, mut b) = ((0, 0), (0, 0));
        for it in self.records.iter().flat_map(|r| r.items.iter()) {
            let slot = if it.prompt_side == Side::Front { &mut f } else { &mut b };
            slot.1 += 1;
            if it.correct {
                slot.0 += 1;
            }
        }
        (f, b)
    }

    pub fn deck_scores(&self) -> Vec<DeckScore> {
        let mut agg: HashMap<Uuid, (String, u32, u32, i64)> = HashMap::new();
        for r in self.records.iter().filter(|r| r.total > 0) {
            if let Some(d) = r.deck {
                let e = agg.entry(d).or_insert((String::new(), 0, 0, i64::MIN));
                e.1 += 1;
                e.2 += r.score();
                if r.ts >= e.3 {
                    e.3 = r.ts;
                    e.0 = r.title.clone(); // newest title wins
                }
            }
        }
        let mut v: Vec<DeckScore> = agg.into_iter().map(|(deck, (title, tests, sum, _))| DeckScore { deck, title, tests, avg: (sum as f32 / tests as f32).round() as u32 }).collect();
        v.sort_by(|a, b| a.avg.cmp(&b.avg).then(b.tests.cmp(&a.tests)).then(a.title.cmp(&b.title)));
        v
    }

    pub fn avg_seconds_per_question(&self) -> Option<u32> {
        let items: Vec<&TestItem> = self.records.iter().flat_map(|r| r.items.iter()).filter(|i| i.answered).collect();
        if items.is_empty() {
            return None;
        }
        Some((items.iter().map(|i| i.secs as u64).sum::<u64>() as f32 / items.len() as f32).round() as u32)
    }

    pub fn insights(&self) -> Vec<Insight> {
        let valid: Vec<&TestRecord> = self.records.iter().filter(|r| r.total > 0).collect();
        if valid.len() < 2 {
            return vec![Insight::NotEnoughData];
        }
        let mut out = Vec::new();

        if valid.len() >= 4 {
            let recent: Vec<u32> = valid.iter().rev().take(2).map(|r| r.score()).collect();
            let before: Vec<u32> = valid.iter().rev().skip(2).take(4).map(|r| r.score()).collect();
            let avg = |v: &[u32]| v.iter().sum::<u32>() as f32 / v.len() as f32;
            let delta = avg(&recent) - avg(&before);
            if delta >= 5.0 {
                out.push(Insight::Improving { delta: delta.round() as u32 });
            } else if delta <= -5.0 {
                out.push(Insight::Declining { delta: (-delta).round() as u32 });
            }
        }

        let decks = self.deck_scores();
        if decks.len() >= 2 {
            let overall = self.overall().map(|o| o.avg).unwrap_or(0);
            if let Some(w) = decks.first() {
                if w.avg + 5 <= overall {
                    out.push(Insight::WeakestDeck { title: w.title.clone(), avg: w.avg });
                }
            }
        }

        let (f, b) = self.direction_accuracy();
        if f.1 >= 10 && b.1 >= 10 {
            let (fa, ba) = (pct(f.0, f.1), pct(b.0, b.1));
            if fa.abs_diff(ba) >= 10 {
                out.push(Insight::DirectionGap { stronger: if fa > ba { Side::Front } else { Side::Back }, gap: fa.abs_diff(ba) });
            }
        }

        let repeat = self.difficult_cards(usize::MAX).iter().filter(|c| c.misses >= 2 && c.miss_pct >= 50).count() as u32;
        if repeat > 0 {
            out.push(Insight::RepeatMisses { count: repeat });
        }

        if let Some(secs) = self.avg_seconds_per_question() {
            if secs >= 20 {
                out.push(Insight::Slow { secs });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck_of(n: usize) -> Deck {
        let mut d = Deck::new("t");
        for i in 0..n {
            d.cards.push(Card::new(format!("word{i}"), format!("meaning{i}")));
        }
        d
    }

    fn src(d: &Deck) -> Vec<Source<'_>> {
        vec![Source { deck: d.id, cards: &d.cards }]
    }

    #[test]
    fn questions_are_well_formed_and_unique() {
        let d = deck_of(10);
        let qs = build(&src(&d), &Selection::Random, 8, 7);
        assert_eq!(qs.len(), 8);
        let ids: HashSet<Uuid> = qs.iter().map(|q| q.card).collect();
        assert_eq!(ids.len(), 8, "one question per card");
        for q in &qs {
            assert_eq!(q.options.len(), 4);
            let folds: HashSet<String> = q.options.iter().map(|o| fold(o)).collect();
            assert_eq!(folds.len(), 4, "options are distinct");
            let card = d.cards.iter().find(|c| c.id == q.card).unwrap();
            let expected = if q.prompt_side == Side::Front { &card.back } else { &card.front };
            assert_eq!(&q.options[q.correct], expected);
            let prompt = if q.prompt_side == Side::Front { &card.front } else { &card.back };
            assert_eq!(&q.prompt, prompt);
        }
    }

    #[test]
    fn both_sides_are_asked() {
        let d = deck_of(60);
        let qs = build(&src(&d), &Selection::Random, 40, 12345);
        assert!(qs.iter().any(|q| q.prompt_side == Side::Front));
        assert!(qs.iter().any(|q| q.prompt_side == Side::Back));
    }

    #[test]
    fn same_prompt_cards_never_become_distractors() {
        let mut d = Deck::new("t");
        d.cards.push(Card::new("bank", "river side"));
        d.cards.push(Card::new("bank", "money house"));
        d.cards.push(Card::new("tree", "plant"));
        d.cards.push(Card::new("sun", "star"));
        for seed in 0..40 {
            for q in build(&src(&d), &Selection::Random, 4, seed) {
                if q.prompt == "bank" {
                    assert!(!q.options.contains(&"river side".to_string()) || !q.options.contains(&"money house".to_string()), "two right answers offered");
                }
            }
        }
    }

    #[test]
    fn picture_only_sides_are_never_used_as_answers() {
        let mut d = Deck::new("t");
        d.cards.push(Card::new("cat", "[img:cat.png]"));
        d.cards.push(Card::new("dog", "animal"));
        d.cards.push(Card::new("cow", "farm animal"));
        for seed in 0..30 {
            for q in build(&src(&d), &Selection::Random, 3, seed) {
                if d.cards.iter().find(|c| c.id == q.card).unwrap().front == "cat" {
                    assert_eq!(q.prompt_side, Side::Back, "picture side must be the prompt");
                    assert!(q.prompt.contains("[img:cat.png]"));
                }
                assert!(q.options.iter().all(|o| !o.contains("[img:")));
            }
        }
    }

    #[test]
    fn tiny_and_empty_decks_and_limits() {
        assert!(build(&src(&deck_of(1)), &Selection::Random, 20, 1).is_empty());
        assert!(build(&src(&deck_of(0)), &Selection::Random, 20, 1).is_empty());
        let d = deck_of(5);
        assert_eq!(build(&src(&d), &Selection::Random, 100, 1).len(), 5, "never more questions than cards");
        assert!(build(&src(&d), &Selection::Random, 0, 1).is_empty());
        let two = deck_of(2);
        let qs = build(&src(&two), &Selection::Random, 2, 1);
        assert_eq!(qs[0].options.len(), 2, "two cards still make a valid 2-option question");
    }

    #[test]
    fn duplicates_blank_cards_and_selection() {
        let mut d = deck_of(6);
        d.cards.push(Card::new("word0", "meaning0")); // exact duplicate
        d.cards.push(Card::new("", "no front"));
        d.cards.push(Card::new("no back", "  "));
        assert_eq!(testable_count(&d), 7);
        assert_eq!(build(&src(&d), &Selection::Random, 100, 3).len(), 6);
        let pick = vec![d.cards[1].id, d.cards[2].id];
        let qs = build(&src(&d), &Selection::Cards(pick.clone()), 100, 3);
        assert_eq!(qs.len(), 2);
        assert!(qs.iter().all(|q| pick.contains(&q.card)));
    }

    #[test]
    fn long_options_are_clipped() {
        let mut d = deck_of(3);
        d.cards[0].back = "x".repeat(1000);
        for seed in 0..10 {
            for q in build(&src(&d), &Selection::Random, 3, seed) {
                assert!(q.options.iter().all(|o| o.chars().count() <= OPTION_MAX_CHARS + 1));
            }
        }
    }

    #[test]
    fn records_score_and_trim() {
        let d = deck_of(4);
        let qs = build(&src(&d), &Selection::Random, 4, 9);
        let answers: Vec<Option<usize>> = vec![Some(qs[0].correct), Some((qs[1].correct + 1) % 2), None, Some(qs[3].correct)];
        let rec = make_record("t", Some(d.id), &qs, &answers, &[5, 6, 0, 7], 100, 50);
        assert_eq!((rec.total, rec.correct, rec.answered, rec.seconds), (4, 2, 3, 18));
        assert_eq!(rec.score(), 50);
        assert_eq!(pct(1, 3), 33);
        assert_eq!(pct(0, 0), 0);
        let mut log = TestLog::default();
        for i in 0..(MAX_RECORDS + 5) {
            log.push(TestRecord { ts: i as i64, total: 1, ..Default::default() });
        }
        assert_eq!(log.records.len(), MAX_RECORDS);
        assert_eq!(log.records[0].ts, 5);
    }

    fn rec(deck: Uuid, title: &str, ts: i64, results: &[(Uuid, Side, bool)]) -> TestRecord {
        TestRecord {
            id: Uuid::new_v4(),
            ts,
            deck: Some(deck),
            title: title.into(),
            total: results.len() as u32,
            correct: results.iter().filter(|r| r.2).count() as u32,
            answered: results.len() as u32,
            seconds: results.len() as u32 * 10,
            items: results.iter().map(|&(card, side, ok)| TestItem { card, deck, prompt_side: side, correct: ok, answered: true, secs: 10 }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn difficult_cards_pool_both_sides_and_resist_noise() {
        let deck = Uuid::new_v4();
        let (a, b, c, ok) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut log = TestLog::default();
        // a: missed 3 of 3 (mixed directions); b: missed 1 of 1; c: missed 1 of 4; ok: never missed
        log.push(rec(deck, "D", 1, &[(a, Side::Front, false), (b, Side::Front, false), (c, Side::Back, false), (ok, Side::Front, true)]));
        log.push(rec(deck, "D", 2, &[(a, Side::Back, false), (c, Side::Front, true), (ok, Side::Back, true)]));
        log.push(rec(deck, "D", 3, &[(a, Side::Front, false), (c, Side::Back, true)]));
        log.push(rec(deck, "D", 4, &[(c, Side::Front, true)]));
        let v = log.difficult_cards(10);
        assert_eq!(v.iter().map(|x| x.card).collect::<Vec<_>>(), vec![a, b, c], "3/3 beats 1/1 beats 1/4; never-missed cards are excluded");
        assert_eq!((v[0].attempts, v[0].misses, v[0].miss_pct), (3, 3, 100));
        assert_eq!((v[0].front_prompt_misses, v[0].back_prompt_misses), (2, 1));
        assert_eq!(log.difficult_cards(2).len(), 2);
    }

    #[test]
    fn hardest_tests_are_ordered_and_filtered() {
        let deck = Uuid::new_v4();
        let c = Uuid::new_v4();
        let mut log = TestLog::default();
        log.push(rec(deck, "D", 1, &[(c, Side::Front, true), (c, Side::Back, false)])); // 50 %, 2 q
        log.push(rec(deck, "D", 2, &[(c, Side::Front, false); 6])); // 0 %, 6 q
        log.push(rec(deck, "D", 3, &[(c, Side::Front, true); 6])); // 100 %
        let v = log.hardest_tests(5, 5);
        assert_eq!(v.iter().map(|r| r.score()).collect::<Vec<_>>(), vec![0, 100], "tiny tests are ignored");
        assert_eq!(log.hardest_tests(1, 1)[0].score(), 0);
    }

    #[test]
    fn overall_trend_decks_and_direction() {
        let (d1, d2, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut log = TestLog::default();
        assert!(log.overall().is_none());
        log.push(rec(d1, "Easy", 1, &[(c, Side::Front, true), (c, Side::Back, true)]));
        log.push(rec(d2, "Hard", 2, &[(c, Side::Front, true), (c, Side::Back, false)]));
        log.push(rec(d2, "Hard (renamed)", 3, &[(c, Side::Front, false), (c, Side::Back, false)]));
        let o = log.overall().unwrap();
        assert_eq!((o.tests, o.avg, o.best, o.worst, o.questions), (3, 50, 100, 0, 6));
        assert_eq!(log.trend(2), vec![(2, 50), (3, 0)]);
        let ds = log.deck_scores();
        assert_eq!((ds[0].title.as_str(), ds[0].avg, ds[0].tests), ("Hard (renamed)", 25, 2));
        let (f, b) = log.direction_accuracy();
        assert_eq!((f, b), ((2, 3), (1, 3)));
        assert_eq!(log.avg_seconds_per_question(), Some(10));
    }

    #[test]
    fn insights_need_data_and_report_trends() {
        let (deck, c) = (Uuid::new_v4(), Uuid::new_v4());
        let mut log = TestLog::default();
        assert_eq!(log.insights(), vec![Insight::NotEnoughData]);
        // four older mediocre tests then two strong ones -> improving
        for ts in 1..=4 {
            log.push(rec(deck, "D", ts, &[(c, Side::Front, true), (c, Side::Back, false)]));
        }
        for ts in 5..=6 {
            log.push(rec(deck, "D", ts, &[(c, Side::Front, true), (c, Side::Back, true)]));
        }
        assert!(log.insights().contains(&Insight::Improving { delta: 50 }));
        // never panics on awkward data
        let mut weird = TestLog::default();
        weird.push(TestRecord::default());
        weird.push(TestRecord { total: 0, ..Default::default() });
        let _ = weird.insights();
        let _ = weird.difficult_cards(10);
        let _ = weird.overall();
    }
}
