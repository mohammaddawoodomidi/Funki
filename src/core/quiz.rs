// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Tests: random multiple-choice papers over a deck, grading, and the statistics
//! that are worked out from finished tests.
//!
//! Every question shows one side of a card and asks for the other, in a random
//! direction. A card is never asked twice in one paper, whatever the deck size.

use super::html;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Test sizes offered to the person.
pub const SIZES: [u32; 3] = [20, 50, 100];
/// Answers offered per question (one correct, up to three wrong).
pub const CHOICES: usize = 4;
/// Finished tests kept on disk; the oldest are dropped beyond this.
pub const HISTORY_LIMIT: usize = 150;
/// Longest text snapshot kept per question, in characters.
const SNAPSHOT_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The term (front) is shown and the meaning (back) is asked for.
    #[default]
    FrontToBack,
    /// The meaning (back) is shown and the term (front) is asked for.
    BackToFront,
}

impl Direction {
    pub fn prompt_is_front(self) -> bool {
        self == Self::FrontToBack
    }
}

/// A card as the test sees it.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: u64,
    pub front: String,
    pub back: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    pub card: u64,
    pub direction: Direction,
    /// HTML of what is shown.
    pub prompt: String,
    /// HTML of the possible answers, already in random order.
    pub choices: Vec<String>,
    /// Index into `choices`.
    pub correct: usize,
    /// Answered by typing: `choices` then holds only the expected answer.
    #[serde(default)]
    pub written: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Paper {
    pub questions: Vec<Question>,
    /// How many questions were asked for.
    pub requested: usize,
    /// Cards that could not be used (empty sides, image-occlusion cards).
    pub excluded: usize,
}

impl Paper {
    /// Questions missing because the deck has fewer usable cards than requested.
    pub fn shortfall(&self) -> usize {
        self.requested.saturating_sub(self.questions.len())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PaperError {
    /// A test needs at least two different answers to choose from.
    TooFewCards { usable: usize },
}

/// Small, fast, seedable generator (the choice of questions needs no more).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Self(seed ^ 0x9E37_79B9_7F4A_7C15);
        for _ in 0..4 {
            r.next();
        }
        r
    }

    /// A seed that differs between runs.
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        Self::new(h.finish())
    }

    pub fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (`n > 0`), without modulo bias.
    pub fn below(&mut self, n: usize) -> usize {
        debug_assert!(n > 0);
        let n = n as u64;
        let zone = u64::MAX - (u64::MAX % n);
        loop {
            let v = self.next();
            if v < zone {
                return (v % n) as usize;
            }
        }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

fn is_cloze(front: &str) -> bool {
    front.contains("class=\"cloze\"") || front.contains("class=cloze") || front.contains("class='cloze'")
}

fn is_occlusion(side: &str) -> bool {
    side.contains("data-funki-io")
}

/// Cards a test can use, and how many were left out.
pub fn eligible(cards: impl IntoIterator<Item = Candidate>) -> (Vec<Candidate>, usize) {
    let mut out = Vec::new();
    let mut excluded = 0;
    let mut seen = HashSet::new();
    for c in cards {
        if !seen.insert(c.id) {
            continue;
        }
        if !usable_sides(&c.front, &c.back) {
            excluded += 1;
            continue;
        }
        // A back that starts by repeating the front would give the answer away.
        let back = html::without_front_echo(&c.front, &c.back).to_owned();
        out.push(Candidate { back, ..c });
    }
    (out, excluded)
}

/// Whether a test can use a card with these two sides (what [`eligible`] decides, without
/// copying anything). The cheap checks come first, so most cards cost one substring search.
pub fn usable_sides(front: &str, back: &str) -> bool {
    !(is_occlusion(front) || is_occlusion(back) || html::is_blank(front) || html::is_blank(back))
}

/// What decides whether two answers are "the same": readable text, ignoring case and spacing.
fn key(side: &str) -> String {
    let text = html::plain_text(side);
    let normal = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if normal.is_empty() { side.trim().to_owned() } else { normal }
}

fn rng_unit(rng: &mut Rng) -> f32 {
    (rng.next() >> 40) as f32 / (1u64 << 24) as f32
}

fn correct_key_text(keys: &HashMap<(usize, bool), String>, index: usize, front: bool) -> String {
    keys.get(&(index, front)).cloned().unwrap_or_default()
}

/// Builds a paper of up to `size` questions from `cards` (already [`eligible`]).
/// With `focus`, only those cards are asked (the others still supply wrong answers).
pub fn build_paper(cards: &[Candidate], excluded: usize, size: usize, focus: Option<&HashSet<u64>>, rng: &mut Rng) -> Result<Paper, PaperError> {
    build_paper_weighted(cards, excluded, size, focus, None, rng)
}

/// Puts the cards in the order they are asked. Without weights that is a plain shuffle. With
/// weights (a card's chance of being asked relative to the others) it is a weighted draw without
/// replacement, so a card with twice the weight tends to come up first twice as often, yet every
/// weighted card can still be drawn and no two tests are alike. Cards without a weight are not asked.
fn question_order(cards: &[Candidate], focus: Option<&HashSet<u64>>, weights: Option<&HashMap<u64, f32>>, rng: &mut Rng) -> Vec<usize> {
    let mut order: Vec<usize> = (0..cards.len())
        .filter(|&i| focus.is_none_or(|f| f.contains(&cards[i].id)) && weights.is_none_or(|w| w.contains_key(&cards[i].id)))
        .collect();
    match weights {
        None => rng.shuffle(&mut order),
        Some(w) => {
            // Efraimidis and Spirakis: draw u in (0,1) for each card and sort by u^(1/weight).
            let mut keyed: Vec<(f64, usize)> = order
                .iter()
                .map(|&i| {
                    let weight = f64::from(w.get(&cards[i].id).copied().unwrap_or(0.0)).max(1e-6);
                    let u = (f64::from(rng_unit(rng)) + 1e-9).min(1.0 - 1e-9);
                    (u.ln() / weight, i) // the same order as u^(1/weight), without underflow
                })
                .collect();
            keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
            order = keyed.into_iter().map(|k| k.1).collect();
        }
    }
    order
}

/// [`build_paper`] where the cards asked are drawn by weight (see [`question_order`]).
pub fn build_paper_weighted(cards: &[Candidate], excluded: usize, size: usize, focus: Option<&HashSet<u64>>, weights: Option<&HashMap<u64, f32>>, rng: &mut Rng) -> Result<Paper, PaperError> {
    let size = size.max(1);
    // Two cards that share both answers can't tell each other apart; a test needs
    // at least two distinct answers on one side.
    // Stops at the first difference, so a normal deck is settled after a card or two.
    let two_distinct = |side: fn(&Candidate) -> &String| {
        let mut first: Option<String> = None;
        cards.iter().any(|c| {
            let k = key(side(c));
            match &first {
                None => {
                    first = Some(k);
                    false
                }
                Some(f) => *f != k,
            }
        })
    };
    if cards.len() < 2 || (!two_distinct(|c| &c.back) && !two_distinct(|c| &c.front)) {
        return Err(PaperError::TooFewCards { usable: cards.len() });
    }
    let order = question_order(cards, focus, weights, rng);
    let mut keys: HashMap<(usize, bool), String> = HashMap::new();
    let key_of = |keys: &mut HashMap<(usize, bool), String>, index: usize, front: bool| -> String {
        keys.entry((index, front))
            .or_insert_with(|| key(if front { &cards[index].front } else { &cards[index].back }))
            .clone()
    };
    let mut questions = Vec::new();
    let mut used = vec![0u32; cards.len()];
    let mut recent: Vec<usize> = Vec::new();
    for &i in &order {
        if questions.len() >= size {
            break;
        }
        let card = &cards[i];
        // Cloze cards only make sense from the sentence with the gap.
        let direction = if is_cloze(&card.front) || rng.below(2) == 0 { Direction::FrontToBack } else { Direction::BackToFront };
        let asks_front = direction == Direction::BackToFront; // the answers are fronts
        let (prompt, correct_html) = if asks_front { (&card.back, &card.front) } else { (&card.front, &card.back) };
        let correct_key = key_of(&mut keys, i, asks_front);
        let want_cloze = is_cloze(&card.front);
        let correct_text = correct_key_text(&keys, i, asks_front);
        let mut taken: HashSet<String> = HashSet::from([correct_key]);
        // Sample a pool of candidates, then keep the most plausible and least overused ones, with
        // some randomness so no pattern can be learned. Nothing here looks at earlier tests.
        let mut pool: Vec<(usize, f32)> = Vec::new();
        let mut tries = 0;
        let probes = (cards.len() * 3).min(400);
        let want_pool = (CHOICES - 1) * 4;
        while pool.len() < want_pool && tries < probes {
            tries += 1;
            let j = rng.below(cards.len());
            if j == i || pool.iter().any(|p| p.0 == j) {
                continue;
            }
            if is_cloze(&cards[j].front) != want_cloze && cards.len() > 12 {
                continue;
            }
            let k = key_of(&mut keys, j, asks_front);
            if !taken.insert(k.clone()) {
                continue;
            }
            // An answer that contains the right one (or the reverse) could be right too.
            if !correct_text.is_empty() && !k.is_empty() && (k.contains(&correct_text) || correct_text.contains(&k)) && cards.len() > 6 {
                continue;
            }
            let ratio = (k.chars().count().max(1) as f32 / correct_text.chars().count().max(1) as f32).max(0.01);
            let similar = 1.0 / (1.0 + ratio.ln().abs()); // 1 for equal length, falling off both ways
            let fresh = 1.0 / (1.0 + used[j] as f32);
            let weight = (0.35 + similar) * (0.35 + fresh) * (0.6 + rng_unit(rng));
            pool.push((j, weight));
        }
        pool.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut chosen: Vec<usize> = pool.iter().take(CHOICES - 1).map(|p| p.0).collect();
        if chosen.is_empty() {
            // Fall back to a full scan before giving up on this card.
            for j in 0..cards.len() {
                if j != i && chosen.len() < CHOICES - 1 {
                    let k = key_of(&mut keys, j, asks_front);
                    if taken.insert(k) {
                        chosen.push(j);
                    }
                }
            }
        }
        for &j in &chosen {
            used[j] += 1;
        }
        if chosen.is_empty() {
            continue;
        }
        let mut choices: Vec<(String, bool)> = chosen
            .iter()
            .map(|&j| ((if asks_front { &cards[j].front } else { &cards[j].back }).clone(), false))
            .collect();
        choices.push((correct_html.clone(), true));
        rng.shuffle(&mut choices);
        let mut correct = choices.iter().position(|c| c.1).unwrap_or(0);
        // Pure chance now and then repeats a position; three in a row would look like a pattern
        // and tempt a guess, so the third is moved somewhere else at random.
        if choices.len() > 1 && recent.len() >= 2 && recent[recent.len() - 1] == correct && recent[recent.len() - 2] == correct {
            let mut other = rng.below(choices.len() - 1);
            if other >= correct {
                other += 1;
            }
            choices.swap(correct, other);
            correct = other;
        }
        recent.push(correct);
        questions.push(Question {
            card: card.id,
            direction,
            prompt: prompt.clone(),
            choices: choices.into_iter().map(|c| c.0).collect(),
            correct,
            written: false,
        });
    }
    if questions.len() < 1 {
        return Err(PaperError::TooFewCards { usable: cards.len() });
    }
    Ok(Paper { questions, requested: size, excluded })
}

// ----- results -----

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TestItem {
    pub card: u64,
    pub direction: Direction,
    /// Readable snapshots, so a result stays meaningful after the card is edited or deleted.
    pub prompt: String,
    pub answer: String,
    /// What was chosen; `None` when the question was skipped.
    pub chosen: Option<String>,
    pub correct: bool,
    /// Typed rather than chosen (`chosen` is then what was typed).
    #[serde(default)]
    pub written: bool,
    /// A written answer the learner marked as right after seeing the key.
    #[serde(default)]
    pub overruled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TestResult {
    pub id: u64,
    pub deck: u64,
    pub deck_name: String,
    pub finished_ms: i64,
    pub seconds: u32,
    pub requested: u32,
    pub items: Vec<TestItem>,
    /// Set for a test taken as an exam.
    #[serde(default)]
    pub exam: Option<ExamMeta>,
}

/// What an exam adds to a result.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ExamMeta {
    /// Seconds allowed; 0 for no limit.
    pub limit_secs: u32,
    /// Share of correct answers needed to pass, in percent.
    pub pass_percent: u8,
    /// The time ran out and the exam was handed in as it was.
    pub timed_out: bool,
    /// Questions left flagged when the exam was handed in.
    pub flagged: u32,
}

impl TestResult {
    /// Does this test show real work? Answering at least three questions at a pace of two
    /// seconds or more each. Clicking straight through does not water the tree or add to a streak.
    pub fn counts_as_study(&self) -> bool {
        let n = self.items.len() as u32;
        n >= super::stats::MIN_REAL_ANSWERS && self.seconds >= n.saturating_mul(2)
    }

    /// Is this test enough learning to water the Progress Tree? At least ten questions, answered
    /// at a pace of three seconds or more each, and at least 60 % right: clicking through, or
    /// guessing, does not do it.
    pub fn waters_the_tree(&self) -> bool {
        use super::garden::{WATER_TEST_PERCENT, WATER_TEST_QUESTIONS, WATER_TEST_SECONDS_PER_QUESTION};
        let n = self.items.len() as u32;
        n >= WATER_TEST_QUESTIONS
            && self.seconds >= n.saturating_mul(WATER_TEST_SECONDS_PER_QUESTION)
            // Answers the learner overruled in their own favour after seeing the key do not count.
            && (self.items.iter().filter(|i| i.correct && !i.overruled).count() as u32).saturating_mul(100) >= n.saturating_mul(WATER_TEST_PERCENT)
    }

    pub fn total(&self) -> usize {
        self.items.len()
    }
    pub fn correct(&self) -> usize {
        self.items.iter().filter(|i| i.correct).count()
    }
    pub fn skipped(&self) -> usize {
        self.items.iter().filter(|i| i.chosen.is_none()).count()
    }
    /// Share of questions answered correctly, 0.0 to 1.0; `None` for an empty test.
    pub fn score(&self) -> Option<f32> {
        (!self.items.is_empty()).then(|| self.correct() as f32 / self.items.len() as f32)
    }

    /// Passed or failed, for an exam (`None` for any other test).
    pub fn passed(&self) -> Option<bool> {
        let meta = self.exam?;
        // Compared in whole questions, so 69.6 % can never round up into a pass.
        let needed = (self.items.len() * usize::from(meta.pass_percent)).div_ceil(100);
        Some(!self.items.is_empty() && self.correct() >= needed)
    }
}

fn snapshot(html_text: &str) -> String {
    let text = html::plain_text(html_text);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = if text.is_empty() { "[picture or sound]".to_owned() } else { text };
    if text.chars().count() <= SNAPSHOT_CHARS {
        return text;
    }
    let head: String = text.chars().take(SNAPSHOT_CHARS - 1).collect();
    format!("{head}…")
}

/// Grades a paper. `answers[i]` is the index chosen for question `i`.
pub fn grade(paper: &Paper, answers: &[Option<usize>], deck: u64, deck_name: &str, id: u64, finished_ms: i64, seconds: u32) -> TestResult {
    grade_typed(paper, answers, &[], deck, deck_name, id, finished_ms, seconds)
}

/// Grades a paper with written answers too: `typed[i]` is what was typed for question `i`.
pub fn grade_typed(paper: &Paper, answers: &[Option<usize>], typed: &[String], deck: u64, deck_name: &str, id: u64, finished_ms: i64, seconds: u32) -> TestResult {
    let items = paper
        .questions
        .iter()
        .enumerate()
        .map(|(n, q)| {
            if q.written {
                let text = typed.get(n).map_or("", |s| s.trim());
                let given = (!text.is_empty()).then(|| text.to_owned());
                let hit = given.as_deref().is_some_and(|g| matches_written(g, &q.choices[q.correct]) != Match::No);
                return TestItem {
                    card: q.card,
                    direction: q.direction,
                    prompt: snapshot(&q.prompt),
                    answer: snapshot(&q.choices[q.correct]),
                    chosen: given.map(|g| g.chars().take(SNAPSHOT_CHARS).collect()),
                    correct: hit,
                    written: true,
                    overruled: false,
                };
            }
            let picked = answers.get(n).copied().flatten().filter(|&a| a < q.choices.len());
            TestItem {
                card: q.card,
                direction: q.direction,
                prompt: snapshot(&q.prompt),
                answer: snapshot(&q.choices[q.correct]),
                chosen: picked.map(|a| snapshot(&q.choices[a])),
                correct: picked == Some(q.correct),
                written: false,
                overruled: false,
            }
        })
        .collect();
    TestResult { id, deck, deck_name: deck_name.to_owned(), finished_ms, seconds, requested: paper.requested as u32, items, exam: None }
}

/// The pseudo deck of a test over every deck.
pub const ALL_DECKS: u64 = 0;

/// An exam that was under way when the program closed, kept so it can be picked up again.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedExam {
    pub deck: u64,
    pub deck_name: String,
    pub paper: Paper,
    pub answers: Vec<Option<usize>>,
    pub typed: Vec<String>,
    pub flags: Vec<bool>,
    pub index: usize,
    /// Seconds already used. The clock stands still while the program is closed.
    pub used_secs: u32,
    /// Seconds allowed; 0 for no limit.
    pub limit_secs: u32,
    pub pass_percent: u8,
}

impl SavedExam {
    /// A file that was edited or cut short must not crash the program: every list has to match.
    pub fn is_sound(&self) -> bool {
        let n = self.paper.questions.len();
        n > 0
            && self.answers.len() == n
            && self.typed.len() == n
            && self.flags.len() == n
            && self.index < n
            && self.pass_percent <= 100
            && self.paper.questions.iter().all(|q| !q.choices.is_empty() && q.correct < q.choices.len())
            && self.answers.iter().zip(&self.paper.questions).all(|(a, q)| a.is_none_or(|a| a < q.choices.len()))
    }

    pub fn answered(&self) -> usize {
        self.paper.questions.iter().enumerate().filter(|(i, q)| if q.written { !self.typed[*i].trim().is_empty() } else { self.answers[*i].is_some() }).count()
    }
}

// ----- written answers -----

/// How a typed answer compares with the expected one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    No,
    /// Same words once case, spacing and punctuation are ignored.
    Exact,
    /// One or two letters off in a longer answer: counted as right, and shown as a near miss.
    Close,
}

/// Longest answer a learner is asked to type, in characters and in words.
pub const TYPEABLE_CHARS: usize = 48;
const TYPEABLE_WORDS: usize = 7;

/// Whether this side is short, plain text that is reasonable to type.
pub fn typeable(side: &str) -> bool {
    if side.contains("<img") || side.contains("<audio") || side.contains("[sound:") || side.contains("<video") || is_occlusion(side) || side.contains("class=\"cloze\"") {
        return false;
    }
    let text = html::plain_text(side);
    let words = text.split_whitespace().count();
    let chars = text.trim().chars().count();
    chars >= 1 && chars <= TYPEABLE_CHARS && words <= TYPEABLE_WORDS
}

/// Lower case, no punctuation, single spaces: what two answers are compared by.
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if c.is_whitespace() || matches!(c, '-' | '/' | '_') {
            out.push(' ');
        }
        // Other punctuation is dropped: "U.S.A." and "USA" are the same answer.
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Edit distance in which swapping two neighbouring letters ("recieve") counts as one mistake.
fn distance(a: &[char], b: &[char]) -> usize {
    let width = b.len() + 1;
    let mut table = vec![0usize; (a.len() + 1) * width];
    for j in 0..=b.len() {
        table[j] = j;
    }
    for i in 1..=a.len() {
        table[i * width] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[(i - 1) * width + j] + 1).min(table[i * width + j - 1] + 1).min(table[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[(i - 2) * width + j - 2] + 1);
            }
            table[i * width + j] = best;
        }
    }
    table[a.len() * width + b.len()]
}

/// How many wrong letters an answer of this length may have and still be taken as right. Short
/// answers must be exact: one letter can turn "he" into "she", "cat" into "car".
fn allowed_mistakes(letters: usize) -> usize {
    match letters {
        0..=4 => 0,
        5..=7 => 1,
        8..=10 => 2,
        _ => 3,
    }
}

/// Compares what was typed with the expected answer (given as the card's HTML). Spaces, case and
/// punctuation never matter; a few wrong letters are forgiven when the answer is close overall.
pub fn matches_written(typed: &str, expected_html: &str) -> Match {
    let want = fold(&html::plain_text(expected_html));
    let got = fold(typed);
    let compact = |s: &str| -> Vec<char> { s.chars().filter(|c| !c.is_whitespace()).collect() };
    let (w, g) = (compact(&want), compact(&got));
    if w.is_empty() || g.is_empty() {
        return Match::No;
    }
    if w == g {
        return Match::Exact;
    }
    // Numbers are never forgiven: the digits must be the same ones in the same order.
    let digits = |v: &[char]| -> Vec<char> { v.iter().copied().filter(|c| c.is_numeric()).collect() };
    if digits(&w) != digits(&g) {
        return Match::No;
    }
    if distance(&w, &g) <= allowed_mistakes(w.len()) {
        Match::Close
    } else {
        Match::No
    }
}

/// How the questions of a test are answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerStyle {
    #[default]
    Choose,
    Type,
    Mixed,
}

impl AnswerStyle {
    pub const ALL: [AnswerStyle; 3] = [Self::Choose, Self::Type, Self::Mixed];
}

/// Like [`build_paper`], with written questions where the style asks for them. A card whose answer
/// is too long to type is asked by choice in a mixed test and left out of a written one.
pub fn build_styled_paper(cards: &[Candidate], excluded: usize, size: usize, focus: Option<&HashSet<u64>>, style: AnswerStyle, rng: &mut Rng) -> Result<Paper, PaperError> {
    build_styled_paper_weighted(cards, excluded, size, focus, None, style, rng)
}

/// [`build_styled_paper`] where the cards asked are drawn by weight (see [`question_order`]).
#[allow(clippy::too_many_arguments)]
pub fn build_styled_paper_weighted(cards: &[Candidate], excluded: usize, size: usize, focus: Option<&HashSet<u64>>, weights: Option<&HashMap<u64, f32>>, style: AnswerStyle, rng: &mut Rng) -> Result<Paper, PaperError> {
    if style == AnswerStyle::Choose {
        return build_paper_weighted(cards, excluded, size, focus, weights, rng);
    }
    let size = size.max(1);
    let order = question_order(cards, focus, weights, rng);
    let mut written: Vec<Question> = Vec::new();
    let mut choose_ids: HashSet<u64> = HashSet::new();
    let mut left_out = 0;
    for &i in &order {
        if written.len() + choose_ids.len() >= size {
            break;
        }
        let card = &cards[i];
        let cloze = is_cloze(&card.front);
        // Which side would be typed: the back, or the front when only that one is short.
        let back_ok = typeable(&card.back);
        let front_ok = !cloze && typeable(&card.front);
        let direction = match (back_ok, front_ok) {
            (true, true) => if rng.below(2) == 0 { Direction::FrontToBack } else { Direction::BackToFront },
            (true, false) => Direction::FrontToBack,
            (false, true) => Direction::BackToFront,
            (false, false) => {
                if style == AnswerStyle::Mixed {
                    choose_ids.insert(card.id);
                } else {
                    left_out += 1;
                }
                continue;
            }
        };
        // In a mixed test about half of the typeable cards are still asked by choice.
        if style == AnswerStyle::Mixed && rng.below(2) == 0 {
            choose_ids.insert(card.id);
            continue;
        }
        let (prompt, answer) = if direction == Direction::BackToFront { (&card.back, &card.front) } else { (&card.front, &card.back) };
        written.push(Question { card: card.id, direction, prompt: prompt.clone(), choices: vec![answer.clone()], correct: 0, written: true });
    }
    let mut questions = written;
    if !choose_ids.is_empty() {
        // Needs at least two cards with different answers; with fewer, those cards are dropped.
        if let Ok(paper) = build_paper(cards, excluded, choose_ids.len(), Some(&choose_ids), rng) {
            questions.extend(paper.questions);
        }
    }
    if questions.is_empty() {
        return Err(PaperError::TooFewCards { usable: cards.len().saturating_sub(left_out) });
    }
    rng.shuffle(&mut questions);
    Ok(Paper { questions, requested: size, excluded: excluded + left_out })
}

// ----- statistics -----

#[derive(Debug, Clone, PartialEq)]
pub struct Overall {
    pub tests: usize,
    pub questions: usize,
    pub correct: usize,
    pub seconds: u64,
    pub average: f32,
    pub best: f32,
}

pub fn overall(results: &[TestResult]) -> Option<Overall> {
    let scored: Vec<&TestResult> = results.iter().filter(|r| r.score().is_some()).collect();
    if scored.is_empty() {
        return None;
    }
    let questions: usize = scored.iter().map(|r| r.total()).sum();
    let correct: usize = scored.iter().map(|r| r.correct()).sum();
    Some(Overall {
        tests: scored.len(),
        questions,
        correct,
        seconds: scored.iter().map(|r| u64::from(r.seconds)).sum(),
        average: correct as f32 / questions as f32,
        best: scored.iter().filter_map(|r| r.score()).fold(0.0, f32::max),
    })
}

/// The lowest-scoring tests. Ties go to the larger and then the more recent test.
pub fn hardest_tests(results: &[TestResult], limit: usize) -> Vec<&TestResult> {
    let mut v: Vec<&TestResult> = results.iter().filter(|r| r.score().is_some()).collect();
    v.sort_by(|a, b| {
        a.score()
            .partial_cmp(&b.score())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.total().cmp(&a.total()))
            .then(b.finished_ms.cmp(&a.finished_ms))
    });
    v.truncate(limit);
    v
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeckDifficulty {
    pub deck: u64,
    pub name: String,
    pub tests: usize,
    pub questions: usize,
    pub accuracy: f32,
}

/// Decks ranked from hardest to easiest by the share of questions answered
/// correctly. Decks with fewer than `min_questions` answers are left out: a
/// handful of answers says little.
pub fn deck_difficulty(results: &[TestResult], min_questions: usize) -> Vec<DeckDifficulty> {
    let mut by_deck: HashMap<u64, (String, i64, usize, usize, usize)> = HashMap::new();
    for r in results.iter().filter(|r| r.score().is_some()) {
        let e = by_deck.entry(r.deck).or_insert((r.deck_name.clone(), i64::MIN, 0, 0, 0));
        if r.finished_ms >= e.1 {
            e.0.clone_from(&r.deck_name);
            e.1 = r.finished_ms;
        }
        e.2 += 1;
        e.3 += r.total();
        e.4 += r.correct();
    }
    let mut out: Vec<DeckDifficulty> = by_deck
        .into_iter()
        .filter(|(_, v)| v.3 >= min_questions)
        .map(|(deck, v)| DeckDifficulty { deck, name: v.0, tests: v.2, questions: v.3, accuracy: v.4 as f32 / v.3 as f32 })
        .collect();
    out.sort_by(|a, b| a.accuracy.partial_cmp(&b.accuracy).unwrap_or(std::cmp::Ordering::Equal).then(b.questions.cmp(&a.questions)).then(a.name.cmp(&b.name)));
    out
}

/// Accuracy for each direction: `((asked, correct) term→meaning, (asked, correct) meaning→term)`.
pub fn direction_accuracy(results: &[TestResult]) -> ((usize, usize), (usize, usize)) {
    let (mut ft, mut bt) = ((0, 0), (0, 0));
    for item in results.iter().flat_map(|r| &r.items) {
        let side = match item.direction {
            Direction::FrontToBack => &mut ft,
            Direction::BackToFront => &mut bt,
        };
        side.0 += 1;
        side.1 += usize::from(item.correct);
    }
    (ft, bt)
}

/// Change in average score: the latest `window` tests against the `window` before
/// them (in percentage points, -100..100). Needs at least `2 * window` tests.
pub fn trend(results: &[TestResult], window: usize) -> Option<f32> {
    let mut scored: Vec<&TestResult> = results.iter().filter(|r| r.score().is_some()).collect();
    if window == 0 || scored.len() < 2 * window {
        return None;
    }
    scored.sort_by_key(|r| r.finished_ms);
    let avg = |slice: &[&TestResult]| {
        let q: usize = slice.iter().map(|r| r.total()).sum();
        slice.iter().map(|r| r.correct()).sum::<usize>() as f32 / q as f32
    };
    let n = scored.len();
    Some((avg(&scored[n - window..]) - avg(&scored[n - 2 * window..n - window])) * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(n: usize) -> Vec<Candidate> {
        (0..n)
            .map(|i| Candidate { id: i as u64 + 1, front: format!("term {i}"), back: format!("meaning {i}") })
            .collect()
    }

    #[test]
    fn papers_never_repeat_a_card_and_have_one_right_answer() {
        let cards = deck(300);
        for size in [20, 50, 100] {
            let paper = build_paper(&cards, 0, size, None, &mut Rng::new(size as u64)).expect("paper");
            assert_eq!(paper.questions.len(), size);
            let unique: HashSet<u64> = paper.questions.iter().map(|q| q.card).collect();
            assert_eq!(unique.len(), size, "no card twice");
            for q in &paper.questions {
                assert_eq!(q.choices.len(), CHOICES);
                let keys: HashSet<String> = q.choices.iter().map(|c| key(c)).collect();
                assert_eq!(keys.len(), CHOICES, "answers differ");
                let card = &cards[(q.card - 1) as usize];
                let right = if q.direction == Direction::FrontToBack { &card.back } else { &card.front };
                assert_eq!(&q.choices[q.correct], right);
            }
        }
    }

    #[test]
    fn the_right_position_is_unpredictable_but_never_a_long_streak() {
        let mut counts = [0usize; CHOICES];
        for seed in 0..40u64 {
            let paper = build_paper(&deck(200), 0, 100, None, &mut Rng::new(seed)).expect("paper");
            let positions: Vec<usize> = paper.questions.iter().map(|q| q.correct).collect();
            for w in positions.windows(3) {
                assert!(!(w[0] == w[1] && w[1] == w[2]), "three in a row (seed {seed})");
            }
            for p in positions {
                counts[p] += 1;
            }
        }
        // 4000 answers: every slot should be near 1000 (a fixed or history-based rule would not be).
        for c in counts {
            assert!((800..=1200).contains(&c), "slot counts {counts:?}");
        }
    }

    #[test]
    fn wrong_answers_are_spread_over_the_deck() {
        let cards = deck(60);
        let paper = build_paper(&cards, 0, 50, None, &mut Rng::new(3)).expect("paper");
        let mut seen = HashSet::new();
        for q in &paper.questions {
            for (i, c) in q.choices.iter().enumerate() {
                if i != q.correct {
                    seen.insert(key(c));
                }
            }
        }
        assert!(seen.len() >= 40, "wrong answers should not keep repeating, got {}", seen.len());
    }

    #[test]
    fn both_directions_appear() {
        let paper = build_paper(&deck(200), 0, 100, None, &mut Rng::new(7)).expect("paper");
        let front = paper.questions.iter().filter(|q| q.direction == Direction::FrontToBack).count();
        assert!((25..=75).contains(&front), "roughly balanced, got {front}");
    }

    #[test]
    fn small_decks_give_a_shortfall_not_repeats() {
        let paper = build_paper(&deck(7), 0, 20, None, &mut Rng::new(1)).expect("paper");
        assert_eq!(paper.questions.len(), 7);
        assert_eq!(paper.shortfall(), 13);
        assert!(paper.questions.iter().all(|q| q.choices.len() == 4));
        let two = build_paper(&deck(2), 0, 20, None, &mut Rng::new(1)).expect("paper");
        assert_eq!(two.questions.len(), 2);
        assert!(two.questions.iter().all(|q| q.choices.len() == 2));
    }

    #[test]
    fn unusable_decks_are_refused() {
        assert_eq!(build_paper(&deck(1), 0, 20, None, &mut Rng::new(1)).err(), Some(PaperError::TooFewCards { usable: 1 }));
        assert!(build_paper(&[], 0, 20, None, &mut Rng::new(1)).is_err());
        let same: Vec<Candidate> = (0..5).map(|i| Candidate { id: i + 1, front: "x".into(), back: "y".into() }).collect();
        assert!(build_paper(&same, 0, 20, None, &mut Rng::new(1)).is_err(), "no way to tell the answers apart");
    }

    #[test]
    fn duplicate_answers_never_become_wrong_options() {
        // Many cards share the meaning "the"; none may appear as a wrong option next to it.
        let mut cards = deck(10);
        for c in cards.iter_mut().take(6) {
            c.back = "The  Same".into();
        }
        for seed in 0..50 {
            let paper = build_paper(&cards, 0, 10, None, &mut Rng::new(seed)).expect("paper");
            for q in &paper.questions {
                let keys: HashSet<String> = q.choices.iter().map(|c| key(c)).collect();
                assert_eq!(keys.len(), q.choices.len());
            }
        }
    }

    #[test]
    fn eligibility_skips_empty_occlusion_and_duplicates() {
        let mut cards = deck(3);
        cards.push(Candidate { id: 90, front: "  ".into(), back: "b".into() });
        cards.push(Candidate { id: 91, front: "<img src=\"a.png\" data-funki-io=\"1|0|\">".into(), back: "b".into() });
        cards.push(cards[0].clone());
        let (usable, excluded) = eligible(cards);
        assert_eq!((usable.len(), excluded), (3, 2));
    }

    #[test]
    fn cloze_cards_are_only_asked_forwards() {
        let cards: Vec<Candidate> = (0..30)
            .map(|i| Candidate { id: i + 1, front: format!("a <span class=\"cloze\">[...]</span> {i}"), back: format!("a word {i}") })
            .collect();
        let paper = build_paper(&cards, 0, 30, None, &mut Rng::new(3)).expect("paper");
        assert!(paper.questions.iter().all(|q| q.direction == Direction::FrontToBack));
    }

    fn result(id: u64, deck: u64, ms: i64, marks: &[(u64, Direction, bool)]) -> TestResult {
        TestResult {
            id,
            deck,
            deck_name: format!("Deck {deck}"),
            finished_ms: ms,
            seconds: 60,
            requested: marks.len() as u32,
            items: marks
                .iter()
                .map(|&(card, direction, correct)| TestItem {
                    card,
                    direction,
                    prompt: format!("p{card}"),
                    answer: format!("a{card}"),
                    chosen: Some(if correct { format!("a{card}") } else { "x".into() }),
                    correct,
                    ..Default::default()
                })
                .collect(),
            exam: None,
        }
    }

    #[test]
    fn grading_counts_skips_as_wrong() {
        let paper = build_paper(&deck(10), 0, 4, None, &mut Rng::new(5)).expect("paper");
        let answers = vec![Some(paper.questions[0].correct), None, Some(99), Some((paper.questions[3].correct + 1) % 4)];
        let r = grade(&paper, &answers, 1, "D", 1, 0, 5);
        assert_eq!((r.total(), r.correct(), r.skipped()), (4, 1, 2));
        assert_eq!(r.score(), Some(0.25));
        assert!(!r.items[3].correct && r.items[3].chosen.is_some());
    }

    #[test]
    fn test_and_deck_rankings() {
        use Direction::*;
        let easy = result(1, 1, 100, &[(1, FrontToBack, true); 12]);
        let hard = result(2, 2, 200, &[(1, FrontToBack, false), (2, BackToFront, true), (3, FrontToBack, false), (4, FrontToBack, false), (5, BackToFront, true), (6, FrontToBack, false), (7, FrontToBack, false), (8, FrontToBack, false), (9, FrontToBack, false), (10, FrontToBack, false), (11, FrontToBack, true), (12, FrontToBack, false)]);
        let empty = result(3, 3, 300, &[]);
        let all = vec![easy, hard, empty];
        let worst = hardest_tests(&all, 5);
        assert_eq!(worst.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 1], "empty tests are ignored");
        let decks = deck_difficulty(&all, 10);
        assert_eq!(decks.iter().map(|d| d.deck).collect::<Vec<_>>(), vec![2, 1]);
        assert!(deck_difficulty(&all, 13).is_empty());
        let o = overall(&all).expect("overall");
        assert_eq!((o.tests, o.questions, o.correct), (2, 24, 15));
        assert!(overall(&[]).is_none() && overall(&[result(1, 1, 1, &[])]).is_none());
    }

    #[test]
    fn trend_needs_enough_tests() {
        use Direction::*;
        let t = |id, ms, right: bool| result(id, 1, ms, &[(1, FrontToBack, right), (2, FrontToBack, right)]);
        let few = vec![t(1, 1, false), t(2, 2, true)];
        assert_eq!(trend(&few, 2), None);
        let many = vec![t(1, 1, false), t(2, 2, false), t(3, 3, true), t(4, 4, true)];
        assert_eq!(trend(&many, 2), Some(100.0));
        assert_eq!(trend(&many, 0), None);
    }

    #[test]
    fn snapshots_are_short_and_never_empty() {
        assert_eq!(snapshot("<img src=\"a.png\">"), "[picture or sound]");
        assert!(snapshot(&"word ".repeat(200)).chars().count() <= SNAPSHOT_CHARS);
    }

    #[test]
    fn rng_is_unbiased_enough() {
        let mut rng = Rng::new(42);
        let mut counts = [0usize; 5];
        for _ in 0..50_000 {
            counts[rng.below(5)] += 1;
        }
        assert!(counts.iter().all(|&c| (9_000..=11_000).contains(&c)), "{counts:?}");
    }

    #[test]
    fn written_answers_forgive_case_punctuation_and_a_slip_in_longer_words_only() {
        assert_eq!(matches_written("  Paris ", "<b>paris</b>"), Match::Exact);
        assert_eq!(matches_written("U.S.A.", "USA"), Match::Exact);
        assert_eq!(matches_written("well-known", "well known"), Match::Exact);
        assert_eq!(matches_written("Photosythesis", "photosynthesis"), Match::Close);
        assert_eq!(matches_written("cat", "car"), Match::No, "short answers must be exact");
        assert_eq!(matches_written("1914", "1941"), Match::No, "numbers are never forgiven");
        // Spaces never count, wherever they are.
        assert_eq!(matches_written("new york", "newyork"), Match::Exact);
        assert_eq!(matches_written("  ice   cream ", "icecream"), Match::Exact);
        assert_eq!(matches_written("the apple", "the  apple"), Match::Exact);
        // Up to three wrong letters in a long answer, fewer in a short one.
        assert_eq!(matches_written("recieve", "receive"), Match::Close, "a swap is one mistake");
        assert_eq!(matches_written("Mediteranian see", "Mediterranean sea"), Match::Close);
        assert_eq!(matches_written("photosinthesis", "photosynthesis"), Match::Close);
        assert_eq!(matches_written("kontstitution", "konstitution"), Match::Close);
        assert_eq!(matches_written("konstitusyon", "konstitution"), Match::Close, "two wrong letters in twelve");
        assert_eq!(matches_written("konstetusyon", "konstitution"), Match::Close, "three wrong letters in twelve");
        assert_eq!(matches_written("kanstetusyan", "konstitution"), Match::No, "four is too far");
        assert_eq!(matches_written("applx", "apple"), Match::Close);
        assert_eq!(matches_written("appxx", "apple"), Match::No, "two in five is too far");
        assert_eq!(matches_written("route 66", "route 99"), Match::No, "digits are exact");
        assert_eq!(matches_written("rout 66", "route 66"), Match::Close);
        assert_eq!(matches_written("", "x"), Match::No);
        assert_eq!(matches_written("anything", ""), Match::No);
        assert_eq!(matches_written("Ünïcode ñ", "ünïcode ñ"), Match::Exact);
    }

    #[test]
    fn only_short_plain_answers_are_asked_by_typing() {
        assert!(typeable("Paris"));
        assert!(typeable("<b>the capital</b>"));
        assert!(!typeable(""));
        assert!(!typeable("<img src=\"a.png\">"));
        assert!(!typeable("[sound:a.mp3]"));
        assert!(!typeable(&"long ".repeat(12)));
        assert!(!typeable("one two three four five six seven eight"));
    }

    #[test]
    fn styled_papers_type_short_answers_and_choose_the_rest() {
        let mut cards = deck(12);
        cards.push(Candidate { id: 99, front: "long one".into(), back: "this answer goes on and on and on for far too many words to type".into() });
        let mut rng = Rng::new(5);
        let typed = build_styled_paper(&cards, 0, 13, None, AnswerStyle::Type, &mut rng).expect("paper");
        assert_eq!(typed.questions.len(), 13, "the long card is asked the other way round");
        assert!(typed.questions.iter().all(|q| q.written && q.choices.len() == 1));
        assert!(typed.questions.iter().all(|q| q.card != 99 || q.direction == Direction::BackToFront));
        let mixed = build_styled_paper(&cards, 0, 13, None, AnswerStyle::Mixed, &mut rng).expect("paper");
        assert_eq!(mixed.questions.len(), 13);
        assert!(mixed.questions.iter().any(|q| q.written) && mixed.questions.iter().any(|q| !q.written));
        let ids: HashSet<u64> = mixed.questions.iter().map(|q| q.card).collect();
        assert_eq!(ids.len(), 13, "no card twice");
        let none: Vec<Candidate> = vec![Candidate { id: 1, front: "a ".repeat(40), back: "x ".repeat(40) }, Candidate { id: 2, front: "b ".repeat(40), back: "y ".repeat(40) }];
        assert!(build_styled_paper(&none, 0, 5, None, AnswerStyle::Type, &mut rng).is_err());
        // A single card can still be typed.
        let one = vec![Candidate { id: 1, front: "q".into(), back: "a".into() }];
        assert_eq!(build_styled_paper(&one, 0, 5, None, AnswerStyle::Type, &mut rng).expect("paper").questions.len(), 1);
    }

    #[test]
    fn typed_answers_are_graded_and_a_pass_mark_is_met_in_whole_questions() {
        let cards = deck(6);
        let paper = build_styled_paper(&cards, 0, 6, None, AnswerStyle::Type, &mut Rng::new(1)).expect("paper");
        let typed: Vec<String> = paper
            .questions
            .iter()
            .enumerate()
            .map(|(i, q)| if i < 4 { html::plain_text(&q.choices[0]) } else if i == 4 { "wrong".into() } else { String::new() })
            .collect();
        let mut result = grade_typed(&paper, &[None; 6], &typed, 1, "d", 0, 1, 60);
        assert_eq!((result.correct(), result.skipped()), (4, 1));
        assert!(result.items.iter().all(|i| i.written));
        result.exam = Some(ExamMeta { limit_secs: 0, pass_percent: 66, timed_out: false, flagged: 0 });
        assert_eq!(result.passed(), Some(true), "4 of 6 is 66.7 %");
        result.exam = Some(ExamMeta { pass_percent: 67, ..result.exam.unwrap() });
        assert_eq!(result.passed(), Some(false), "needs 5 of 6 for 67 %");
        result.exam = None;
        assert_eq!(result.passed(), None);
        let empty = TestResult { exam: Some(ExamMeta { pass_percent: 0, ..Default::default() }), ..Default::default() };
        assert_eq!(empty.passed(), Some(false), "an empty exam never passes");
    }

    #[test]
    fn papers_and_results_survive_saving_and_old_results_still_load() {
        let paper = build_styled_paper(&deck(8), 0, 8, None, AnswerStyle::Mixed, &mut Rng::new(3)).expect("paper");
        let json = serde_json::to_string(&paper).expect("save");
        let back: Paper = serde_json::from_str(&json).expect("load");
        assert_eq!(back.questions.len(), paper.questions.len());
        let old = r#"{"id":1,"deck":2,"deck_name":"x","finished_ms":3,"seconds":4,"requested":1,"items":[{"card":5,"direction":"front_to_back","prompt":"p","answer":"a","chosen":null,"correct":false}]}"#;
        let result: TestResult = serde_json::from_str(old).expect("old result");
        assert!(result.exam.is_none() && !result.items[0].written);
    }

    #[test]
    fn typed_matching_never_panics_and_ignores_spaces_and_case_on_random_text() {
        let alphabet: Vec<char> = "abcXYZ 09-./é ß漢\u{301}\t ".chars().collect();
        let mut rng = Rng::new(99);
        let mut pick = |n: usize| (rng.next() % n as u64) as usize;
        for _ in 0..3000 {
            let len = 1 + pick(14);
            let a: String = (0..len).map(|_| alphabet[pick(alphabet.len())]).collect();
            let b: String = (0..1 + pick(14)).map(|_| alphabet[pick(alphabet.len())]).collect();
            let _ = matches_written(&a, &b);
            let spaced: String = a.chars().flat_map(|c| [c, ' ']).collect();
            let r1 = matches_written(&a, &a);
            let r2 = matches_written(&spaced.to_ascii_uppercase(), &a);
            assert!(r1 == Match::Exact || r1 == Match::No, "{a:?}");
            assert_eq!(r1, r2, "extra spaces and capitals never change the verdict for {a:?}");
        }
    }
}
