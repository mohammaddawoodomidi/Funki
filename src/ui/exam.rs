// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Test tab: multiple-choice tests over any deck, with an answer key at the end.

use super::dialogs;
use super::face::{self, Blocks, Face};
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{self, Color32, Frame, Id, Key, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use funki::core::html;
use funki::core::model::{Algorithm, Settings};
use funki::core::sfx::Sfx;
use funki::core::quiz::{self, ALL_DECKS, AnswerStyle, CHOICES, ExamMeta, Paper, Rng, SIZES, SavedExam, TestResult};
use funki::core::retention::{self, RETENTION_DECK};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Time limits offered for an exam, in minutes (0 = none), and pass marks in percent.
pub const LIMITS: [u32; 6] = [0, 15, 30, 45, 60, 90];
pub const PASSES: [u8; 5] = [50, 60, 70, 80, 90];
/// Most questions one test may ask.
pub const MAX_QUESTIONS: u32 = 300;

pub struct State {
    phase: Phase,
    pub deck: Option<u64>,
    pub size: u32,
    /// Take the test as a strict exam.
    pub exam: bool,
    pub style: AnswerStyle,
    /// How retention checks are answered, and which deck they are limited to.
    pub ret_style: AnswerStyle,
    pub ret_deck: Option<u64>,
    pub limit_min: u32,
    pub pass: u8,
    /// Show the right answer straight after each question (saved with the other screen choices).
    pub feedback: bool,
    notice: Option<String>,
    /// Set by the study screen just before it starts the quick test that ends a round.
    pub quick_pending: bool,
    delete_armed: Option<u64>,
    scroll_to_test: bool,
    /// Which cards a test can use in the chosen deck; counted a little at a time.
    usable: Option<Usable>,
    /// (content revision, decks with their card counts); shared, so a frame never copies it.
    counts: Option<(u64, Rc<Vec<DeckCount>>)>,
}

/// A deck as the test setup lists it.
struct DeckCount {
    id: u64,
    name: String,
    /// Cards including those of its sub-decks.
    cards: usize,
}

/// The count of usable cards for one deck, worked out in slices of a few milliseconds so a deck
/// of tens of thousands of cards never freezes the window.
struct Usable {
    deck: u64,
    revision: u64,
    deck_count: usize,
    /// Positions (in the library's deck list) of the top-level deck's family.
    family: Vec<usize>,
    /// The chosen deck and its sub-decks.
    own: HashSet<u64>,
    at: (usize, usize),
    seen: HashSet<u64>,
    own_ok: usize,
    own_left_out: usize,
    pool_ok: usize,
    /// The usable cards of the chosen deck, to count the studied ones among them.
    own_ids: Vec<u64>,
    /// How many of them are studied, as of `studied_at` (the library revision it was counted at).
    studied: usize,
    studied_at: u64,
    done: bool,
}

enum Phase {
    Setup,
    Taking(Box<Taking>),
    Review(Box<Review>),
}

struct Taking {
    deck: u64,
    deck_name: String,
    paper: Paper,
    answers: Vec<Option<usize>>,
    index: usize,
    started: Instant,
    prompt: Blocks,
    options: Vec<Blocks>,
    confirm_leave: bool,
    /// The quick test that ends a round of practice.
    quick: bool,
    /// Lock each answer and show the right one straight away.
    feedback: bool,
    /// What was typed for each question (empty for questions answered by choice).
    typed: Vec<String>,
    /// Questions already marked on screen (only with `feedback`).
    checked: Vec<bool>,
    /// Questions flagged to come back to.
    flags: Vec<bool>,
    exam: Option<ExamRun>,
    /// Seconds used before this sitting began (an exam picked up again).
    used_before: u32,
    ret: Option<RetRun>,
    submit_confirm: bool,
    /// Something changed that a saved exam should know about.
    unsaved: bool,
    last_saved: Instant,
    /// The text box of the current question should take the cursor.
    focus_text: bool,
    /// Tells this sitting from the one before it, so the page starts at the top.
    serial: u64,
}

fn next_serial() -> u64 {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct ExamRun {
    limit_secs: u32,
    pass: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Quick,
    Fading,
    Survival,
}

/// A retention check: lives, and the run of right answers in a row.
struct RetRun {
    kind: RunKind,
    lives: u8,
    combo: u32,
    best: u32,
    /// Set when the last life is gone: the number of questions asked.
    over: Option<usize>,
}

impl Taking {
    fn spent(&self) -> u64 {
        u64::from(self.used_before) + self.started.elapsed().as_secs()
    }

    fn remaining(&self) -> Option<u64> {
        self.exam.as_ref().filter(|e| e.limit_secs > 0).map(|e| u64::from(e.limit_secs).saturating_sub(self.spent()))
    }

    fn is_answered(&self, i: usize) -> bool {
        if self.paper.questions[i].written {
            !self.typed[i].trim().is_empty() && (!self.feedback || self.checked[i])
        } else {
            self.answers[i].is_some()
        }
    }

    fn answered(&self) -> usize {
        (0..self.paper.questions.len()).filter(|&i| self.is_answered(i)).count()
    }

    /// The question is marked and can no longer be changed.
    fn locked(&self, i: usize) -> bool {
        self.feedback && self.checked[i]
    }

    /// Marks question `i` on screen (feedback tests) and keeps score for a retention check.
    fn lock(&mut self, i: usize, hit: bool) -> Option<Sfx> {
        self.checked[i] = true;
        if let Some(r) = self.ret.as_mut() {
            if hit {
                r.combo += 1;
                r.best = r.best.max(r.combo);
            } else {
                r.combo = 0;
                if r.kind == RunKind::Survival {
                    r.lives = r.lives.saturating_sub(1);
                    if r.lives == 0 {
                        r.over = Some(i + 1);
                    }
                }
            }
        }
        Some(if hit { Sfx::Correct } else { Sfx::Wrong })
    }

    fn snapshot(&self, deck: u64) -> SavedExam {
        let limit = self.exam.as_ref().map_or(0, |e| e.limit_secs);
        SavedExam {
            deck,
            deck_name: self.deck_name.clone(),
            paper: self.paper.clone(),
            answers: self.answers.clone(),
            typed: self.typed.clone(),
            flags: self.flags.clone(),
            index: self.index,
            used_secs: self.spent().min(u64::from(u32::MAX)) as u32,
            limit_secs: limit,
            pass_percent: self.exam.as_ref().map_or(70, |e| e.pass),
        }
    }
}

/// One line of the answer key, as HTML so pictures and sounds show up too.
struct Row {
    prompt: String,
    answer: String,
    chosen: Option<String>,
    correct: bool,
    written: bool,
}

struct Review {
    result: TestResult,
    rows: Vec<Row>,
    cache: Vec<[Blocks; 3]>,
    /// 0 all, 1 wrong or skipped, 2 skipped only.
    filter: u8,
    /// Cards missed, for "retake missed".
    missed: HashSet<u64>,
}

impl Default for State {
    fn default() -> Self {
        Self { phase: Phase::Setup, deck: None, size: SIZES[0], exam: false, style: AnswerStyle::Choose, ret_style: AnswerStyle::Choose, ret_deck: None, limit_min: 0, pass: 70, feedback: false, notice: None, quick_pending: false, delete_armed: None, scroll_to_test: false, usable: None, counts: None }
    }
}

impl State {
    pub fn from_settings(s: &Settings) -> Self {
        Self { deck: s.test_deck, size: if (1..=MAX_QUESTIONS).contains(&s.test_size) { s.test_size } else { SIZES[0] }, ..Self::default() }
    }

    /// A test is on screen and the rest of the app steps out of the way.
    pub fn focused(&self) -> bool {
        matches!(self.phase, Phase::Taking(_))
    }

    /// Backspace on a finished test goes back to the list of tests.
    pub fn back(&mut self, in_round: bool) -> bool {
        if matches!(self.phase, Phase::Review(_)) && !in_round {
            self.delete_armed = None;
            self.phase = Phase::Setup;
            return true;
        }
        false
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    pub fn load_prefs(&mut self, prefs: &funki::core::model::UiPrefs) {
        self.feedback = prefs.test_feedback;
        self.exam = prefs.test_exam;
        self.style = prefs.test_style;
        self.ret_style = prefs.retention_style;
        self.limit_min = if LIMITS.contains(&prefs.test_limit) { prefs.test_limit } else { 0 };
        self.pass = if (1..=100).contains(&prefs.test_pass) { prefs.test_pass } else { 70 };
    }

    pub fn save_prefs(&self, prefs: &mut funki::core::model::UiPrefs) {
        prefs.test_feedback = self.feedback;
        prefs.test_exam = self.exam;
        prefs.test_style = self.style;
        prefs.retention_style = self.ret_style;
        prefs.test_limit = self.limit_min;
        prefs.test_pass = self.pass;
    }

    #[cfg(feature = "dev")]
    pub fn dev_exam_on(&mut self) {
        self.exam = true;
        self.limit_min = 45;
        self.style = AnswerStyle::Mixed;
    }

    /// Choose the deck for a custom test; the Retention tab then scrolls to the test section once.
    pub fn select(&mut self, deck: u64) {
        self.deck = Some(deck);
        self.scroll_to_test = true;
    }
}

fn deck_counts(app: &mut App) -> Rc<Vec<DeckCount>> {
    let rev = app.lib.content_revision;
    if let Some((r, rows)) = &app.quiz.counts
        && *r == rev
    {
        return Rc::clone(rows);
    }
    // Each deck's cards are added to every deck above it: one pass over the decks, not one pass
    // per pair of decks.
    let lowered: Vec<String> = app.lib.decks.iter().map(|d| d.name.to_lowercase()).collect();
    let mut sums: HashMap<&str, usize> = HashMap::with_capacity(lowered.len());
    for (d, name) in app.lib.decks.iter().zip(&lowered) {
        let mut end = 0;
        while let Some(at) = name[end..].find("::") {
            *sums.entry(&name[..end + at]).or_default() += d.cards.len();
            end += at + 2;
        }
        *sums.entry(name.as_str()).or_default() += d.cards.len();
    }
    let rows: Vec<DeckCount> = app
        .lib
        .decks
        .iter()
        .zip(&lowered)
        .map(|(d, name)| DeckCount { id: d.id, name: d.name.clone(), cards: sums.get(name.as_str()).copied().unwrap_or(0) })
        .collect();
    let mut rows = rows;
    let everything: usize = app.lib.decks.iter().map(|d| d.cards.len()).sum();
    if app.lib.decks.len() > 1 {
        rows.insert(0, DeckCount { id: ALL_DECKS, name: t("test.all_decks").to_owned(), cards: everything });
    }
    let rows = Rc::new(rows);
    app.quiz.counts = Some((rev, Rc::clone(&rows)));
    rows
}

/// How many cards this deck can ask about, how many it cannot use, and how many cards its
/// top-level deck holds (the pool the wrong answers come from). `None` while still counting.
fn usable(app: &mut App, deck: u64, ctx: &egui::Context) -> Option<(usize, usize, usize)> {
    const SLICE: Duration = Duration::from_millis(4);
    let rev = app.lib.content_revision;
    let n_decks = app.lib.decks.len();
    if !app.quiz.usable.as_ref().is_some_and(|u| u.deck == deck && u.revision == rev && u.deck_count == n_decks) {
        app.quiz.usable = Some(Usable {
            deck,
            revision: rev,
            deck_count: n_decks,
            family: app.lib.test_family(deck),
            own: if deck == ALL_DECKS { app.lib.decks.iter().map(|d| d.id).collect() } else { app.lib.tree_ids(deck).into_iter().collect() },
            at: (0, 0),
            seen: HashSet::new(),
            own_ok: 0,
            own_left_out: 0,
            pool_ok: 0,
            own_ids: Vec::new(),
            studied: 0,
            studied_at: u64::MAX,
            done: false,
        });
    }
    let u = app.quiz.usable.as_mut()?;
    if !u.done {
        let started = Instant::now();
        'slice: while let Some(&pos) = u.family.get(u.at.0) {
            let Some(d) = app.lib.decks.get(pos) else {
                u.at = (u.at.0 + 1, 0);
                continue;
            };
            let mine = u.own.contains(&d.id);
            while let Some(c) = d.cards.get(u.at.1) {
                u.at.1 += 1;
                if u.seen.insert(c.id) {
                    let ok = quiz::usable_sides(&c.front, &c.back);
                    u.pool_ok += usize::from(ok);
                    if mine {
                        u.own_ok += usize::from(ok);
                        u.own_left_out += usize::from(!ok);
                        if ok {
                            u.own_ids.push(c.id);
                        }
                    }
                }
                if u.at.1 % 16 == 0 && started.elapsed() >= SLICE {
                    break 'slice;
                }
            }
            u.at = (u.at.0 + 1, 0);
        }
        u.done = u.at.0 >= u.family.len();
        if !u.done {
            ctx.request_repaint();
        }
    }
    u.done.then_some((u.own_ok, u.own_left_out, u.pool_ok))
}

/// How many of the chosen deck's usable cards a test may ask about now: the studied ones, or all
/// of them when the settings allow unstudied cards. Recounted only when the library changed.
fn askable_count(app: &mut App) -> usize {
    let Some(u) = app.quiz.usable.as_mut().filter(|u| u.done) else { return 0 };
    if app.lib.settings.test_unlearned {
        return u.own_ok;
    }
    if u.studied_at != app.lib.revision {
        u.studied = u.own_ids.iter().filter(|id| app.lib.is_studied(**id)).count();
        u.studied_at = app.lib.revision;
    }
    u.studied
}

/// Typical seconds per question, from the tests taken so far (20 s before there are any).
fn pace(app: &App) -> f32 {
    let (secs, questions) = app.lib.tests.iter().filter(|r| r.seconds > 0).fold((0u64, 0u64), |(s, q), r| (s + u64::from(r.seconds), q + r.total() as u64));
    if questions >= 5 { (secs as f32 / questions as f32).clamp(4.0, 120.0) } else { 20.0 }
}

fn minutes_label(seconds: f32) -> String {
    let minutes = (seconds / 60.0).round().max(1.0) as u64;
    format!("≈ {minutes} {}", t("time.min"))
}

fn percent(fraction: f32) -> u32 {
    (fraction * 100.0).round() as u32
}

fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn date(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(String::new, |d| d.format("%Y-%m-%d %H:%M").to_string())
}

/// Everything a test needs to begin.
pub struct Spec {
    pub deck: u64,
    pub name: String,
    pub size: usize,
    /// Only these cards are asked (the rest still supply wrong answers).
    pub focus: Option<HashSet<u64>>,
    pub style: AnswerStyle,
    /// Seconds allowed (0 = none) and the pass mark; `Some` makes it an exam.
    pub exam: Option<(u32, u8)>,
    pub feedback: bool,
    pub retention: Option<RunKind>,
}

pub fn start(app: &mut App, deck: u64, size: usize, focus: Option<&HashSet<u64>>, ctx: &egui::Context) {
    let name = deck_title(app, deck);
    let spec = if app.quiz.exam {
        Spec { deck, name, size, focus: focus.cloned(), style: app.quiz.style, exam: Some((app.quiz.limit_min * 60, app.quiz.pass)), feedback: false, retention: None }
    } else {
        Spec { deck, name, size, focus: focus.cloned(), style: app.quiz.style, exam: None, feedback: app.quiz.feedback, retention: None }
    };
    begin(app, spec, ctx);
}

/// The name a result is filed under.
fn deck_title(app: &App, deck: u64) -> String {
    match deck {
        ALL_DECKS => t("test.all_decks").to_owned(),
        RETENTION_DECK => t("nav.retention").to_owned(),
        _ => app.lib.deck(deck).map(|d| d.name.clone()).unwrap_or_default(),
    }
}

/// Builds the paper and opens the test; false when there were too few cards.
pub fn begin(app: &mut App, spec: Spec, ctx: &egui::Context) -> bool {
    let deck = spec.deck;
    if deck != ALL_DECKS && deck != RETENTION_DECK && app.lib.deck(deck).is_none() {
        return false;
    }
    let quick = std::mem::take(&mut app.quiz.quick_pending);
    // Ask about this deck (and its sub-decks), but offer wrong answers from the whole top-level
    // deck. The cards are copied and checked once.
    let (pool, own) = app.lib.test_material(deck);
    let (cards, _) = quiz::eligible(pool);
    let excluded = own.len().saturating_sub(cards.iter().filter(|c| own.contains(&c.id)).count());
    let narrowed = (own.len() < cards.len()).then_some(own);
    // An explicit choice of cards (retake missed, a retention pick) wins over the deck's own cards.
    let chosen = spec.focus.as_ref().or(narrowed.as_ref());
    // A test asks only about cards the learner has studied, unless the settings allow more. The
    // other cards are still there as wrong answers to choose from. (A retention check is about
    // learned cards to begin with.)
    let focus: Option<HashSet<u64>> = if spec.retention.is_none() && !app.lib.settings.test_unlearned {
        let ids: Vec<u64> = match chosen {
            Some(f) => f.iter().copied().collect(),
            None => cards.iter().map(|c| c.id).collect(),
        };
        Some(app.lib.askable(ids).into_iter().collect())
    } else {
        chosen.cloned()
    };
    if focus.as_ref().is_some_and(HashSet::is_empty) {
        app.quiz.notice = Some(t("test.none_studied").to_owned());
        return false;
    }
    // Without an explicit choice of cards the learning method shapes the test (see `core::testplan`).
    let plan = (spec.focus.is_none() && spec.retention.is_none()).then(|| {
        let usable = cards.iter().map(|c| c.id).filter(|id| focus.as_ref().is_none_or(|f| f.contains(id)));
        app.lib.test_plan(usable, spec.exam.is_some(), funki::core::model::now_ms(), funki::core::stats::today())
    });
    let built = match &plan {
        Some(p) if !p.weights.is_empty() => quiz::build_styled_paper_weighted(&cards, excluded, spec.size, None, Some(&p.weights), spec.style, &mut Rng::from_entropy()),
        _ => quiz::build_styled_paper(&cards, excluded, spec.size, focus.as_ref(), spec.style, &mut Rng::from_entropy()),
    };
    match built {
        Ok(paper) => {
            let n = paper.questions.len();
            app.quiz.notice = None;
            let exam = spec.exam.map(|(limit_secs, pass)| ExamRun { limit_secs, pass });
            let ret = spec.retention.map(|kind| RetRun { kind, lives: retention::LIVES, combo: 0, best: 0, over: None });
            // Exams never show answers on the way; retention checks always do.
            let feedback = if exam.is_some() { false } else { spec.feedback || ret.is_some() };
            let first_written = paper.questions.first().is_some_and(|q| q.written);
            app.quiz.phase = Phase::Taking(Box::new(Taking {
                deck,
                deck_name: spec.name,
                paper,
                answers: vec![None; n],
                index: 0,
                started: Instant::now(),
                prompt: Blocks::default(),
                options: (0..CHOICES).map(|_| Blocks::default()).collect(),
                confirm_leave: false,
                quick,
                feedback,
                typed: vec![String::new(); n],
                checked: vec![false; n],
                flags: vec![false; n],
                exam,
                used_before: 0,
                ret,
                submit_confirm: false,
                unsaved: true,
                last_saved: Instant::now(),
                focus_text: first_written,
                serial: next_serial(),
            }));
            if plan.is_some() && !app.lib.settings.test_unlearned && n < spec.size {
                app.say(&tf("test.studied_only", &[&n, &n]), ctx);
            }
            if spec.retention.is_none() {
                app.lib.settings.test_deck = Some(deck);
                app.lib.settings.test_size = app.quiz.size;
                app.lib.mark_settings();
            }
            ctx.request_repaint();
            true
        }
        Err(_) => {
            app.quiz.notice = Some(t("test.too_few").to_owned());
            false
        }
    }
}

/// Starts a retention check over the given learned cards.
pub fn start_retention(app: &mut App, kind: RunKind, cards: HashSet<u64>, ctx: &egui::Context) -> bool {
    if cards.is_empty() {
        return false;
    }
    let spec = Spec {
        deck: RETENTION_DECK,
        name: t("nav.retention").to_owned(),
        size: cards.len(),
        focus: Some(cards),
        style: app.quiz.ret_style,
        exam: None,
        feedback: true,
        retention: Some(kind),
    };
    begin(app, spec, ctx)
}

/// Picks up the exam that was left open.
pub fn resume(app: &mut App, ctx: &egui::Context) {
    let Some(saved) = app.lib.saved_exam().cloned() else { return };
    let n = saved.paper.questions.len();
    let exam = Some(ExamRun { limit_secs: saved.limit_secs, pass: saved.pass_percent });
    let first_written = saved.paper.questions.get(saved.index).is_some_and(|q| q.written);
    app.quiz.phase = Phase::Taking(Box::new(Taking {
        deck: saved.deck,
        deck_name: saved.deck_name,
        paper: saved.paper,
        answers: saved.answers,
        index: saved.index,
        started: Instant::now(),
        prompt: Blocks::default(),
        options: (0..CHOICES).map(|_| Blocks::default()).collect(),
        confirm_leave: false,
        quick: false,
        feedback: false,
        typed: saved.typed,
        checked: vec![false; n],
        flags: saved.flags,
        exam,
        used_before: saved.used_secs,
        ret: None,
        submit_confirm: false,
        unsaved: false,
        last_saved: Instant::now(),
        focus_text: first_written,
        serial: next_serial(),
    }));
    ctx.request_repaint();
}

fn review_rows_from_paper(result: &TestResult) -> Vec<Row> {
    result
        .items
        .iter()
        .map(|i| Row {
            prompt: html::escape(&i.prompt),
            answer: html::escape(&i.answer),
            chosen: i.chosen.as_deref().map(html::escape),
            correct: i.correct,
            written: i.written,
        })
        .collect()
}

fn review_from(result: TestResult, rows: Vec<Row>) -> Review {
    let missed = result.items.iter().filter(|i| !i.correct).map(|i| i.card).collect();
    let cache = rows.iter().map(|_| Default::default()).collect();
    Review { result, rows, cache, filter: 0, missed }
}

/// Hands the test in. `timed_out`: the time ran out and it goes in as it stands.
fn finish(app: &mut App, ctx: &egui::Context, timed_out: bool) {
    let Phase::Taking(t) = std::mem::replace(&mut app.quiz.phase, Phase::Setup) else { return };
    let mut t = *t;
    // A survival run that lost its last life counts only the questions that were asked.
    if let Some(asked) = t.ret.as_ref().and_then(|r| r.over) {
        t.paper.questions.truncate(asked);
        t.answers.truncate(asked);
        t.typed.truncate(asked);
    }
    let seconds = t.spent().min(u64::from(u32::MAX)) as u32;
    let now = chrono::Local::now().timestamp_millis();
    let mut result = quiz::grade_typed(&t.paper, &t.answers, &t.typed, t.deck, &t.deck_name, 0, now, seconds);
    if let Some(e) = &t.exam {
        result.exam = Some(ExamMeta { limit_secs: e.limit_secs, pass_percent: e.pass, timed_out, flagged: t.flags.iter().filter(|f| **f).count() as u32 });
        app.lib.save_exam(None);
    }
    let rows = review_rows_from_paper(&result);
    let marks: Vec<(u64, bool)> = result.items.iter().filter(|i| i.chosen.is_some()).map(|i| (i.card, i.correct)).collect();
    let id = app.lib.record_test(result.clone());
    app.lib.add_deck_seconds(if t.deck == ALL_DECKS || t.deck == RETENTION_DECK { 0 } else { t.deck }, u64::from(seconds));
    if let Some(r) = &t.ret {
        app.lib.record_retention(&marks, now);
        app.lib.note_run(r.best);
    }
    result.id = id;
    if let Some(round) = app.round.as_mut()
        && t.quick
        && round.deck == t.deck
        && round.test_id.is_none()
    {
        round.test_id = Some(id);
    }
    let score = result.score().unwrap_or(0.0);
    app.quiz.phase = Phase::Review(Box::new(review_from(result, rows)));
    app.effect(Sfx::for_test(score));
    ctx.request_repaint();
}

pub fn show(app: &mut App, ui: &mut Ui) {
    match &app.quiz.phase {
        Phase::Setup => super::retention::show(app, ui),
        Phase::Review(_) => review(app, ui),
        Phase::Taking(_) => take(app, ui),
    }
}

/// The full-window test (no sidebar), like a study session.
pub fn show_focused(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let compact = app.compact;
    egui::CentralPanel::default().frame(Frame::new().fill(pal.bg).inner_margin(Margin::symmetric(if compact { 12 } else { 24 }, 14))).show(ui, |ui| {
        take(app, ui);
    });
}

// ---------------------------------------------------------------- setup

/// What the person asked for on the "Test yourself" part of the Retention tab.
#[derive(Default)]
pub struct SetupActs {
    start_with: Option<usize>,
    open: Option<u64>,
    reset: bool,
    resume_it: bool,
    discard_it: bool,
}

/// The custom test and exam part of the Retention tab: resume card, set-up card, progress and history.
pub fn setup_body(app: &mut App, ui: &mut Ui, acts: &mut SetupActs) {
    let pal = app.pal;
    let counts = deck_counts(app);
    if app.quiz.deck.is_none_or(|d| !counts.iter().any(|c| c.id == d)) {
        app.quiz.deck = counts.iter().find(|c| c.cards >= 2).or(counts.first()).map(|c| c.id);
    }
    let heading = ui.label(bold_text(t("test.title"), 22.0));
    if std::mem::take(&mut app.quiz.scroll_to_test) {
        heading.scroll_to_me(Some(egui::Align::TOP));
    }
    ui.add(egui::Label::new(RichText::new(t("test.subtitle")).color(pal.muted)).wrap());
    if !app.lib.tests.is_empty() {
        ui.add_space(2.0);
        ui.label(RichText::new(tf("test.pace", &[&(pace(app).round() as u64)])).color(pal.muted).size(13.0));
    }
    ui.add_space(10.0);
    resume_card(app, ui, &mut acts.resume_it, &mut acts.discard_it);
    if counts.is_empty() {
        ui.label(RichText::new(t("test.no_decks")).color(pal.muted));
        return;
    }
    let wide = ui.available_width() >= 820.0;
    if wide {
        // Side by side: set up a test on the left, progress and history on the right.
        ui.columns(2, |cols| {
            setup_card(app, &mut cols[0], &counts, &mut acts.start_with);
            progress_card(app, &mut cols[1], &mut acts.reset, 0.0);
            recent_list(app, &mut cols[1], &mut acts.open);
        });
    } else {
        setup_card(app, ui, &counts, &mut acts.start_with);
        progress_card(app, ui, &mut acts.reset, 14.0);
        recent_list(app, ui, &mut acts.open);
    }
}

/// Carry out what `setup_body` collected, once the page is drawn.
pub fn apply_setup(app: &mut App, acts: SetupActs, ctx: &egui::Context) {
    if acts.resume_it {
        resume(app, ctx);
        return;
    }
    if acts.discard_it {
        app.lib.save_exam(None);
    }
    if let Some(n) = acts.start_with
        && let Some(deck) = app.quiz.deck
    {
        start(app, deck, n, None, ctx);
    }
    if let Some(id) = acts.open
        && let Some(result) = app.lib.tests.iter().find(|r| r.id == id).cloned()
    {
        let rows = review_rows_from_paper(&result);
        app.quiz.phase = Phase::Review(Box::new(review_from(result, rows)));
    }
    if acts.reset {
        app.dialog = Some(super::dialogs::Dialog::ResetTests);
    }
}

fn setup_card(app: &mut App, ui: &mut Ui, counts: &[DeckCount], start_with: &mut Option<usize>) {
    let all_usable = usable(app, app.quiz.deck.unwrap_or(0), &ui.ctx().clone());
    // What a test can ask about is the studied cards (or every card, if the settings say so).
    let askable = askable_count(app);
    let counted = all_usable.map(|(_, left_out, pool)| (askable, left_out, pool));
    let unstudied_left = all_usable.is_some_and(|(own, _, _)| own > askable);
    let pal = app.pal;
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(18).inner_margin(Margin::same(18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        App::flow(app.rtl, ui, |ui| {
            // Practice or exam.
            ui.horizontal_wrapped(|ui| {
                if widgets::choice(ui, &pal, widgets::icon_label(icons::BOOK_OPEN, t("test.mode_practice"), 14.0, if app.quiz.exam { pal.text } else { pal.accent_text }), !app.quiz.exam).clicked() {
                    app.quiz.exam = false;
                }
                if widgets::choice(ui, &pal, widgets::icon_label(icons::GRADUATION_CAP, t("test.mode_exam"), 14.0, if app.quiz.exam { pal.accent_text } else { pal.text }), app.quiz.exam).clicked() {
                    app.quiz.exam = true;
                }
            });
            ui.add(egui::Label::new(RichText::new(t(if app.quiz.exam { "test.exam_hint" } else { "test.practice_hint" })).color(pal.muted).size(12.5)).wrap());
            ui.add_space(8.0);
            ui.label(RichText::new(t("test.deck")).color(pal.muted).size(13.0));
            let current = counts.iter().find(|c| Some(c.id) == app.quiz.deck);
            let shown = current.map(|c| format!("{}  ({})", c.name, c.cards)).unwrap_or_default();
            egui::ComboBox::from_id_salt("test-deck").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
                for c in counts {
                    ui.selectable_value(&mut app.quiz.deck, Some(c.id), format!("{}  ({})", c.name, c.cards));
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new(t("test.size")).color(pal.muted).size(13.0));
            let usable_now = counted.map_or(usize::MAX, |c| c.0);
            let spq = pace(app);
            let gap = if ui.available_width() < 260.0 { 6.0 } else { 10.0 };
            let card_w = ((ui.available_width() - gap * 2.0) / 3.0).max(52.0);
            let small = card_w < 78.0;
            let layout = if app.rtl { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
            // Lengths longer than the deck would all mean "every card"; the "All" chip covers that.
            let presets: Vec<u32> = SIZES.into_iter().filter(|s| *s as usize <= usable_now).collect();
            if !presets.is_empty() {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 74.0), layout, |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for size in presets {
                    let on = app.quiz.size == size;
                    let (rect, r) = ui.allocate_exact_size(vec2(card_w, 74.0), Sense::click());
                    ui.painter().rect_filled(rect, 14, if on { pal.accent } else { pal.raised });
                    if r.hovered() && !on {
                        ui.painter().rect_stroke(rect, 14, Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let questions = (size as usize).min(usable_now.max(1));
                    ui.painter().text(egui::pos2(rect.center().x, rect.top() + 28.0), egui::Align2::CENTER_CENTER, size.to_string(), egui::FontId::new(if small { 21.0 } else { 26.0 }, super::theme::bold()), if on { pal.on_accent } else { pal.text });
                    ui.painter().text(egui::pos2(rect.center().x, rect.top() + 54.0), egui::Align2::CENTER_CENTER, minutes_label(questions as f32 * spq), egui::FontId::proportional(if small { 11.5 } else { 13.0 }), if on { pal.on_accent } else { pal.muted });
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, size.to_string()));
                    if r.clicked() {
                        app.quiz.size = size;
                    }
                }
            });
            }
            // Any other number, or every usable card.
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let mut n = app.quiz.size;
                if ui.add(egui::DragValue::new(&mut n).range(1..=MAX_QUESTIONS).speed(0.5)).changed() {
                    app.quiz.size = n.clamp(1, MAX_QUESTIONS);
                }
                if let Some((all, _, _)) = counted
                    && all > 0
                {
                    let every = (all as u32).min(MAX_QUESTIONS);
                    if widgets::choice(ui, &pal, tf("test.all_cards", &[&every]), app.quiz.size == every).clicked() {
                        app.quiz.size = every;
                    }
                }
            });
            // How the cards are chosen: by what the learning method knows about each one.
            let how = match app.lib.settings.algorithm {
                Algorithm::Funki => "test.plan_funki",
                Algorithm::Sm2 => "test.plan_sm2",
                Algorithm::Fsrs => "test.plan_fsrs",
            };
            ui.add_space(6.0);
            ui.add(egui::Label::new(widgets::note(icons::BRAIN, t(how), 12.5, pal.muted)).wrap());
            if app.quiz.exam {
                ui.add(egui::Label::new(RichText::new(t("test.plan_exam")).color(pal.muted).size(12.5)).wrap());
            }
            // How the questions are answered.
            ui.add_space(8.0);
            ui.label(RichText::new(t("test.answer_by")).color(pal.muted).size(13.0));
            ui.horizontal_wrapped(|ui| {
                for (style, glyph, key) in [(AnswerStyle::Choose, icons::LIST_CHECKS, "test.by_choose"), (AnswerStyle::Type, icons::KEYBOARD, "test.by_type"), (AnswerStyle::Mixed, icons::SHUFFLE, "test.by_mixed")] {
                    let on = app.quiz.style == style;
                    if widgets::choice(ui, &pal, widgets::icon_label(glyph, t(key), 14.0, if on { pal.accent_text } else { pal.text }), on).clicked() {
                        app.quiz.style = style;
                    }
                }
            });
            if app.quiz.style != AnswerStyle::Choose {
                ui.add(egui::Label::new(RichText::new(t("test.type_hint")).color(pal.muted).size(12.5)).wrap());
            }
            if app.quiz.exam {
                ui.add_space(8.0);
                ui.label(RichText::new(t("test.time_limit")).color(pal.muted).size(13.0));
                ui.horizontal_wrapped(|ui| {
                    for m in LIMITS {
                        let label = if m == 0 { t("test.no_limit").to_owned() } else { format!("{m} {}", t("time.min")) };
                        if widgets::choice(ui, &pal, label, app.quiz.limit_min == m).clicked() {
                            app.quiz.limit_min = m;
                        }
                    }
                });
                let asked = (app.quiz.size as usize).min(usable_now.max(1)) as f32;
                let suggested = ((asked * spq / 60.0 / 5.0).ceil() * 5.0).max(5.0) as u32;
                ui.add(egui::Label::new(RichText::new(tf("test.time_suggest", &[&suggested])).color(pal.muted).size(12.5)).wrap());
                ui.add_space(8.0);
                ui.label(RichText::new(t("test.pass_mark")).color(pal.muted).size(13.0));
                ui.horizontal_wrapped(|ui| {
                    for p in PASSES {
                        if widgets::choice(ui, &pal, format!("{p}%"), app.quiz.pass == p).clicked() {
                            app.quiz.pass = p;
                        }
                    }
                });
            }
            let (n, excluded, pool) = counted.unwrap_or((0, 0, 0));
            let ready = counted.is_some() && n >= 1 && (pool >= 2 || app.quiz.style == AnswerStyle::Type);
            let wanted = app.quiz.size as usize;
            ui.add_space(4.0);
            if counted.is_none() {
                ui.add(egui::Label::new(widgets::note(icons::CLOCK, t("test.counting"), 13.5, pal.muted)).wrap());
            } else if !ready && unstudied_left && n == 0 {
                ui.add(egui::Label::new(widgets::note(icons::TRIANGLE_ALERT, t("test.none_studied"), 14.0, pal.repeat)).wrap());
            } else if !ready {
                ui.add(egui::Label::new(widgets::note(icons::TRIANGLE_ALERT, t("test.too_few"), 14.0, pal.repeat)).wrap());
            } else if n < wanted {
                ui.add(egui::Label::new(widgets::note(icons::INFO, &tf("test.shortfall", &[&n, &n]), 13.5, pal.muted)).wrap());
            }
            if let (true, Some((own, _, _))) = (unstudied_left && n > 0, all_usable) {
                ui.add(egui::Label::new(widgets::note(icons::INFO, &tf("test.studied_of", &[&n, &own]), 13.5, pal.muted)).wrap());
            }
            if counted.is_some() && excluded > 0 {
                ui.add(egui::Label::new(widgets::note(icons::INFO, &tf("test.excluded", &[&excluded]), 13.5, pal.muted)).wrap());
            }
            if let Some(notice) = &app.quiz.notice {
                ui.add(egui::Label::new(RichText::new(notice).color(pal.repeat)).wrap());
            }
            if !app.quiz.exam {
                ui.add_space(6.0);
                widgets::check(ui, &mut app.quiz.feedback, t("test.feedback"));
                ui.add(egui::Label::new(RichText::new(t("test.feedback_hint")).color(pal.muted).size(12.5)).wrap());
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(ready, |ui| {
                let label = if app.quiz.exam { t("test.start_exam") } else { t("test.start") };
                if widgets::primary(ui, &pal, icons::PLAY, label).clicked() {
                    *start_with = Some(wanted);
                }
            });
        });
    });
}

/// The exam that was left open, with a way back into it.
fn resume_card(app: &mut App, ui: &mut Ui, resume_it: &mut bool, discard: &mut bool) {
    let pal = app.pal;
    let Some(saved) = app.lib.saved_exam() else { return };
    let (done, total) = (saved.answered(), saved.paper.questions.len());
    let left = (saved.limit_secs > 0).then(|| u64::from(saved.limit_secs).saturating_sub(u64::from(saved.used_secs)));
    let title = saved.deck_name.clone();
    Frame::new().fill(pal.accent_soft).corner_radius(18).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        App::flow(app.rtl, ui, |ui| {
            ui.add(egui::Label::new(widgets::icon_label(icons::GRADUATION_CAP, t("test.in_progress"), 17.0, pal.accent_text)).wrap());
            let mut line = format!("{title} · {}", tf("test.answered_of", &[&done, &total]));
            if let Some(left) = left {
                line.push_str(&format!(" · {} {}", clock(left), t("test.left")));
            }
            ui.add(egui::Label::new(RichText::new(line).color(pal.text).size(13.5)).wrap());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::primary(ui, &pal, icons::PLAY, t("test.resume")).clicked() {
                    *resume_it = true;
                }
                if widgets::ghost(ui, &pal, icons::TRASH_2, t("test.discard")).clicked() {
                    *discard = true;
                }
            });
        });
    });
    ui.add_space(10.0);
}

fn progress_card(app: &mut App, ui: &mut Ui, reset: &mut bool, gap: f32) {
    let pal = app.pal;
                if let Some(all) = quiz::overall(&app.lib.tests) {
                    ui.add_space(gap);
                    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(18).inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        App::flow(app.rtl, ui, |ui| {
                            let sides = |ui: &mut Ui| {
                                ui.label(bold_text(t("test.progress"), 18.0));
                            };
                            App::sides(app.rtl, ui, sides, |ui| {
                                if widgets::ghost(ui, &pal, icons::TRASH_2, t("test.reset_history")).clicked() {
                                    *reset = true;
                                }
                            });
                            let line = tf("test.progress_line", &[&all.tests, &percent(all.average), &percent(all.best)]);
                            ui.add(egui::Label::new(RichText::new(line).color(pal.muted).size(13.5)).wrap());
                            // The latest 20 scores, oldest first.
                            let mut scores: Vec<(i64, f32)> = app.lib.tests.iter().filter_map(|r| r.score().map(|s| (r.finished_ms, s))).collect();
                            scores.sort_by_key(|x| x.0);
                            let tail: Vec<f32> = scores.iter().rev().take(20).rev().map(|x| x.1).collect();
                            ui.add_space(4.0);
                            widgets::sparkline(ui, &tail, 64.0, pal.accent, pal.raised, app.rtl);
                            if let Some(change) = quiz::trend(&app.lib.tests, 3) {
                                let (glyph, color) = if change >= 0.5 { (icons::CHART_COLUMN, pal.pass) } else if change <= -0.5 { (icons::CHART_COLUMN, pal.repeat) } else { (icons::INFO, pal.muted) };
                                ui.add_space(2.0);
                                ui.add(egui::Label::new(widgets::note(glyph, &tf("test.trend", &[&format!("{change:+.0}")]), 13.0, color)).wrap());
                            }
                        });
                    });
                }
}

fn recent_list(app: &mut App, ui: &mut Ui, open: &mut Option<u64>) {
    let pal = app.pal;
                ui.add_space(14.0);
                ui.label(bold_text(t("test.recent"), 20.0));
                if app.lib.tests.is_empty() {
                    ui.label(RichText::new(t("test.none_yet")).color(pal.muted));
                }
                for r in app.lib.tests.iter().rev().take(6) {
                    let Some(score) = r.score() else { continue };
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
                    ui.painter().rect_filled(rect, 14, pal.surface);
                    ui.painter().rect_stroke(rect, 14, Stroke::new(1.0, if response.hovered() { pal.accent } else { pal.border }), egui::StrokeKind::Inside);
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &r.deck_name));
                    if response.clicked() {
                        *open = Some(r.id);
                    }
                    let inner = rect.shrink2(vec2(14.0, 8.0));
                    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(if app.rtl { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) }));
                    let color = score_color_pal(&pal, score);
                    widgets::score_ring(&mut row, 42.0, score, color, pal.raised, &format!("{}", percent(score)), 14.0, color);
                    row.add_space(10.0);
                    row.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(egui::Label::new(bold_text(&r.deck_name, 14.5)).truncate().selectable(false));
                        let mut line = format!("{} · {}/{} · {}", date(r.finished_ms), r.correct(), r.total(), clock(u64::from(r.seconds)));
                        if let Some(passed) = r.passed() {
                            line.push_str(&format!(" · {}", t(if passed { "test.pass_short" } else { "test.fail_short" })));
                        }
                        ui.add(egui::Label::new(RichText::new(line).color(pal.muted).size(12.5)).truncate().selectable(false));
                    });
                    ui.add_space(8.0);
                }
}

// ---------------------------------------------------------------- taking

fn hearts(ui: &mut Ui, pal: &super::theme::Palette, lives: u8) {
    let font = egui::FontId::new(19.0, super::theme::icons());
    let (rect, _) = ui.allocate_exact_size(vec2(23.0 * f32::from(retention::LIVES), 24.0), Sense::hover());
    for n in 0..retention::LIVES {
        let at = egui::pos2(rect.left() + 11.5 + 23.0 * f32::from(n), rect.center().y);
        let color = if n < lives { pal.repeat } else { pal.border };
        ui.painter().text(at, egui::Align2::CENTER_CENTER, icons::HEART, font.clone(), color);
    }
}

/// Whether question `i` is (so far) answered correctly.
fn hit(t_: &Taking, i: usize) -> bool {
    let q = &t_.paper.questions[i];
    if q.written { quiz::matches_written(&t_.typed[i], &q.choices[q.correct]) != quiz::Match::No } else { t_.answers[i] == Some(q.correct) }
}

fn take(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let rtl = app.rtl;
    let compact = app.compact;
    let Phase::Taking(t_) = &mut app.quiz.phase else { return };
    if t_.remaining() == Some(0) {
        finish(app, &ctx, true);
        return;
    }
    let scale = app.lib.settings.card_text.scale();
    let total = t_.paper.questions.len();
    let is_exam = t_.exam.is_some();
    // Keys: 1-4 choose; arrows, Enter or Tab move on; Backspace goes back. A question answered by
    // typing keeps the keyboard for the text box.
    let writes = t_.paper.questions[t_.index].written && !t_.locked(t_.index);
    let modal_open = t_.confirm_leave || t_.submit_confirm;
    let nav = app.nav;
    let mut go: Option<isize> = None;
    let mut sfx: Option<Sfx> = None;
    let mut check_now = false;
    let mut flag_toggle = false;
    let choose = |t_: &mut Taking, n: usize, sfx: &mut Option<Sfx>| {
        let i = t_.index;
        let q = &t_.paper.questions[i];
        if q.written || n >= q.choices.len() || t_.locked(i) {
            return;
        }
        t_.answers[i] = Some(n);
        t_.unsaved = true;
        if t_.feedback {
            let right = n == t_.paper.questions[i].correct;
            *sfx = t_.lock(i, right);
        }
    };
    if !modal_open && app.dialog.is_none() {
        let mut picked: Option<usize> = None;
        // Holding a key must not answer or skip question after question.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { repeat: true, .. })));
        ctx.input(|i| {
            if !writes {
                for (n, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().enumerate() {
                    if i.key_pressed(key) {
                        picked = Some(n);
                    }
                }
                let (prev, next) = if rtl { (Key::ArrowRight, Key::ArrowLeft) } else { (Key::ArrowLeft, Key::ArrowRight) };
                if i.key_pressed(prev) {
                    go = Some(-1);
                }
                if i.key_pressed(next) || i.key_pressed(Key::Enter) {
                    go = Some(1);
                }
                if is_exam && i.key_pressed(Key::F) {
                    flag_toggle = true;
                }
            }
            if i.key_pressed(Key::Escape) {
                t_.confirm_leave = true;
            }
        });
        if let Some(n) = picked {
            choose(t_, n, &mut sfx);
        }
        if nav.back && !writes {
            go = Some(-1);
        }
        if !writes {
            match nav.tab {
                Some(false) => go = Some(1),
                Some(true) => go = Some(-1),
                None => {}
            }
        }
    }
    let (mut back_click, mut next_click) = (false, false);
    let mut leave_clicked = false;
    let mut finish_now = false;
    let mut jump: Option<usize> = None;
    let mut play: Option<String> = None;
    let elapsed = t_.spent();
    ctx.request_repaint_after(std::time::Duration::from_millis(if t_.remaining().is_some_and(|r| r <= 60) { 250 } else { 500 }));

    widgets::centered_column(ui, 760.0, |ui| {
        let narrow = ui.available_width() < 460.0;
        let tiny = ui.available_width() < 330.0;
        let answered = t_.answered();
        // In a short window the spare lines go, so the question and answers fit without scrolling.
        let tight = ui.available_height() < 600.0;
        // Header, progress and the footer buttons stay in view; the rest scrolls, so a short or
        // narrow window can still reach every part of the question.
        App::flow(rtl, ui, |ui| {
            // The leave button sits in the top-right corner; the clock and deck name take the left.
            let start = |ui: &mut Ui| {
                // The clock is the main thing here: how long the test is taking, or how long is left.
                let remaining = t_.remaining();
                let (glyph, shown, fg, bg) = match remaining {
                    Some(r) if r <= 60 => (icons::HOURGLASS, clock(r), pal.repeat, pal.repeat_soft),
                    Some(r) if r <= 300 => (icons::HOURGLASS, clock(r), pal.repeat, pal.raised),
                    Some(r) => (icons::HOURGLASS, clock(r), pal.text, pal.raised),
                    None => (icons::CLOCK, clock(elapsed), pal.text, pal.raised),
                };
                Frame::new().fill(bg).corner_radius(14).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
                    ui.add(egui::Label::new(widgets::icon_label(glyph, &shown, if tiny { 16.0 } else { 20.0 }, fg)).wrap_mode(egui::TextWrapMode::Extend));
                });
                if let Some(r) = &t_.ret {
                    if r.kind == RunKind::Survival {
                        hearts(ui, &pal, r.lives);
                    }
                    if r.combo >= 2 {
                        widgets::chip_with_icon(ui, icons::ZAP, &format!("×{}", r.combo), pal.accent_text, pal.accent_soft);
                    }
                } else if !narrow {
                    ui.add(egui::Label::new(bold_text(&t_.deck_name, 18.0)).truncate());
                }
            };
            let end = |ui: &mut Ui| {
                if widgets::icon_button(ui, &pal, icons::X, t("test.leave")).clicked() {
                    leave_clicked = true;
                }
                if is_exam {
                    let on = t_.flags[t_.index];
                    let glyph_color = if on { pal.repeat } else { pal.muted };
                    let tip = if on { t("test.unflag") } else { t("test.flag") };
                    let r = ui.add(egui::Button::new(widgets::icon_text(icons::FLAG, 18.0).color(glyph_color)).fill(if on { pal.repeat_soft } else { Color32::TRANSPARENT }).corner_radius(12).min_size(vec2(36.0, 36.0))).on_hover_text(tip);
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, tip));
                    if r.clicked() {
                        flag_toggle = true;
                    }
                }
            };
            App::sides(rtl, ui, start, end);
            widgets::progress_bar(ui, answered as f32 / total as f32, 8.0, pal.accent, pal.raised);
            ui.add_space(if tight { 0.0 } else { 4.0 });
            let info = |ui: &mut Ui| {
                ui.add(egui::Label::new(RichText::new(tf("test.question_of", &[&(t_.index + 1), &total])).color(pal.accent_text).size(13.0)).wrap_mode(egui::TextWrapMode::Extend));
                if narrow && t_.ret.is_none() {
                    ui.add(egui::Label::new(RichText::new(format!("· {}", t_.deck_name)).color(pal.muted).size(13.0)).truncate());
                }
                if is_exam {
                    widgets::chip(ui, t("test.exam_badge"), pal.accent_text, pal.accent_soft);
                }
            };
            let flagged = t_.flags.iter().filter(|f| **f).count();
            let unanswered = |ui: &mut Ui| {
                if flagged > 0 {
                    ui.add(egui::Label::new(widgets::icon_label(icons::FLAG, &flagged.to_string(), 13.0, pal.repeat)).wrap_mode(egui::TextWrapMode::Extend));
                }
                if answered < total {
                    ui.add(egui::Label::new(RichText::new(tf("test.unanswered", &[&(total - answered)])).color(pal.muted).size(13.0)).wrap_mode(egui::TextWrapMode::Extend));
                }
            };
            if !tight {
                App::sides(rtl, ui, info, unanswered);
                ui.add_space(4.0);
            }

            let footer_h = 52.0;
            let body_h = (ui.available_height() - footer_h).max(60.0);
            let body_w = ui.available_width();
            ui.allocate_ui(vec2(body_w, body_h), |ui| {
                ScrollArea::vertical().id_salt(("test-take", t_.serial, t_.index)).auto_shrink([false, false]).show(ui, |ui| {
                    App::flow(rtl, ui, |ui| {
                        ui.set_width(ui.available_width());
                        // Question navigator: every question, answered or not; click to jump.
                        let dot = if total <= 30 { 22.0 } else { 13.0 };
                        let gap = if total <= 30 { 4.0 } else { 3.0 };
                        let (cell_w, cell_h) = (dot + gap, if total <= 30 { dot + gap } else { 9.0 + gap });
                        let nav_rows = ((total as f32 * cell_w / ui.available_width().max(1.0)).ceil()).max(1.0);
                        let nav_h = nav_rows * cell_h;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(gap, gap);
                            for i in 0..total {
                                let size = if total <= 30 { vec2(dot, dot) } else { vec2(dot, 9.0) };
                                let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                                let current = i == t_.index;
                                let done = t_.is_answered(i) || (!t_.paper.questions[i].written && t_.answers[i].is_some());
                                let fill = if t_.feedback && t_.checked[i] {
                                    if hit(t_, i) { pal.pass } else { pal.repeat }
                                } else if done {
                                    pal.accent
                                } else {
                                    pal.raised
                                };
                                let radius = if total <= 30 { 13 } else { 3 };
                                ui.painter().rect_filled(rect, radius, fill);
                                if current {
                                    ui.painter().rect_stroke(rect.expand(2.0), radius + 2, Stroke::new(2.0, pal.accent_text), egui::StrokeKind::Outside);
                                }
                                if total <= 30 {
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, (i + 1).to_string(), egui::FontId::proportional(12.0), if done { if t_.feedback { pal.bg } else { pal.on_accent } } else { pal.muted });
                                }
                                if t_.flags[i] {
                                    // A small orange mark in the corner.
                                    let at = if total <= 30 { rect.right_top() + vec2(-1.0, 1.0) } else { rect.center_top() };
                                    ui.painter().circle_filled(at, if total <= 30 { 4.5 } else { 3.0 }, pal.repeat);
                                    ui.painter().circle_stroke(at, if total <= 30 { 4.5 } else { 3.0 }, Stroke::new(1.0, pal.bg));
                                }
                                let tip = tf("test.question_of", &[&(i + 1), &total]);
                                if r.on_hover_text(tip).clicked() {
                                    jump = Some(i);
                                }
                            }
                        });
                        ui.add_space(6.0);

                        let q = t_.paper.questions[t_.index].clone();
                        let blocks = t_.prompt.get(&q.prompt).to_vec();
                        let width = ui.available_width();
                        let locked = t_.locked(t_.index);
                        // Share the height: the answers get what they need, the question gets the rest
                        // (up to what its content wants), and only then does the page scroll.
                        let choice_w = (width - 28.0 - 34.0 - 8.0).max(120.0);
                        let isp = ui.spacing().item_spacing.y;
                        let choices_h: f32 = if q.written {
                            60.0 + if locked { 120.0 } else { 0.0 }
                        } else {
                            q.choices.iter().enumerate().map(|(n, c)| choice_height(t_.options[n].get(c), choice_w, tight, scale) + if tight { 3.0 } else { 6.0 } + isp + 2.0).sum()
                        };
                        let note_h = if t_.feedback { 26.0 + isp } else { 0.0 };
                        let spare = body_h - nav_h - 2.0 * isp - 12.0 - choices_h - note_h - isp;
                        let squeeze = spare < 190.0;
                        let want = face::fit_height(&[&blocks], width, compact || squeeze, scale, 80.0, 340.0) - 30.0;
                        let height = want.min(spare.max(70.0)).max(70.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                        let prompt_is_front = q.direction.prompt_is_front();
                        let face = Face { pal: &pal, rtl, front: prompt_is_front, compact: compact || squeeze, scale, label: "", tone: Some((pal.accent_soft, pal.accent, pal.accent_text)) };
                        face::draw(ui, &mut app.media, &face, &blocks, rect, Id::unique("test-prompt"), &mut play);
                        ui.add_space(6.0);

                        if q.written {
                            let i = t_.index;
                            let verdict = locked.then(|| quiz::matches_written(&t_.typed[i], &q.choices[q.correct]));
                            let edge = match verdict {
                                Some(quiz::Match::No) => pal.repeat,
                                Some(_) => pal.pass,
                                None => pal.accent,
                            };
                            let mut submitted = false;
                            Frame::new().fill(pal.surface).stroke(Stroke::new(2.0, edge)).corner_radius(14).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let edit = egui::TextEdit::singleline(&mut t_.typed[i])
                                    .id(Id::unique(("typed", i)))
                                    .hint_text(t("test.type_here"))
                                    .font(egui::FontId::proportional(face::scaled(19.0, scale)))
                                    .char_limit(160)
                                    .desired_width(f32::INFINITY)
                                    .frame(egui::Frame::NONE)
                                    .interactive(!locked);
                                let r = ui.add(edit);
                                if t_.focus_text && !locked {
                                    r.request_focus();
                                    t_.focus_text = false;
                                }
                                if r.changed() {
                                    t_.unsaved = true;
                                }
                                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    submitted = true;
                                }
                            });
                            if submitted {
                                if t_.feedback && !t_.checked[i] && !t_.typed[i].trim().is_empty() {
                                    check_now = true;
                                } else if !t_.feedback || t_.checked[i] {
                                    go = Some(1);
                                } else {
                                    t_.focus_text = true;
                                }
                            }
                            if let Some(v) = verdict {
                                let (glyph, text, color) = match v {
                                    quiz::Match::Exact => (icons::CIRCLE_CHECK, t("test.right"), pal.pass),
                                    quiz::Match::Close => (icons::CIRCLE_CHECK, t("test.close"), pal.pass),
                                    quiz::Match::No => (icons::INFO, t("test.wrong_now"), pal.repeat),
                                };
                                ui.add_space(6.0);
                                ui.add(egui::Label::new(widgets::note(glyph, text, 14.5, color)).wrap());
                                if v != quiz::Match::Exact {
                                    let blocks = t_.options[0].get(&q.choices[q.correct]).to_vec();
                                    answer_frame(ui, pal.pass, pal.pass_soft, icons::CIRCLE_CHECK, t("test.correct_answer"), |ui| {
                                        face::inline(ui, &mut app.media, &pal, rtl, &blocks, face::scaled(17.0, scale), 110.0, &mut play);
                                    });
                                }
                            } else if !compact && spare > 150.0 {
                                ui.add(egui::Label::new(RichText::new(if t_.feedback { t("test.keys_typed") } else { t("test.keys_typed_exam") }).color(pal.muted).size(12.5)).wrap());
                            }
                            return;
                        }
                        for (n, choice) in q.choices.iter().enumerate() {
                            let selected = t_.answers[t_.index] == Some(n);
                            let blocks = t_.options[n].get(choice).to_vec();
                            // Plain until marked: green for the right one, orange for a wrong pick.
                            let (mut fill, mut edge, mut label) = (pal.surface, pal.border, pal.muted);
                            let right = locked && n == q.correct;
                            let wrong = locked && selected && n != q.correct;
                            if right {
                                (fill, edge, label) = (pal.pass_soft, pal.pass, pal.pass);
                            } else if wrong {
                                (fill, edge, label) = (pal.repeat_soft, pal.repeat, pal.repeat);
                            }
                            let marked = right || wrong;
                            let frame = Frame::new()
                                .fill(fill)
                                .stroke(Stroke::new(if selected || right { 3.0 } else { 1.5 }, if marked { edge } else if selected { pal.accent } else { edge }))
                                .corner_radius(14)
                                .inner_margin(Margin::symmetric(if tiny { 10 } else { 14 }, if tight { 7 } else { 10 }))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let layout = if rtl { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                                    ui.with_layout(layout, |ui| {
                                        let (badge, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                                        let lit = selected || right;
                                        ui.painter().circle_filled(badge.center(), 13.0, if marked { edge } else if selected { pal.accent } else { edge });
                                        if marked {
                                            ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, if right { icons::CHECK } else { icons::X }, egui::FontId::new(15.0, super::theme::icons()), pal.bg);
                                        } else {
                                            ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, (n + 1).to_string(), egui::FontId::new(14.0, super::theme::bold()), if lit { pal.on_accent } else { label });
                                        }
                                        ui.add_space(8.0);
                                        ui.vertical(|ui| {
                                            // One line of text sits level with the number badge, at any text size.
                                            let size = face::scaled(17.0, scale);
                                            ui.add_space(((26.0 - size * 1.3) / 2.0).max(1.0));
                                            face::inline(ui, &mut app.media, &pal, rtl, &blocks, size, 110.0, &mut play);
                                        });
                                    });
                                });
                            let response = ui.interact(frame.response.rect, Id::unique(("test-option", n)), Sense::click());
                            if response.hovered() && !locked {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter().rect_stroke(frame.response.rect, 14, Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
                            }
                            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, format!("{}", n + 1)));
                            if response.clicked() {
                                choose(t_, n, &mut sfx);
                            }
                            ui.add_space(if tight { 3.0 } else { 6.0 });
                        }
                        if locked {
                            let ok = t_.answers[t_.index] == Some(q.correct);
                            let (glyph, text, color) = if ok { (icons::CIRCLE_CHECK, t("test.right"), pal.pass) } else { (icons::INFO, t("test.wrong_now"), pal.repeat) };
                            ui.add(egui::Label::new(widgets::note(glyph, text, 14.5, color)).wrap());
                        } else if !compact && spare > 150.0 {
                            ui.add(egui::Label::new(RichText::new(t("test.keys")).color(pal.muted).size(12.5)).wrap());
                        }
                    });
                });
            });

            ui.add_space(6.0);
            let last = t_.index + 1 >= total;
            let over = t_.ret.as_ref().is_some_and(|r| r.over.is_some());
            let can_check = t_.feedback && t_.paper.questions[t_.index].written && !t_.checked[t_.index] && !t_.typed[t_.index].trim().is_empty();
            App::sides(
                rtl,
                ui,
                |ui| {
                    ui.add_enabled_ui(t_.index > 0 && !over, |ui| {
                        let glyph = if rtl { icons::ARROW_RIGHT } else { icons::ARROW_LEFT };
                        let clicked = if narrow {
                            widgets::icon_button(ui, &pal, glyph, t("test.previous")).clicked()
                        } else {
                            widgets::ghost(ui, &pal, glyph, t("test.previous")).clicked()
                        };
                        if clicked {
                            back_click = true;
                        }
                    });
                },
                |ui| {
                    if can_check {
                        if widgets::primary(ui, &pal, icons::CHECK, t("test.check")).clicked() {
                            check_now = true;
                        }
                        return;
                    }
                    if over {
                        if widgets::primary(ui, &pal, icons::TROPHY, t("test.see_results")).clicked() {
                            finish_now = true;
                        }
                        return;
                    }
                    if is_exam {
                        // Hand in whenever you like; the summary says what is still open.
                        if !last && widgets::soft(ui, &pal, icons::CHECK, t("test.submit")).clicked() {
                            finish_now = true;
                        }
                        let (glyph, label) = (if last { icons::CHECK } else if rtl { icons::ARROW_LEFT } else { icons::ARROW_RIGHT }, if last { t("test.submit") } else { t("test.next") });
                        if widgets::primary(ui, &pal, glyph, label).clicked() {
                            if last { finish_now = true } else { next_click = true }
                        }
                        return;
                    }
                    if !last {
                        if widgets::primary(ui, &pal, if rtl { icons::ARROW_LEFT } else { icons::ARROW_RIGHT }, t("test.next")).clicked() {
                            next_click = true;
                        }
                        if answered == total && widgets::soft(ui, &pal, icons::CHECK, t("test.finish")).clicked() {
                            finish_now = true;
                        }
                    } else {
                        // The last question: finishing is only possible once everything is answered.
                        ui.add_enabled_ui(answered == total, |ui| {
                            if widgets::primary(ui, &pal, icons::CHECK, t("test.finish")).clicked() {
                                finish_now = true;
                            }
                        });
                        if answered < total {
                            ui.add(egui::Label::new(widgets::note(icons::INFO, &tf("test.answer_all", &[&(total - answered)]), 13.0, pal.repeat)).wrap_mode(egui::TextWrapMode::Extend));
                        }
                    }
                },
            );
        });
    });

    if check_now {
        let i = t_.index;
        let ok = hit(t_, i);
        sfx = t_.lock(i, ok);
        t_.unsaved = true;
    }
    if flag_toggle && is_exam {
        let i = t_.index;
        t_.flags[i] = !t_.flags[i];
        t_.unsaved = true;
    }
    let before = t_.index;
    if let Some(i) = jump {
        t_.index = i.min(total - 1);
    }
    if back_click {
        go = Some(-1);
    }
    if next_click {
        go = Some(1);
    }
    let over = t_.ret.as_ref().is_some_and(|r| r.over.is_some());
    if let Some(step) = go {
        let next = t_.index.saturating_add_signed(step).min(total - 1);
        if step > 0 && over {
            finish_now = true;
        } else if step > 0 && t_.index + 1 == total {
            // In a retention check the last card ends it; in an exam the summary comes first.
            finish_now = true;
        } else {
            t_.index = next;
        }
    }
    if t_.index != before {
        t_.unsaved = true;
        t_.focus_text = t_.paper.questions[t_.index].written && !t_.locked(t_.index);
    }
    if leave_clicked {
        t_.confirm_leave = true;
    }
    if finish_now {
        let answered = t_.answered();
        if is_exam {
            t_.submit_confirm = true;
        } else if answered < total && !over {
            // Not allowed yet: take the learner to the first question still open.
            if let Some(first) = (0..total).find(|&i| !t_.is_answered(i)) {
                t_.index = first;
                t_.focus_text = t_.paper.questions[first].written;
            }
        } else {
            finish(app, &ctx, false);
            return;
        }
    }
    let (mut stay_leave, mut really_leave, mut discard) = (false, false, false);
    if t_.confirm_leave {
        let (_, close) = dialogs::modal(&ctx, "test-leave", 420.0, |ui| {
            ui.label(bold_text(t(if is_exam { "test.leave_exam" } else { "test.leave" }), 20.0));
            ui.add(egui::Label::new(RichText::new(t(if is_exam { "test.leave_exam_confirm" } else { "test.leave_confirm" })).color(pal.muted)).wrap());
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if is_exam {
                    if widgets::primary(ui, &pal, icons::SAVE, t("test.leave_save")).clicked() {
                        really_leave = true;
                    }
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("test.discard")).clicked() {
                        discard = true;
                    }
                } else if widgets::danger(ui, &pal, icons::X, t("test.leave")).clicked() {
                    really_leave = true;
                }
                if widgets::ghost(ui, &pal, "", t("test.stay")).clicked() {
                    stay_leave = true;
                }
            });
        });
        if close {
            stay_leave = true;
        }
    }
    let (mut hand_in, mut keep_going, mut to_open) = (false, false, false);
    if t_.submit_confirm {
        let open = total - t_.answered();
        let flagged = t_.flags.iter().filter(|f| **f).count();
        let (_, close) = dialogs::modal(&ctx, "test-submit", 440.0, |ui| {
            ui.label(bold_text(t("test.submit_title"), 20.0));
            if open == 0 && flagged == 0 {
                ui.add(egui::Label::new(RichText::new(t("test.submit_ready")).color(pal.muted)).wrap());
            }
            if open > 0 {
                ui.add(egui::Label::new(widgets::note(icons::TRIANGLE_ALERT, &tf("test.submit_open", &[&open]), 15.0, pal.repeat)).wrap());
            }
            if flagged > 0 {
                ui.add(egui::Label::new(widgets::note(icons::FLAG, &tf("test.submit_flagged", &[&flagged]), 15.0, pal.repeat)).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::primary(ui, &pal, icons::CHECK, t("test.submit")).clicked() {
                    hand_in = true;
                }
                if (open > 0 || flagged > 0) && widgets::soft(ui, &pal, icons::ARROW_RIGHT, t("test.go_open")).clicked() {
                    to_open = true;
                }
                if widgets::ghost(ui, &pal, "", t("test.keep_going")).clicked() {
                    keep_going = true;
                }
            });
        });
        if close {
            keep_going = true;
        }
    }
    if keep_going {
        t_.submit_confirm = false;
    }
    if to_open {
        t_.submit_confirm = false;
        let total = t_.paper.questions.len();
        let from = t_.index;
        // The next question that is open or flagged, wrapping round to the start.
        if let Some(i) = (1..=total).map(|d| (from + d) % total).find(|&i| !t_.is_answered(i) || t_.flags[i]) {
            t_.index = i;
            t_.unsaved = true;
            t_.focus_text = t_.paper.questions[i].written;
        }
    }
    if stay_leave {
        t_.confirm_leave = false;
    }
    // A running exam is written to disk now and then so that a crash or a closed window can be
    // picked up again.
    if is_exam && t_.unsaved && !really_leave && !discard && !hand_in && (t_.index != before || t_.last_saved.elapsed() > Duration::from_secs(3)) {
        let snapshot = t_.snapshot(t_.deck);
        t_.unsaved = false;
        t_.last_saved = Instant::now();
        app.lib.save_exam(Some(snapshot));
    }
    if really_leave && is_exam {
        let snapshot = t_.snapshot(t_.deck);
        app.lib.save_exam(Some(snapshot));
    }
    if discard {
        app.lib.save_exam(None);
    }
    if hand_in {
        finish(app, &ctx, false);
        return;
    }
    if really_leave || discard {
        app.quiz.phase = Phase::Setup;
    }
    if let Some(name) = play {
        app.play_sound(&name, &ctx);
    }
    if let Some(sfx) = sfx {
        app.effect(sfx);
    }
}

// ---------------------------------------------------------------- review

#[derive(Clone, Copy)]
enum RoundAct {
    Again,
    Next,
    Exit,
}

fn review(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let ctx = ui.ctx().clone();
    let Phase::Review(r) = &mut app.quiz.phase else { return };
    let scale = app.lib.settings.card_text.scale();
    let (mut to_setup, mut retake, mut delete) = (false, false, false);
    let mut round_act: Option<RoundAct> = None;
    let mut overrule: Option<usize> = None;
    // Offered only on the result of the quick test that ended a round of practice.
    let round_info = app
        .round
        .as_ref()
        .filter(|rd| rd.test_id == Some(r.result.id) && rd.deck == r.result.deck)
        .map(|rd| (rd.more, rd.batch.len()));
    let mut play = None;
    let total = r.result.total();
    let correct = r.result.correct();
    let score = r.result.score().unwrap_or(0.0);
    let color = score_color_pal(&pal, score);
    let (ft, bt) = quiz::direction_accuracy(std::slice::from_ref(&r.result));
    widgets::centered_column(ui, 800.0, |ui| {
        ScrollArea::vertical().id_salt(("test-result", r.result.id)).auto_shrink([false, false]).show(ui, |ui| {
            App::flow(rtl, ui, |ui| {
                App::sides(
                    rtl,
                    ui,
                    |ui| {
                        if widgets::icon_button(ui, &pal, if rtl { icons::ARROW_RIGHT } else { icons::ARROW_LEFT }, t("test.to_setup")).clicked() {
                            to_setup = true;
                        }
                        ui.add(egui::Label::new(bold_text(t("test.complete"), if ui.available_width() < 200.0 { 18.0 } else { 24.0 })).truncate());
                    },
                    |_| {},
                );
                if let Some((more, batch)) = round_info {
                    Frame::new().fill(pal.accent_soft).corner_radius(18).inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        App::flow(rtl, ui, |ui| {
                            ui.label(bold_text(t("round.after_title"), 17.0).color(pal.accent_text));
                            ui.add(egui::Label::new(RichText::new(t("round.after_text")).color(pal.text)).wrap());
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if widgets::primary(ui, &pal, icons::ROTATE_CCW, &format!("{} ({batch})", t("round.again"))).clicked() {
                                    round_act = Some(RoundAct::Again);
                                }
                                if more > 0 && widgets::soft(ui, &pal, icons::ARROW_RIGHT, &tf("round.next", &[&more])).clicked() {
                                    round_act = Some(RoundAct::Next);
                                }
                                if widgets::ghost(ui, &pal, icons::X, t("round.exit")).clicked() {
                                    round_act = Some(RoundAct::Exit);
                                }
                            });
                        });
                    });
                    ui.add_space(10.0);
                }
                Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(20).inner_margin(Margin::same(20)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    App::flow(rtl, ui, |ui| {
                        let compact = app.compact;
                        let ring = if compact { 92.0 } else { 120.0 };
                        // Beside the ring when there is room, below it when there isn't.
                        let stacked = ui.available_width() < 380.0;
                        let score_text = |ui: &mut Ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.add(egui::Label::new(bold_text(tf("test.score", &[&correct, &total]), 20.0)).wrap());
                            let message = if score >= 1.0 {
                                t("test.perfect")
                            } else if score >= 0.8 {
                                t("test.good")
                            } else if score >= 0.5 {
                                t("test.ok")
                            } else {
                                t("test.low")
                            };
                            ui.add(egui::Label::new(RichText::new(message).color(pal.muted)).wrap());
                            if let (Some(passed), Some(meta)) = (r.result.passed(), r.result.exam) {
                                ui.add_space(2.0);
                                let (glyph, text, fg, bg) = if passed { (icons::TROPHY, tf("test.passed", &[&meta.pass_percent]), pal.pass, pal.pass_soft) } else { (icons::TARGET, tf("test.not_passed", &[&meta.pass_percent]), pal.repeat, pal.repeat_soft) };
                                widgets::chip_with_icon(ui, glyph, &text, fg, bg);
                                if meta.timed_out {
                                    ui.add(egui::Label::new(widgets::note(icons::HOURGLASS, t("test.timed_out"), 13.0, pal.repeat)).wrap());
                                }
                            }
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                let secs = u64::from(r.result.seconds);
                                widgets::chip_with_icon(ui, icons::CLOCK, &clock(secs), pal.text, pal.raised);
                                if total > 0 && secs > 0 {
                                    widgets::chip(ui, &tf("test.per_question", &[&((secs as f32 / total as f32).round() as u64)]), pal.muted, pal.raised);
                                }
                                widgets::chip(ui, &date(r.result.finished_ms), pal.muted, pal.raised);
                            });
                        };
                        if stacked {
                            ui.vertical_centered(|ui| {
                                widgets::score_ring(ui, ring, score, color, pal.raised, &format!("{}%", percent(score)), if compact { 22.0 } else { 28.0 }, color);
                            });
                            ui.add_space(6.0);
                            App::flow(rtl, ui, score_text);
                        } else {
                            let layout = if rtl { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                            ui.with_layout(layout, |ui| {
                                widgets::score_ring(ui, ring, score, color, pal.raised, &format!("{}%", percent(score)), if compact { 22.0 } else { 28.0 }, color);
                                ui.add_space(14.0);
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    App::flow(rtl, ui, score_text);
                                });
                            });
                        }
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(&r.result.deck_name).color(pal.muted).size(13.0)).wrap());
                        if r.result.skipped() > 0 {
                            ui.label(RichText::new(tf("test.skipped", &[&r.result.skipped()])).color(pal.muted).size(13.0));
                        }
                        ui.add_space(6.0);
                        ui.label(bold_text(t("test.by_direction"), 14.0));
                        for (label, (asked, right)) in [(t("test.term_to_meaning"), ft), (t("test.meaning_to_term"), bt)] {
                            if asked == 0 {
                                continue;
                            }
                            let fraction = right as f32 / asked as f32;
                            ui.add(egui::Label::new(RichText::new(format!("{label}: {right}/{asked}  ({}%)", percent(fraction))).size(13.5)).wrap());
                            widgets::progress_bar(ui, fraction, 8.0, pal.accent, pal.raised);
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::primary(ui, &pal, icons::REFRESH_CW, if r.result.deck == RETENTION_DECK { t("ret.back") } else { t("test.new") }).clicked() {
                        to_setup = true;
                    }
                    if !r.missed.is_empty() && widgets::soft(ui, &pal, icons::TARGET, &tf("test.retake_missed", &[&r.missed.len().min(MAX_QUESTIONS as usize)])).clicked() {
                        retake = true;
                    }
                    let label = if app.quiz.delete_armed == Some(r.result.id) { t("test.delete_again") } else { t("test.delete_result") };
                    if widgets::ghost(ui, &pal, icons::TRASH_2, label).clicked() {
                        if app.quiz.delete_armed == Some(r.result.id) {
                            delete = true;
                        } else {
                            app.quiz.delete_armed = Some(r.result.id);
                        }
                    }
                });

                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold_text(t("test.answer_key"), 20.0));
                    ui.add_space(8.0);
                    let skipped = r.result.skipped() > 0;
                    for (value, label) in [(0u8, t("test.show_all")), (1, t("test.show_wrong")), (2, t("test.show_skipped"))] {
                        if value == 2 && !skipped {
                            continue;
                        }
                        if widgets::choice(ui, &pal, label, r.filter == value).clicked() {
                            r.filter = value;
                        }
                    }
                });
                let Review { rows, cache, filter, .. } = &mut **r;
                for (n, (row, cache)) in rows.iter().zip(cache.iter_mut()).enumerate() {
                    if (*filter == 1 && row.correct) || (*filter == 2 && row.chosen.is_some()) {
                        continue;
                    }
                    let (mark, mark_color) = if row.correct { (icons::CIRCLE_CHECK, pal.pass) } else { (icons::X, pal.repeat) };
                    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(14).inner_margin(Margin::same(12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        App::flow(rtl, ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(bold_text(format!("{}", n + 1), 15.0).color(pal.muted));
                                ui.label(widgets::icon_text(mark, 18.0).color(mark_color));
                            });
                            // Three colours only: the question (accent), the right answer (green)
                            // and the user's wrong pick (orange).
                            let blocks = cache[0].get(&row.prompt).to_vec();
                            answer_frame(ui, pal.accent, pal.accent_soft, "", "", |ui| {
                                face::inline(ui, &mut app.media, &pal, rtl, &blocks, face::scaled(15.5, scale), 120.0, &mut play);
                            });
                            let blocks = cache[1].get(&row.answer).to_vec();
                            answer_frame(ui, pal.pass, pal.pass_soft, icons::CIRCLE_CHECK, if row.correct { t("test.your_answer_ok") } else { t("test.correct_answer") }, |ui| {
                                face::inline(ui, &mut app.media, &pal, rtl, &blocks, face::scaled(15.5, scale), 120.0, &mut play);
                            });
                            if row.correct && row.written && row.chosen.as_deref() != Some(row.answer.as_str()) {
                                if let Some(typed) = &row.chosen {
                                    ui.add(egui::Label::new(RichText::new(format!("{}: {}", t("test.your_answer"), html::plain_text(typed))).color(pal.muted).size(13.0)).wrap());
                                }
                            }
                            if !row.correct {
                                if row.written && row.chosen.is_some() && widgets::ghost(ui, &pal, icons::CHECK, t("test.count_right")).clicked() {
                                    overrule = Some(n);
                                }
                                match &row.chosen {
                                    Some(chosen) => {
                                        let blocks = cache[2].get(chosen).to_vec();
                                        answer_frame(ui, pal.repeat, pal.repeat_soft, icons::X, t("test.your_answer"), |ui| {
                                            face::inline(ui, &mut app.media, &pal, rtl, &blocks, face::scaled(15.5, scale), 120.0, &mut play);
                                        });
                                    }
                                    None => {
                                        ui.label(RichText::new(t("test.not_answered")).color(pal.repeat).size(13.0));
                                    }
                                }
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(20.0);
            });
        });
    });
    if let Some(n) = overrule
        && app.lib.overrule_item(r.result.id, n)
    {
        if let Some(item) = r.result.items.get_mut(n) {
            item.correct = true;
            item.overruled = true;
            r.missed.remove(&item.card);
        }
        if let Some(row) = r.rows.get_mut(n) {
            row.correct = true;
        }
    }
    let (deck, missed, id) = (r.result.deck, r.missed.clone(), r.result.id);
    if let Some(name) = play {
        app.play_sound(&name, &ctx);
    }
    if let Some(act) = round_act
        && let Some(round) = app.round.take()
    {
        app.quiz.delete_armed = None;
        app.quiz.phase = Phase::Setup;
        match act {
            RoundAct::Again => app.practise_again(&round, &missed, &ctx),
            RoundAct::Next => app.next_round(round.deck, round.scope, round.covered, round.number, &ctx),
            RoundAct::Exit => app.screen = super::Screen::Deck(round.deck),
        }
    } else if delete {
        app.lib.delete_test(id);
        app.quiz.delete_armed = None;
        app.quiz.phase = Phase::Setup;
    } else if retake {
        if deck == RETENTION_DECK {
            let ids: HashSet<u64> = missed.iter().copied().take(retention::SURVIVAL_MAX).collect();
            start_retention(app, RunKind::Quick, ids, &ctx);
        } else {
            let size = missed.len().min(MAX_QUESTIONS as usize);
            start(app, deck, size, Some(&missed), &ctx);
        }
    } else if to_setup {
        app.quiz.delete_armed = None;
        app.quiz.phase = Phase::Setup;
        if deck == RETENTION_DECK {
            app.screen = super::Screen::Retention;
        }
    }
}

/// A tinted frame with a small heading, so a right answer and a wrong one are told apart by more
/// than a word.
/// A framed answer-key entry; an empty `heading` leaves the heading out.
fn answer_frame(ui: &mut Ui, edge: Color32, fill: Color32, glyph: &str, heading: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(fill).stroke(Stroke::new(2.0, edge)).corner_radius(12).inner_margin(Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !heading.is_empty() {
            ui.add(egui::Label::new(widgets::note(glyph, heading, 13.0, edge)).wrap());
        }
        add(ui);
    });
}

/// Rough height of one answer choice at `width`, so the page can share its height fairly.
fn choice_height(blocks: &[funki::core::html::Block], width: f32, tight: bool, scale: f32) -> f32 {
    use funki::core::html::Block;
    let size = face::scaled(17.0, scale);
    let content: f32 = blocks
        .iter()
        .map(|b| match b {
            Block::Text(spans) => {
                let chars: usize = spans.iter().map(|s| s.text.chars().count()).sum();
                let per_line = (width / (size * 0.5)).max(8.0);
                (chars as f32 / per_line).ceil().max(1.0) * (size * 1.41)
            }
            Block::Image(_) | Block::Occluded { .. } => 110.0,
            Block::Audio(_) => 40.0,
            Block::Rule => 10.0,
            Block::Reveal { .. } => 40.0,
        })
        .sum();
    if tight { (content + 16.0).max(44.0) } else { (content + 22.0).max(50.0) }
}

fn score_color_pal(pal: &super::theme::Palette, fraction: f32) -> Color32 {
    if fraction >= 0.8 {
        pal.pass
    } else if fraction >= 0.5 {
        pal.accent_text
    } else {
        pal.repeat
    }
}

/// Used by the screenshot hook: answer the test on screen (most right) and finish it.
#[cfg(feature = "dev")]
pub fn dev_finish(app: &mut App, ctx: &egui::Context) {
    if let Phase::Taking(t) = &mut app.quiz.phase {
        let mut rng = Rng::new(5);
        for (i, q) in t.paper.questions.iter().enumerate() {
            t.answers[i] = Some(if rng.below(10) < 8 { q.correct } else { (q.correct + 1) % q.choices.len() });
        }
    }
    finish(app, ctx, false);
}

/// Used by the screenshot hook: jump to a question.
#[cfg(feature = "dev")]
pub fn dev_goto(app: &mut App, index: usize) {
    if let Phase::Taking(t) = &mut app.quiz.phase {
        t.index = index.min(t.answers.len().saturating_sub(1));
    }
}

/// Used by the screenshot hook: starts a test and answers part of it.
#[cfg(feature = "dev")]
pub fn dev_start(app: &mut App, deck: u64, answer_fraction: f32, finish_it: bool, ctx: &egui::Context) {
    app.quiz.size = 20;
    start(app, deck, 20, None, ctx);
    if let Phase::Taking(t) = &mut app.quiz.phase {
        let mut rng = Rng::new(11);
        let n = t.answers.len();
        for i in 0..((n as f32 * answer_fraction) as usize).min(n) {
            let q = &t.paper.questions[i];
            let right = rng.below(10) < 7;
            t.answers[i] = Some(if right { q.correct } else { (q.correct + 1) % q.choices.len() });
        }
        t.index = (n / 3).min(n.saturating_sub(1));
    }
    if finish_it {
        finish(app, ctx, false);
    }
}

/// Used by the screenshot hook: an exam with a clock, some typed answers and flags; optionally
/// with the submit dialog open or already handed in.
#[cfg(feature = "dev")]
pub fn dev_exam(app: &mut App, deck: u64, stage: &str, ctx: &egui::Context) {
    app.quiz.exam = true;
    app.quiz.limit_min = 30;
    app.quiz.pass = 70;
    app.quiz.style = AnswerStyle::Mixed;
    start(app, deck, 20, None, ctx);
    if let Phase::Taking(t) = &mut app.quiz.phase {
        let mut rng = Rng::new(3);
        let n = t.answers.len();
        let upto = if stage == "taking" { n / 2 } else { n };
        for i in 0..upto {
            let q = &t.paper.questions[i];
            if q.written {
                t.typed[i] = if rng.below(10) < 7 { html::plain_text(&q.choices[0]) } else { "nope".to_owned() };
                t.checked[i] = true;
                t.answers[i] = Some(0);
            } else {
                t.answers[i] = Some(if rng.below(10) < 8 { q.correct } else { (q.correct + 1) % q.choices.len() });
            }
        }
        if n > 4 {
            t.flags[2] = true;
            t.flags[n - 2] = true;
        }
        t.index = (n / 2).min(n.saturating_sub(1));
        if stage == "submit" {
            t.submit_confirm = true;
        }
    }
    if stage == "result" {
        finish(app, ctx, false);
    }
}

/// Used by the screenshot hook: a survival run part-way through.
#[cfg(feature = "dev")]
pub fn dev_retention(app: &mut App, ctx: &egui::Context) {
    let cards: HashSet<u64> = app.lib.learned_ids().into_iter().take(30).collect();
    app.quiz.ret_style = AnswerStyle::Mixed;
    start_retention(app, RunKind::Survival, cards, ctx);
    if let Phase::Taking(t) = &mut app.quiz.phase {
        let n = t.answers.len();
        for i in 0..4.min(n) {
            let q = &t.paper.questions[i];
            let hit = i != 2;
            if q.written {
                t.typed[i] = if hit { html::plain_text(&q.choices[0]) } else { "nope".to_owned() };
                t.answers[i] = Some(0);
            } else {
                t.answers[i] = Some(if hit { q.correct } else { (q.correct + 1) % q.choices.len() });
            }
            t.lock(i, hit);
        }
        t.index = 4.min(n.saturating_sub(1));
    }
}
