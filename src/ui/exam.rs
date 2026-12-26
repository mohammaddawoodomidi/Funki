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
use funki::core::model::Settings;
use funki::core::sfx::Sfx;
use funki::core::quiz::{self, CHOICES, Paper, Rng, SIZES, TestResult};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub struct State {
    phase: Phase,
    pub deck: Option<u64>,
    pub size: u32,
    /// Show the right answer straight after each question (saved with the other screen choices).
    pub feedback: bool,
    notice: Option<String>,
    /// Set by the study screen just before it starts the quick test that ends a round.
    pub quick_pending: bool,
    delete_armed: Option<u64>,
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
}

/// One line of the answer key, as HTML so pictures and sounds show up too.
struct Row {
    prompt: String,
    answer: String,
    chosen: Option<String>,
    correct: bool,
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
        Self { phase: Phase::Setup, deck: None, size: SIZES[0], feedback: false, notice: None, quick_pending: false, delete_armed: None, usable: None, counts: None }
    }
}

impl State {
    pub fn from_settings(s: &Settings) -> Self {
        Self { deck: s.test_deck, size: if SIZES.contains(&s.test_size) { s.test_size } else { SIZES[0] }, ..Self::default() }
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
    }

    pub fn save_prefs(&self, prefs: &mut funki::core::model::UiPrefs) {
        prefs.test_feedback = self.feedback;
    }

    pub fn select(&mut self, deck: u64) {
        self.deck = Some(deck);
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
            own: app.lib.tree_ids(deck).into_iter().collect(),
            at: (0, 0),
            seen: HashSet::new(),
            own_ok: 0,
            own_left_out: 0,
            pool_ok: 0,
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

pub fn start(app: &mut App, deck: u64, size: usize, focus: Option<&HashSet<u64>>, ctx: &egui::Context) {
    let Some(name) = app.lib.deck(deck).map(|d| d.name.clone()) else { return };
    let quick = std::mem::take(&mut app.quiz.quick_pending);
    // Ask about this deck (and its sub-decks), but offer wrong answers from the whole top-level
    // deck. The cards are copied and checked once.
    let (pool, own) = app.lib.test_material(deck);
    let (cards, _) = quiz::eligible(pool);
    let excluded = own.len() - cards.iter().filter(|c| own.contains(&c.id)).count();
    let narrowed = (own.len() < cards.len()).then_some(own);
    let focus = focus.or(narrowed.as_ref());
    match quiz::build_paper(&cards, excluded, size, focus, &mut Rng::from_entropy()) {
        Ok(paper) => {
            let n = paper.questions.len();
            app.quiz.notice = None;
            app.quiz.phase = Phase::Taking(Box::new(Taking {
                deck,
                deck_name: name,
                paper,
                answers: vec![None; n],
                index: 0,
                started: Instant::now(),
                prompt: Blocks::default(),
                options: (0..CHOICES).map(|_| Blocks::default()).collect(),
                confirm_leave: false,
                quick,
                feedback: app.quiz.feedback,
            }));
            app.lib.settings.test_deck = Some(deck);
            app.lib.settings.test_size = app.quiz.size;
            app.lib.mark_settings();
            ctx.request_repaint();
        }
        Err(_) => app.quiz.notice = Some(t("test.too_few").to_owned()),
    }
}

fn review_rows_from_paper(paper: &Paper, answers: &[Option<usize>]) -> Vec<Row> {
    paper
        .questions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let picked = answers.get(i).copied().flatten().filter(|&a| a < q.choices.len());
            Row {
                prompt: q.prompt.clone(),
                answer: q.choices[q.correct].clone(),
                chosen: picked.map(|a| q.choices[a].clone()),
                correct: picked == Some(q.correct),
            }
        })
        .collect()
}

fn review_from(result: TestResult, rows: Vec<Row>) -> Review {
    let missed = result.items.iter().filter(|i| !i.correct).map(|i| i.card).collect();
    let cache = rows.iter().map(|_| Default::default()).collect();
    Review { result, rows, cache, filter: 0, missed }
}

fn finish(app: &mut App, ctx: &egui::Context) {
    let Phase::Taking(t) = std::mem::replace(&mut app.quiz.phase, Phase::Setup) else { return };
    let seconds = t.started.elapsed().as_secs().min(u64::from(u32::MAX)) as u32;
    let now = chrono::Local::now().timestamp_millis();
    let result = quiz::grade(&t.paper, &t.answers, t.deck, &t.deck_name, 0, now, seconds);
    let rows = review_rows_from_paper(&t.paper, &t.answers);
    let id = app.lib.record_test(result.clone());
    app.lib.add_deck_seconds(t.deck, u64::from(seconds));
    let mut result = result;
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
        Phase::Setup => setup(app, ui),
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

fn setup(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let counts = deck_counts(app);
    if app.quiz.deck.is_none_or(|d| !counts.iter().any(|c| c.id == d)) {
        app.quiz.deck = counts.iter().find(|c| c.cards >= 2).or(counts.first()).map(|c| c.id);
    }
    let mut start_with: Option<usize> = None;
    let mut open: Option<u64> = None;
    let mut reset = false;
    let max_w = if ui.available_width() >= 900.0 { 1040.0 } else { 760.0 };
    widgets::centered_column(ui, max_w, |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            App::flow(app.rtl, ui, |ui| {
                ui.label(bold_text(t("test.title"), 28.0));
                ui.add(egui::Label::new(RichText::new(t("test.subtitle")).color(pal.muted)).wrap());
                if !app.lib.tests.is_empty() {
                    ui.add_space(2.0);
                    ui.label(RichText::new(tf("test.pace", &[&(pace(app).round() as u64)])).color(pal.muted).size(13.0));
                }
                ui.add_space(10.0);
                if counts.is_empty() {
                    ui.label(RichText::new(t("test.no_decks")).color(pal.muted));
                    return;
                }
                let wide = ui.available_width() >= 820.0;
                if wide {
                    // Side by side: set up a test on the left, progress and history on the right.
                    ui.columns(2, |cols| {
                        setup_card(app, &mut cols[0], &counts, &mut start_with);
                        progress_card(app, &mut cols[1], &mut reset, 0.0);
                        recent_list(app, &mut cols[1], &mut open);
                    });
                } else {
                    setup_card(app, ui, &counts, &mut start_with);
                    progress_card(app, ui, &mut reset, 14.0);
                    recent_list(app, ui, &mut open);
                }
            });
        });
    });
    if let Some(n) = start_with
        && let Some(deck) = app.quiz.deck
    {
        start(app, deck, n, None, &ctx);
    }
    if let Some(id) = open
        && let Some(result) = app.lib.tests.iter().find(|r| r.id == id).cloned()
    {
        let rows = result
            .items
            .iter()
            .map(|i| Row {
                prompt: html::escape(&i.prompt),
                answer: html::escape(&i.answer),
                chosen: i.chosen.as_deref().map(html::escape),
                correct: i.correct,
            })
            .collect();
        app.quiz.phase = Phase::Review(Box::new(review_from(result, rows)));
    }
    if reset {
        app.dialog = Some(super::dialogs::Dialog::ResetTests);
    }
}

fn setup_card(app: &mut App, ui: &mut Ui, counts: &[DeckCount], start_with: &mut Option<usize>) {
    let counted = usable(app, app.quiz.deck.unwrap_or(0), &ui.ctx().clone());
    let pal = app.pal;
                Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(18).inner_margin(Margin::same(18)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    App::flow(app.rtl, ui, |ui| {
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
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 74.0), layout, |ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for size in SIZES {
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
                        let (n, excluded, pool) = counted.unwrap_or((0, 0, 0));
                        let ready = counted.is_some() && n >= 1 && pool >= 2;
                        let wanted = app.quiz.size as usize;
                        ui.add_space(4.0);
                        if counted.is_none() {
                            ui.add(egui::Label::new(widgets::note(icons::CLOCK, t("test.counting"), 13.5, pal.muted)).wrap());
                        } else if !ready {
                            ui.add(egui::Label::new(widgets::note(icons::TRIANGLE_ALERT, t("test.too_few"), 14.0, pal.repeat)).wrap());
                        } else if n < wanted {
                            ui.add(egui::Label::new(widgets::note(icons::INFO, &tf("test.shortfall", &[&n, &n]), 13.5, pal.muted)).wrap());
                        }
                        if counted.is_some() && excluded > 0 {
                            ui.add(egui::Label::new(widgets::note(icons::INFO, &tf("test.excluded", &[&excluded]), 13.5, pal.muted)).wrap());
                        }
                        if let Some(notice) = &app.quiz.notice {
                            ui.add(egui::Label::new(RichText::new(notice).color(pal.repeat)).wrap());
                        }
                        ui.add_space(6.0);
                        widgets::check(ui, &mut app.quiz.feedback, t("test.feedback"));
                        ui.add(egui::Label::new(RichText::new(t("test.feedback_hint")).color(pal.muted).size(12.5)).wrap());
                        ui.add_space(6.0);
                        ui.add_enabled_ui(ready, |ui| {
                            if widgets::primary(ui, &pal, icons::PLAY, t("test.start")).clicked() {
                                *start_with = Some(wanted);
                            }
                        });
                    });
                });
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
                        let line = format!("{} · {}/{} · {}", date(r.finished_ms), r.correct(), r.total(), clock(u64::from(r.seconds)));
                        ui.add(egui::Label::new(RichText::new(line).color(pal.muted).size(12.5)).truncate().selectable(false));
                    });
                    ui.add_space(8.0);
                }
}

// ---------------------------------------------------------------- taking

fn take(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let rtl = app.rtl;
    let compact = app.compact;
    let Phase::Taking(t_) = &mut app.quiz.phase else { return };
    let scale = app.lib.settings.card_text.scale();
    let total = t_.paper.questions.len();
    // Keys: 1-4 choose; arrows, Enter or Tab move on; Backspace goes back.
    let modal_open = t_.confirm_leave;
    let nav = app.nav;
    let mut go: Option<isize> = None;
    let mut sfx: Option<Sfx> = None;
    let choose = |t_: &mut Taking, n: usize, sfx: &mut Option<Sfx>| {
        let q = &t_.paper.questions[t_.index];
        if n >= q.choices.len() || (t_.feedback && t_.answers[t_.index].is_some()) {
            return;
        }
        if t_.feedback {
            *sfx = Some(if n == q.correct { Sfx::Correct } else { Sfx::Wrong });
        }
        t_.answers[t_.index] = Some(n);
    };
    if !modal_open && app.dialog.is_none() {
        let mut picked: Option<usize> = None;
        // Holding a key must not answer or skip question after question.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { repeat: true, .. })));
        ctx.input(|i| {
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
            if i.key_pressed(Key::Escape) {
                t_.confirm_leave = true;
            }
        });
        if let Some(n) = picked {
            choose(t_, n, &mut sfx);
        }
        if nav.back {
            go = Some(-1);
        }
        match nav.tab {
            Some(false) => go = Some(1),
            Some(true) => go = Some(-1),
            None => {}
        }
    }
    let (mut back_click, mut next_click) = (false, false);
    let mut leave_clicked = false;
    let mut finish_now = false;
    let mut play: Option<String> = None;
    let elapsed = t_.started.elapsed().as_secs();
    ctx.request_repaint_after(std::time::Duration::from_millis(500));

    widgets::centered_column(ui, 760.0, |ui| {
        let narrow = ui.available_width() < 460.0;
        let tiny = ui.available_width() < 330.0;
        let answered = t_.answers.iter().filter(|a| a.is_some()).count();
        // In a short window the spare lines go, so the question and answers fit without scrolling.
        let tight = ui.available_height() < 600.0;
        // Header, progress and the footer buttons stay in view; the rest scrolls, so a short or
        // narrow window can still reach every part of the question.
        App::flow(rtl, ui, |ui| {
            // The leave button sits in the top-right corner; the clock and deck name take the left.
            let start = |ui: &mut Ui| {
                // The clock is the main thing here: how long the test is taking.
                Frame::new().fill(pal.raised).corner_radius(14).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
                    ui.add(egui::Label::new(widgets::icon_label(icons::CLOCK, &clock(elapsed), if tiny { 16.0 } else { 20.0 }, pal.text)).wrap_mode(egui::TextWrapMode::Extend));
                });
                if !narrow {
                    ui.add(egui::Label::new(bold_text(&t_.deck_name, 18.0)).truncate());
                }
            };
            let end = |ui: &mut Ui| {
                if widgets::icon_button(ui, &pal, icons::X, t("test.leave")).clicked() {
                    leave_clicked = true;
                }
            };
            App::sides(rtl, ui, start, end);
            widgets::progress_bar(ui, answered as f32 / total as f32, 8.0, pal.accent, pal.raised);
            ui.add_space(if tight { 0.0 } else { 4.0 });
            let info = |ui: &mut Ui| {
                ui.add(egui::Label::new(RichText::new(tf("test.question_of", &[&(t_.index + 1), &total])).color(pal.accent_text).size(13.0)).wrap_mode(egui::TextWrapMode::Extend));
                if narrow {
                    ui.add(egui::Label::new(RichText::new(format!("· {}", t_.deck_name)).color(pal.muted).size(13.0)).truncate());
                }
            };
            let unanswered = |ui: &mut Ui| {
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
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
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
                                let done = t_.answers[i].is_some();
                                let q_i = &t_.paper.questions[i];
                                let fill = match t_.answers[i] {
                                    Some(a) if t_.feedback => if a == q_i.correct { pal.pass } else { pal.repeat },
                                    Some(_) => pal.accent,
                                    None => pal.raised,
                                };
                                let radius = if total <= 30 { 13 } else { 3 };
                                ui.painter().rect_filled(rect, radius, fill);
                                if current {
                                    ui.painter().rect_stroke(rect.expand(2.0), radius + 2, Stroke::new(2.0, pal.accent_text), egui::StrokeKind::Outside);
                                }
                                if total <= 30 {
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, (i + 1).to_string(), egui::FontId::proportional(12.0), if done { if t_.feedback { pal.bg } else { pal.on_accent } } else { pal.muted });
                                }
                                let tip = tf("test.question_of", &[&(i + 1), &total]);
                                if r.on_hover_text(tip).clicked() {
                                    t_.index = i;
                                }
                            }
                        });
                        ui.add_space(6.0);

                        let q = t_.paper.questions[t_.index].clone();
                        let blocks = t_.prompt.get(&q.prompt).to_vec();
                        let width = ui.available_width();
                        // Share the height: the answers get what they need, the question gets the rest
                        // (up to what its content wants), and only then does the page scroll.
                        let choice_w = (width - 28.0 - 34.0 - 8.0).max(120.0);
                        let isp = ui.spacing().item_spacing.y;
                        let choices_h: f32 = q.choices.iter().enumerate().map(|(n, c)| choice_height(t_.options[n].get(c), choice_w, tight, scale) + if tight { 3.0 } else { 6.0 } + isp + 2.0).sum();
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

                        let locked = t_.feedback && t_.answers[t_.index].is_some();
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
                            let hit = t_.answers[t_.index] == Some(q.correct);
                            let (glyph, text, color) = if hit { (icons::CIRCLE_CHECK, t("test.right"), pal.pass) } else { (icons::INFO, t("test.wrong_now"), pal.repeat) };
                            ui.add(egui::Label::new(widgets::note(glyph, text, 14.5, color)).wrap());
                        } else if !compact && spare > 150.0 {
                            ui.add(egui::Label::new(RichText::new(t("test.keys")).color(pal.muted).size(12.5)).wrap());
                        }
                    });
                });
            });

            ui.add_space(6.0);
            App::sides(
                rtl,
                ui,
                |ui| {
                    ui.add_enabled_ui(t_.index > 0, |ui| {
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
                    if t_.index + 1 < total {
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

    if back_click {
        go = Some(-1);
    }
    if next_click {
        go = Some(1);
    }
    if let Some(step) = go {
        let next = t_.index.saturating_add_signed(step).min(total - 1);
        if step > 0 && t_.index + 1 == total {
            finish_now = true;
        } else {
            t_.index = next;
        }
    }
    if leave_clicked {
        t_.confirm_leave = true;
    }
    let answered = t_.answers.iter().filter(|a| a.is_some()).count();
    if finish_now {
        if answered < total {
            // Not allowed yet: take the learner to the first question still open.
            if let Some(first) = t_.answers.iter().position(|a| a.is_none()) {
                t_.index = first;
            }
        } else {
            finish(app, &ctx);
            return;
        }
    }
    let (mut stay_leave, mut really_leave) = (false, false);
    if t_.confirm_leave {
        let (_, close) = dialogs::modal(&ctx, "test-leave", 420.0, |ui| {
            ui.label(bold_text(t("test.leave"), 20.0));
            ui.add(egui::Label::new(RichText::new(t("test.leave_confirm")).color(pal.muted)).wrap());
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::danger(ui, &pal, icons::X, t("test.leave")).clicked() {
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
    if stay_leave {
        t_.confirm_leave = false;
    }
    if really_leave {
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
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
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
                    if widgets::primary(ui, &pal, icons::REFRESH_CW, t("test.new")).clicked() {
                        to_setup = true;
                    }
                    if !r.missed.is_empty() && widgets::soft(ui, &pal, icons::TARGET, &tf("test.retake_missed", &[&r.missed.len().min(100)])).clicked() {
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
                            if !row.correct {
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
        let size = missed.len().min(100);
        start(app, deck, size, Some(&missed), &ctx);
    } else if to_setup {
        app.quiz.delete_armed = None;
        app.quiz.phase = Phase::Setup;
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
    finish(app, ctx);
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
        finish(app, ctx);
    }
}
