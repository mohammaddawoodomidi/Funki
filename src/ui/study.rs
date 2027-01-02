// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Focus mode: nothing on screen except the card, two answers and a gem jar.
//!
//! Clicking the card swaps between the term and the meaning; they are never
//! shown together.

use super::content::{self, Render};
use super::i18n::{t, tf};
use super::widgets::{self, JarAnim, bold_text};
use super::{App, icons, theme};
use eframe::egui::{
    self, Align, Align2, CentralPanel, CornerRadius, FontId, Frame, Key, Layout, Margin, Modifiers, Rect,
    RichText, ScrollArea, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, Vec2, vec2,
};
use funki::core::html::{self, Block};
use funki::core::library::StudyScope;
use std::collections::HashSet;
use funki::core::session::Session;
use funki::core::stats::{self, GEMS_PER_LEVEL};

const FADE: f64 = 0.14;
const DROP: f64 = 0.55;
const BURST: f64 = 1.5;
const PLUS: f64 = 0.9;

pub struct Study {
    pub deck: u64,
    name: String,
    scope: StudyScope,
    session: Session,
    flipped: bool,
    face_since: f64,
    /// When the current card first appeared, and whether it has been turned over since.
    card_since: f64,
    revealed: bool,
    /// Parsed blocks of the face on screen: (card, flipped, library revision, blocks).
    blocks: Option<(u64, bool, u64, Vec<Block>)>,
    dims: Option<Dims>,
    earned: u32,
    repeats: u32,
    drop_at: Option<f64>,
    burst_at: Option<f64>,
    plus_at: Option<f64>,
    last_input: f64,
    seconds: f32,
    autoplay_pending: bool,
    /// Every card practised in this run of rounds; the next round skips them.
    covered: Vec<u64>,
    round_no: u32,
    /// New cards left after this round (worked out once when the round ends).
    more: Option<usize>,
}

/// A finished round of practice whose quick test is under way, so the learner can
/// go back to the same cards or move on to new ones afterwards.
pub struct Round {
    pub deck: u64,
    pub scope: StudyScope,
    pub batch: Vec<u64>,
    pub covered: Vec<u64>,
    pub number: u32,
    /// The quick test taken for this round, once it is finished.
    pub test_id: Option<u64>,
    /// New cards left after this round.
    pub more: usize,
}

/// How much room the current card's two faces want, so the card can be sized to them.
struct Dims {
    /// The card, the content revision and the text-size setting the estimates belong to.
    key: (u64, u64, u32),
    /// Characters on the wordier face.
    chars: usize,
    media: bool,
    /// Estimated content height per face (front, back), replaced by the measured one once seen.
    content: [f32; 2],
}

fn study_font(chars: usize, compact: bool, scale: f32) -> f32 {
    let size = match chars {
        0..=30 => 38.0,
        31..=90 => 29.0,
        91..=260 => 23.0,
        _ => 19.0,
    };
    super::face::scaled(if compact { size * 0.88 } else { size }, scale)
}

fn face_chars(blocks: &[Block]) -> usize {
    blocks.iter().map(Block::text_chars).sum()
}

/// Rough height of a face's content at a given text width; measured heights replace it after the first draw.
fn estimate_height(blocks: &[Block], width: f32, compact: bool, scale: f32) -> f32 {
    let size = study_font(face_chars(blocks), compact, scale);
    let per_line = (width / (size * 0.52)).max(8.0);
    blocks
        .iter()
        .map(|b| match b {
            Block::Text(spans) => {
                let chars: usize = spans.iter().map(|s| s.text.chars().count()).sum();
                (chars as f32 / per_line).ceil().max(1.0) * size * 1.45 + 10.0
            }
            Block::Image(_) => 240.0,
            Block::Occluded { reveal, .. } => if *reveal { 290.0 } else { 240.0 },
            Block::Audio(_) => 46.0,
            Block::Rule => 14.0,
            Block::Reveal { .. } => 52.0,
        })
        .sum()
}

/// Card width and height for the card on screen: small for a word, larger for a paragraph,
/// never tight, never more than the window allows.
fn card_size(st: &mut Study, lib: &funki::core::library::Library, avail: Vec2, compact: bool) -> Vec2 {
    let Some(card) = st.session.current() else { return avail };
    let scale = lib.settings.card_text.scale();
    let key = (card, lib.content_revision, scale.to_bits());
    if st.dims.as_ref().map(|d| d.key) != Some(key) {
        let hide = lib.settings.hide_front_echo;
        let (front, back) = lib.find_card(card).map(|(_, c)| (html::to_blocks(&c.front), html::to_blocks(c.shown_back(hide)))).unwrap_or_default();
        let wide = (avail.x.min(780.0) - 56.0).max(200.0);
        st.dims = Some(Dims {
            key,
            chars: face_chars(&front).max(face_chars(&back)),
            media: front.iter().chain(&back).any(|b| matches!(b, Block::Image(_) | Block::Occluded { .. })),
            content: [estimate_height(&front, wide, compact, scale), estimate_height(&back, wide, compact, scale)],
        });
    }
    let Some(d) = &st.dims else { return avail };
    let width = if compact || d.media {
        avail.x.min(780.0)
    } else {
        let wanted: f32 = match d.chars {
            0..=24 => 500.0,
            25..=70 => 580.0,
            71..=160 => 680.0,
            _ => 780.0,
        };
        // Larger text gets a little more width, smaller text a little less.
        (wanted * (1.0 + (scale - 1.0) * 0.5)).min(780.0).min(avail.x)
    };
    // Both faces count, so the card keeps its size when it is flipped.
    let content = d.content[0].max(d.content[1]);
    let min_h = if compact { 200.0 } else { 250.0 };
    let air = if compact { 110.0 } else { 150.0 };
    vec2(width, (content + air).clamp(min_h, avail.y.max(min_h)))
}

#[derive(Clone, Copy, PartialEq)]
enum Cmd {
    Flip,
    Pass,
    Repeat,
    Undo,
    Edit,
    QuickTest,
    Next,
    Exit,
}

impl App {
    /// Start practising a deck. Asks for a goal (cards per round) the first time.
    pub fn start_study(&mut self, deck: u64, scope: StudyScope, resume: bool, ctx: &egui::Context) {
        // A saved round is continued only if it still makes sense: a plain round always does, a
        // scheduled one only under the method it was started with.
        let algo = self.lib.settings.algorithm;
        let saved = resume
            .then(|| self.lib.progress.sessions.get(&deck).cloned())
            .flatten()
            .filter(|s| !s.is_finished() && (!s.is_scheduled() || (algo.is_scheduled() && s.algorithm() == algo)));
        // What a continued round is called follows the round itself.
        let scope = match &saved {
            Some(s) if s.is_scheduled() => StudyScope::Due,
            Some(_) if scope == StudyScope::Due => StudyScope::All,
            _ => scope,
        };
        if saved.is_none() && self.lib.settings.study_goal.is_none() && self.lib.study_candidates(deck, scope).len() > 10 {
            self.dialog = Some(super::Dialog::StudyGoal { deck, scope });
            return;
        }
        let goal = self.lib.settings.study_goal.unwrap_or(0) as usize;
        let session = saved.unwrap_or_else(|| self.lib.start_round(deck, scope, self.lib.settings.shuffle, goal, &HashSet::new()));
        self.begin(deck, scope, session, Vec::new(), 1, ctx);
    }

    /// Practise the cards of a finished round once more (missed ones first).
    pub fn practise_again(&mut self, round: &Round, missed: &HashSet<u64>, ctx: &egui::Context) {
        let exists: HashSet<u64> = self.lib.tree_cards(round.deck).map(|(_, c)| c.id).collect();
        let mut ids: Vec<u64> = round.batch.iter().copied().filter(|c| exists.contains(c)).collect();
        ids.sort_by_key(|c| !missed.contains(c));
        if ids.is_empty() {
            self.say(t("study.nothing"), ctx);
            return;
        }
        let session = Session::new(ids);
        self.begin(round.deck, round.scope, session, round.covered.clone(), round.number, ctx);
    }

    /// The next round of new cards, skipping everything practised so far.
    pub fn next_round(&mut self, deck: u64, scope: StudyScope, covered: Vec<u64>, number: u32, ctx: &egui::Context) {
        let goal = self.lib.settings.study_goal.unwrap_or(0) as usize;
        let exclude: HashSet<u64> = covered.iter().copied().collect();
        let session = self.lib.start_round(deck, scope, self.lib.settings.shuffle, goal, &exclude);
        if session.is_finished() {
            self.say(t(if scope == StudyScope::Due { "study.nothing_due" } else { "study.nothing" }), ctx);
            return;
        }
        self.begin(deck, scope, session, covered, number + 1, ctx);
    }

    fn begin(&mut self, deck: u64, scope: StudyScope, session: Session, mut covered: Vec<u64>, round_no: u32, ctx: &egui::Context) {
        let Some(name) = self.lib.deck(deck).map(|d| d.short_name().to_owned()) else { return };
        if session.is_finished() {
            self.say(t(if scope == StudyScope::Due { "study.nothing_due" } else { "study.nothing" }), ctx);
            return;
        }
        let known: HashSet<u64> = covered.iter().copied().collect();
        covered.extend(session.initial().iter().copied().filter(|c| !known.contains(c)));
        self.audio.stop();
        let now = ctx.input(|i| i.time);
        self.study = Some(Study {
            deck,
            name,
            scope,
            session,
            flipped: false,
            face_since: now,
            card_since: now,
            revealed: false,
            blocks: None,
            dims: None,
            earned: 0,
            repeats: 0,
            drop_at: None,
            burst_at: None,
            plus_at: None,
            last_input: now,
            seconds: 0.0,
            autoplay_pending: true,
            covered,
            round_no,
            more: None,
        });
    }
}

/// Used by the screenshot hook: pass every card of the round, then optionally take the quick test.
#[cfg(feature = "dev")]
pub fn dev_round(app: &mut App, take_test: bool, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    while app.study.as_ref().is_some_and(|s| !s.session.is_finished()) {
        answer_silently(app, true, now);
    }
    if take_test {
        quick_test(app, ctx);
    }
}

/// Used by the screenshot hook in `dev.rs`.
#[cfg(feature = "dev")]
pub fn dev_edit(app: &mut App) {
    edit_current(app);
}

impl Study {
    /// Used by the screenshot hook in `dev.rs`: jump to the card at `index` of the session.
    #[cfg(feature = "dev")]
    pub fn dev_skip(&mut self, index: usize) {
        self.session.dev_skip(index);
    }

    /// Used by the screenshot hook in `dev.rs`.
    #[cfg(feature = "dev")]
    pub fn dev_flip(&mut self) {
        self.flipped = true;
        self.revealed = true;
    }
}

/// Leave focus mode, keeping an unfinished session so it can be continued.
pub fn leave(app: &mut App, _ctx: &egui::Context) {
    let Some(st) = app.study.take() else { return };
    app.audio.stop();
    let mut st = st;
    flush_time(&mut app.lib, &mut st);
    app.lib.keep_session(st.deck, &st.session);
    app.home.rows_revision = u64::MAX;
    app.save_now();
}

fn read_keys(ctx: &egui::Context, rtl: bool, tab: bool) -> Option<Cmd> {
    let mut found = None;
    ctx.input_mut(|i| {
        // Holding a key must not pass or undo card after card.
        i.events.retain(|e| !matches!(e, egui::Event::Key { repeat: true, .. }));
        let mut key = |k: Key, cmd: Cmd| {
            if found.is_none() && i.consume_key(Modifiers::NONE, k) {
                found = Some(cmd);
            }
        };
        key(Key::Space, Cmd::Flip);
        key(Key::Enter, Cmd::Flip);
        key(Key::ArrowUp, Cmd::Flip);
        key(Key::ArrowDown, Cmd::Flip);
        key(Key::Num1, Cmd::Repeat);
        key(Key::R, Cmd::Repeat);
        key(Key::Num2, Cmd::Pass);
        key(Key::P, Cmd::Pass);
        key(if rtl { Key::ArrowRight } else { Key::ArrowLeft }, Cmd::Repeat);
        key(if rtl { Key::ArrowLeft } else { Key::ArrowRight }, Cmd::Pass);
        key(Key::E, Cmd::Edit);
        key(Key::Z, Cmd::Undo);
        key(Key::Backspace, Cmd::Undo);
        key(Key::Escape, Cmd::Exit);
        if found.is_none() && tab {
            found = Some(Cmd::Flip);
        }
        if found.is_none() && i.consume_key(Modifiers::COMMAND, Key::Z) {
            found = Some(Cmd::Undo);
        }
    });
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F11)) {
        let on = !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }
    found
}

/// Move whole seconds of practice into the daily record and the deck's time keeper.
fn flush_time(lib: &mut funki::core::library::Library, st: &mut Study) {
    let whole = st.seconds.floor();
    if whole >= 1.0 {
        lib.add_study_seconds(stats::today(), whole as u32);
        lib.add_deck_seconds(st.deck, whole as u64);
        st.seconds -= whole;
    }
}

fn answer(app: &mut App, pass: bool, now: f64) {
    if let Some(sfx) = answer_silently(app, pass, now) {
        app.effect(sfx);
    }
}

/// Records one answer and returns the sound effect that belongs to it.
fn answer_silently(app: &mut App, pass: bool, now: f64) -> Option<funki::core::sfx::Sfx> {
    let App { lib, study, dialog, .. } = app;
    let st = study.as_mut()?;
    let before = lib.deck_gems(st.deck);
    let card = st.session.current();
    let dwell_ms = ((now - st.card_since) * 1000.0) as i64;
    let revealed = st.revealed;
    let was_repeating = st.session.current().is_some_and(|c| st.session.is_repeating(c));
    let deck_was_done = pass && deck_complete(lib, st.deck);
    // Count the time up to this answer first, so a deck's "completed after" includes it.
    flush_time(lib, st);
    lib.answer(&mut st.session, pass, stats::today(), funki::core::library::Evidence { dwell_ms, revealed });
    let mut new_label = None;
    if pass {
        lib.note_completion(st.deck);
        if let Some(card) = card
            && let funki::core::milestones::Credit::Counted { label: Some(label) } = lib.credit_learning(card, dwell_ms, revealed, stats::today())
        {
            new_label = Some(label);
        }
    }
    st.flipped = false;
    st.revealed = false;
    st.face_since = now;
    st.card_since = now;
    st.autoplay_pending = true;
    if let Some(label) = new_label {
        *dialog = Some(super::Dialog::LabelEarned(label));
    }
    let mut level_up = false;
    if pass {
        st.earned += 1;
        st.drop_at = Some(now);
        st.plus_at = Some(now);
        let after = lib.deck_gems(st.deck);
        if after > before && after % GEMS_PER_LEVEL == 0 {
            st.burst_at = Some(now);
            level_up = true;
        }
    } else {
        st.repeats += 1;
    }
    // Finishing a deck sounds once, when the last card is learned, not on every later pass.
    let deck_done = pass && !deck_was_done && deck_complete(lib, st.deck);
    if new_label.is_some() {
        return Some(funki::core::sfx::Sfx::DeckDone);
    }
    Some(funki::core::sfx::Sfx::for_answer(
        pass,
        was_repeating,
        st.session.passed(),
        level_up,
        st.session.is_finished(),
        deck_done,
    ))
}

fn deck_complete(lib: &funki::core::library::Library, deck: u64) -> bool {
    let stats = lib.deck_stats(deck);
    stats.cards > 0 && stats.passed >= stats.cards
}

fn undo(app: &mut App, now: f64) {
    let App { lib, study, .. } = app;
    let Some(st) = study else { return };
    let before = lib.deck_gems(st.deck);
    if lib.undo_answer(&mut st.session, stats::today()) {
        lib.note_completion(st.deck);
        if lib.deck_gems(st.deck) < before {
            st.earned = st.earned.saturating_sub(1);
        } else {
            st.repeats = st.repeats.saturating_sub(1);
        }
        st.flipped = false;
        st.revealed = false;
        st.face_since = now;
        st.card_since = now;
        st.drop_at = None;
        st.burst_at = None;
        st.plus_at = None;
        st.autoplay_pending = true;
    }
}

fn progress_of(a: Option<f64>, now: f64, length: f64, reduce: bool) -> Option<f32> {
    let t = (now - a?) / length;
    (0.0..1.0).contains(&t).then_some(if reduce { 0.999 } else { t as f32 })
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let pal = app.pal;
    let reduce = app.lib.settings.reduce_motion;
    let finished = app.study.as_ref().is_none_or(|s| s.session.is_finished());

    // Time spent: only while the person is active.
    if let Some(st) = &mut app.study {
        if ctx.input(|i| i.pointer.is_moving() || !i.events.is_empty()) {
            st.last_input = now;
        }
        if now - st.last_input < 30.0 && app.dialog.is_none() {
            st.seconds += ctx.input(|i| i.stable_dt).min(0.25);
        }
        if st.seconds >= 10.0 {
            flush_time(&mut app.lib, st);
        }
    }

    // While a dialog (the card editor) is open, keys belong to it.
    let mut command = if app.dialog.is_some() { None } else { read_keys(&ctx, app.rtl, app.nav.tab.is_some()) };
    // Measured on the whole window, before the margins that depend on the answer: measuring
    // the width inside the margins let the two flip each other back and forth on every frame.
    app.measure(ui.available_width());
    let margin = if app.compact { 12 } else { 24 };
    CentralPanel::default()
        .frame(Frame::new().fill(pal.bg).inner_margin(Margin { left: margin, right: margin, top: 12, bottom: 14 }))
        .show(ui, |ui| {
            if finished {
                if let Some(c) = finished_view(app, ui) {
                    command = Some(c);
                }
            } else if let Some(c) = card_view(app, ui, now, reduce) {
                command = Some(c);
            }
        });

    match command {
        Some(Cmd::Exit) => leave(app, &ctx),
        Some(Cmd::Flip) if !finished => flip(app, now),
        Some(Cmd::Pass) if !finished => answer(app, true, now),
        Some(Cmd::Repeat) if !finished => answer(app, false, now),
        Some(Cmd::Undo) => undo(app, now),
        Some(Cmd::QuickTest) if finished => quick_test(app, &ctx),
        Some(Cmd::Next) if finished => next_round(app, &ctx),
        Some(Cmd::Edit) if !finished && app.dialog.is_none() => edit_current(app),
        _ => {}
    }

    let animating = app.study.as_ref().is_some_and(|s| {
        [(s.drop_at, DROP), (s.burst_at, BURST), (s.plus_at, PLUS), (Some(s.face_since), FADE)]
            .iter()
            .any(|&(a, len)| a.is_some_and(|a| now - a < len))
    });
    if animating {
        ctx.request_repaint();
    }
}

/// After a round: test the cards just practised. The study screen is left only
/// once the paper exists, so a deck too small for a test does not cost the learner their place.
fn quick_test(app: &mut App, ctx: &egui::Context) {
    let Some(st) = app.study.as_ref() else { return };
    let (deck, scope, number) = (st.deck, st.scope, st.round_no);
    let batch = st.session.initial().to_vec();
    let covered = st.covered.clone();
    let focus: HashSet<u64> = batch.iter().copied().collect();
    let size = batch.len().min(funki::core::quiz::SIZES[2] as usize);
    app.quiz.quick_pending = true;
    super::exam::start(app, deck, size, Some(&focus), ctx);
    if app.quiz.focused() {
        leave(app, ctx);
        let more = app.lib.start_round(deck, scope, false, 0, &covered.iter().copied().collect()).total().min(app.lib.settings.study_goal.filter(|g| *g > 0).map_or(usize::MAX, |g| g as usize));
        app.round = Some(Round { deck, scope, batch, covered, number, test_id: None, more });
        app.screen = super::Screen::Retention;
    } else if let Some(msg) = app.quiz.take_notice() {
        app.say_error(&msg, ctx);
    }
}

fn next_round(app: &mut App, ctx: &egui::Context) {
    let Some(st) = app.study.as_ref() else { return };
    let (deck, scope, covered, number) = (st.deck, st.scope, st.covered.clone(), st.round_no);
    leave(app, ctx);
    app.next_round(deck, scope, covered, number, ctx);
}

/// Open the card editor on the card being practised, so a note can be added to either side.
fn edit_current(app: &mut App) {
    let Some(card) = app.study.as_ref().and_then(|s| s.session.current()) else { return };
    let Some((deck, card)) = app.lib.find_card(card).map(|(d, c)| (d.id, c.clone())) else { return };
    app.dialog = Some(super::Dialog::EditCard(Box::new(super::dialogs::CardEditor::edit(deck, &card))));
}

fn flip(app: &mut App, now: f64) {
    if let Some(st) = &mut app.study {
        st.flipped = !st.flipped;
        st.revealed = true;
        st.face_since = now;
        st.autoplay_pending = true;
    }
}

fn gem_widget(app: &App, ui: &mut Ui, st: &Study, now: f64, size: Vec2) {
    let reduce = app.lib.settings.reduce_motion;
    let gems = app.lib.deck_gems(st.deck);
    let (level, in_jar, _) = stats::jar(gems);
    let burst = progress_of(st.burst_at, now, BURST, reduce);
    let (count, tier) = if burst.is_some() && level > 0 { (GEMS_PER_LEVEL, level - 1) } else { (in_jar, level) };
    let anim = JarAnim { fall: progress_of(st.drop_at, now, DROP, reduce), burst };
    widgets::paint_jar(ui, &app.pal, size, count, tier, &anim);
}

fn card_view(app: &mut App, ui: &mut Ui, now: f64, reduce: bool) -> Option<Cmd> {
    let pal = app.pal;
    let rtl = app.rtl;
    let compact = app.compact;
    let mut command = None;
    let mut play: Option<String> = None;
    let mut autoplay: Vec<String> = Vec::new();

    // ----- top bar -----
    {
        let Some(st) = app.study.as_ref() else { return None };
        let jar_size = if compact { vec2(44.0, 54.0) } else { vec2(56.0, 68.0) };
        let gems = app.lib.deck_gems(st.deck);
        let (level, _, _) = stats::jar(gems);
        // The exit button sits in the top-right corner; the jar and deck name take the left.
        let start = |ui: &mut Ui| {
            gem_widget(app, ui, st, now, jar_size);
            let mut job = egui::text::LayoutJob::default();
            job.append(&gems.to_string(), 0.0, egui::text::TextFormat { font_id: FontId::new(18.0, theme::bold()), color: pal.accent_text, ..Default::default() });
            job.append("\n", 0.0, Default::default());
            job.append(&tf("deck.level", &[&(level + 1)]), 0.0, egui::text::TextFormat { font_id: FontId::proportional(12.5), color: pal.muted, ..Default::default() });
            job.halign = Align::Min;
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
        };
        let end = |ui: &mut Ui| {
            if widgets::icon_button(ui, &pal, icons::X, t("study.exit")).clicked() {
                command = Some(Cmd::Exit);
            }
        };
        let bar = ui.available_rect_before_wrap();
        // The row is as tall as the jar, so what follows starts below it instead of on top of it.
        // Room for the whole row is reserved first, so nothing below can end up under the jar.
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), jar_size.y), egui::Sense::hover());
        let mut row_ui = ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::top_down(Align::Min)));
        App::sides_of_height(app.rtl, &mut row_ui, Some(jar_size.y), start, end);
        ui.add_space(6.0);
        // The deck name sits in the middle of the bar, between the jar and the exit button.
        let side = if compact { 96.0 } else { 150.0 };
        let room = bar.width() - 2.0 * side;
        if room >= 70.0 {
            let slot = egui::Rect::from_center_size(egui::pos2(bar.center().x, bar.top() + jar_size.y / 2.0), vec2(room, 24.0));
            let name = RichText::new(&st.name).color(pal.muted).size(if compact { 14.0 } else { 16.0 });
            // A child ui: `ui.put` would pull the cursor back up to the title and the progress
            // bar would be drawn over the jar.
            let mut title = ui.new_child(UiBuilder::new().max_rect(slot).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
            title.add(egui::Label::new(name).truncate().selectable(false));
        }
    }

    // ----- progress -----
    if let Some(st) = &app.study {
        let (total, passed) = (st.session.total().max(1), st.session.passed());
        widgets::progress_bar(ui, passed as f32 / total as f32, 6.0, pal.accent, pal.raised);
        App::sides(app.rtl,
            ui,
            |ui| {
                ui.label(RichText::new(format!("{} / {}", passed, st.session.total())).color(pal.muted).size(13.0));
            },
            |ui| {
                if st.session.repeating() > 0 {
                    ui.label(
                        RichText::new(tf("study.repeating", &[&st.session.repeating()])).color(pal.repeat).size(13.0),
                    );
                }
            },
        );
    }

    // ----- card -----
    let rest = ui.available_rect_before_wrap();
    let bottom_h = if compact { 112.0 } else { 140.0 };
    // The edit button sits just outside the card, on its right. Equal room is kept on both
    // sides so the card stays centred; a narrow window puts the button inside the card instead.
    let edit_outside = rest.width() >= 460.0;
    let gutter = if edit_outside { 56.0 } else { 0.0 };
    let room = vec2(rest.width() - 2.0 * gutter, (rest.height() - bottom_h - 6.0).max(190.0));
    let size = {
        let App { lib, study, .. } = &mut *app;
        match study.as_mut() {
            Some(st) => card_size(st, lib, room, compact),
            None => room,
        }
    };
    // A small card sits a little above the middle with the answer buttons beneath it.
    let lift = ((room.y - size.y) * 0.4).max(0.0);
    let card_rect = Rect::from_min_size(egui::pos2(rest.center().x - size.x / 2.0, rest.top() + 2.0 + lift), size);
    ui.allocate_rect(card_rect, Sense::hover());
    let radius = CornerRadius::same(26);
    ui.painter().add(Shadow { offset: [0, 10], blur: 34, spread: 0, color: pal.shadow }.as_shape(card_rect, radius));
    // The front is always sky blue and the back butter yellow, in every deck.
    let showing_back = app.study.as_ref().is_some_and(|s| s.flipped);
    let (face_fill, face_edge, face_label) =
        if showing_back { (pal.back, pal.back_edge, pal.back_label) } else { (pal.front, pal.front_edge, pal.front_label) };
    ui.painter().rect_filled(card_rect, radius, face_fill);
    let face = ui.interact(card_rect, egui::Id::unique("study-face"), Sense::click());
    let outline = if face.hovered() { pal.accent } else { face_edge };
    ui.painter().rect_stroke(card_rect, radius, Stroke::new(if face.hovered() { 2.0 } else { 1.0 }, outline), StrokeKind::Inside);
    if face.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if face.clicked() {
        command = Some(Cmd::Flip);
    }
    {
        let button = vec2(40.0, 40.0);
        let at = if edit_outside {
            let x = if rtl { card_rect.left() - 8.0 - button.x } else { card_rect.right() + 8.0 };
            egui::pos2(x, card_rect.top() + 6.0)
        } else {
            let x = if rtl { card_rect.left() + 8.0 } else { card_rect.right() - 8.0 - button.x };
            // Top corner, clear of the text; the "again" badge moves over to make room.
            egui::pos2(x, card_rect.top() + 4.0)
        };
        // A free-standing child, so the parent's layout cursor stays below the card.
        let mut spot = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(at, button)));
        if widgets::icon_button(&mut spot, &pal, icons::PENCIL, t("study.edit")).clicked() {
            command = Some(Cmd::Edit);
        }
    }

    {
        let App { lib, study, media, .. } = &mut *app;
        let Some(st) = study.as_mut() else { return None };
        let Some(card) = st.session.current() else { return None };
        let key = (card, st.flipped, lib.content_revision);
        if st.blocks.as_ref().map(|b| (b.0, b.1, b.2)) != Some(key) {
            let source = lib
                .find_card(card)
                .map(|(_, c)| if st.flipped { c.shown_back(lib.settings.hide_front_echo).to_owned() } else { c.front.clone() })
                .unwrap_or_default();
            st.blocks = Some((card, st.flipped, lib.content_revision, html::to_blocks(&source)));
        }
        let blocks = st.blocks.as_ref().map(|b| b.3.as_slice()).unwrap_or_default();

        // Label in the corner: which side is showing.
        let corner = if rtl { Align2::RIGHT_TOP } else { Align2::LEFT_TOP };
        let label_pos = egui::pos2(if rtl { card_rect.right() - 20.0 } else { card_rect.left() + 20.0 }, card_rect.top() + 16.0);
        let label = if st.flipped { t("study.meaning") } else { t("study.term") };
        let label_color = face_label;
        ui.painter().text(label_pos, corner, label, FontId::new(13.5, theme::bold()), label_color);
        if st.session.is_repeating(card) {
            let shift = if edit_outside { 0.0 } else { 52.0 };
            let pos = egui::pos2(if rtl { card_rect.left() + 20.0 + shift } else { card_rect.right() - 20.0 - shift }, card_rect.top() + 16.0);
            let galley = ui.painter().layout_job(widgets::icon_label(icons::REPEAT, t("study.again_badge"), 13.0, pal.repeat));
            let at = if rtl { pos } else { pos - vec2(galley.size().x, 0.0) };
            ui.painter().galley(at, galley, pal.repeat);
        }

        let inner = Rect::from_min_max(
            card_rect.min + vec2(28.0, 44.0),
            card_rect.max - vec2(28.0, if compact { 16.0 } else { 38.0 }),
        );
        let chars: usize = blocks.iter().map(Block::text_chars).sum();
        let size = study_font(chars, compact, lib.settings.card_text.scale());
        let fade = if reduce { 1.0 } else { (((now - st.face_since) / FADE) as f32).clamp(0.0, 1.0) };
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Center)));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        child.set_opacity(fade);
        let (play_label, missing, unsupported, online, toggle_masks) = (t("study.play"), t("media.missing"), t("media.unsupported"), t("media.online"), t("media.toggle"));
        let mut render = Render {
            pal: &pal,
            media,
            play: &mut play,
            missing_image: missing,
            unsupported_image: unsupported,
            online_image: online,
            play_label,
            toggle_masks,
        };
        let view_h = inner.height();
        let seen = st.dims.as_ref().map_or(0.0, |d| d.content[usize::from(st.flipped)]);
        let pad = ((view_h - seen) / 2.0).max(0.0);
        child.style_mut().spacing.scroll = super::theme::card_scroll_style();
        let measured = ScrollArea::vertical()
            .id_salt("face")
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() })
            .show(&mut child, |ui| {
                ui.add_space(pad);
                let top = ui.cursor().top();
                content::show_blocks(ui, &mut render, blocks, size, (view_h * 0.8).max(120.0));
                ui.cursor().top() - top
            })
            .inner;
        if let Some(d) = st.dims.as_mut()
            && (measured - d.content[usize::from(st.flipped)]).abs() > 0.5
        {
            d.content[usize::from(st.flipped)] = measured;
            widgets::relayout(ui.ctx(), "card content height changed");
        }
        if st.autoplay_pending {
            st.autoplay_pending = false;
            if lib.settings.autoplay_audio && play.is_none() {
                autoplay = blocks.iter().filter_map(|b| if let Block::Audio(n) = b { Some(n.clone()) } else { None }).collect();
            }
        }
    }
    if let Some(name) = play {
        let ctx = ui.ctx().clone();
        app.play_sound(&name, &ctx);
    } else if !autoplay.is_empty() {
        let ctx = ui.ctx().clone();
        app.play_sounds(&autoplay, &ctx);
    }

    // ----- answers -----
    ui.add_space(10.0);
    let avail = ui.available_width();
    let button_w = ((size.x - 16.0) / 2.0).clamp(120.0, 300.0);
    let button_h = if compact { 52.0 } else { 60.0 };
    // A scheduled method says when the card would come back after each answer.
    let waits = app.study.as_ref().and_then(|st| st.session.current().and_then(|c| lib_waits(&app.lib, st.session.algorithm(), c)));
    let mut pass_rect = None;
    let clicked: std::cell::Cell<Option<Cmd>> = std::cell::Cell::new(None);
    ui.horizontal(|ui| {
        ui.add_space(((avail - 2.0 * button_w - 16.0) / 2.0).max(0.0));
        ui.spacing_mut().item_spacing.x = 16.0;
        let repeat_button = |ui: &mut Ui| {
            let mut job = widgets::icon_label(icons::REPEAT, t("study.repeat"), 17.0, pal.repeat);
            if let Some((again, _)) = &waits {
                add_wait(&mut job, again, pal.repeat);
            }
            let r = ui.add_sized([button_w, button_h], egui::Button::new(job).fill(pal.repeat_soft).corner_radius(18));
            if r.clicked() {
                clicked.set(Some(Cmd::Repeat));
            }
        };
        let mut pass_button = |ui: &mut Ui| {
            let mut job = widgets::icon_label(icons::CHECK, t("study.pass"), 17.0, pal.pass);
            if let Some((_, good)) = &waits {
                add_wait(&mut job, good, pal.pass);
            }
            let r = ui.add_sized([button_w, button_h], egui::Button::new(job).fill(pal.pass_soft).corner_radius(18));
            pass_rect = Some(r.rect);
            if r.clicked() {
                clicked.set(Some(Cmd::Pass));
            }
        };
        if rtl {
            pass_button(ui);
            repeat_button(ui);
        } else {
            repeat_button(ui);
            pass_button(ui);
        }
    });
    if let Some(c) = clicked.get() {
        command = Some(c);
    }
    if let (Some(rect), Some(st)) = (pass_rect, &app.study) {
        if let Some(p) = progress_of(st.plus_at, now, PLUS, reduce) {
            // "+1" in the text font and a gem from the icon font; the gem used to be asked of the
            // text font, which does not have it, and showed up as a stray mark.
            let color = pal.pass.gamma_multiply(1.0 - p * p);
            let mut job = egui::text::LayoutJob::default();
            job.append("+1", 0.0, egui::text::TextFormat { font_id: FontId::new(19.0, theme::bold()), color, valign: Align::Center, ..Default::default() });
            job.append(icons::GEM, 6.0, egui::text::TextFormat { font_id: FontId::new(18.0, theme::icons()), color, valign: Align::Center, ..Default::default() });
            let galley = ui.painter().layout_job(job);
            let pos = rect.center_top() - vec2(galley.size().x / 2.0, 10.0 + 34.0 * p + galley.size().y);
            ui.painter().galley(pos, galley, color);
        }
    }

    // ----- footer -----
    ui.add_space(2.0);
    let can_undo = app.study.as_ref().is_some_and(|s| s.session.can_undo());
    let gap = app.study.as_ref().map_or(10, |s| s.session.gap());
    // Only Funki's own method brings a repeated card back after a fixed number of cards.
    let scheduled = app.study.as_ref().is_some_and(|s| s.session.algorithm().is_scheduled());
    ui.vertical_centered(|ui| {
        ui.horizontal(|ui| {
            let footer_w = if compact { 120.0 } else { 320.0 };
            ui.add_space(((ui.available_width() - footer_w) / 2.0).max(0.0));
            ui.add_enabled_ui(can_undo, |ui| {
                if widgets::ghost(ui, &pal, icons::UNDO_2, t("act.undo")).clicked() {
                    command = Some(Cmd::Undo);
                }
            });
            if !compact && !scheduled {
                ui.label(RichText::new(tf("study.hint", &[&gap])).color(pal.muted).size(12.5));
            }
        });
    });
    command
}

/// "10 min", "3 d", "2 mo" or "1 y".
fn wait_text(w: &funki::core::sched::Wait) -> String {
    use funki::core::sched::Wait;
    match *w {
        Wait::Minutes(m) if m < 60 => tf("wait.min", &[&m]),
        Wait::Minutes(m) => tf("wait.day", &[&(m / 1440).max(1)]),
        Wait::Days(d) if d < 30 => tf("wait.day", &[&d]),
        Wait::Days(d) if d < 365 => tf("wait.month", &[&((d + 15) / 30)]),
        Wait::Days(d) => tf("wait.year", &[&format!("{:.1}", f64::from(d) / 365.0).replace(".0", "")]),
    }
}

fn add_wait(job: &mut egui::text::LayoutJob, w: &funki::core::sched::Wait, color: egui::Color32) {
    job.append(
        &format!("\n{}", wait_text(w)),
        0.0,
        egui::text::TextFormat { font_id: FontId::new(12.5, egui::FontFamily::Proportional), color: color.gamma_multiply(0.85), ..Default::default() },
    );
}

fn lib_waits(lib: &funki::core::library::Library, algo: funki::core::model::Algorithm, card: u64) -> Option<(funki::core::sched::Wait, funki::core::sched::Wait)> {
    lib.next_waits(algo, card)
}

fn finished_view(app: &mut App, ui: &mut Ui) -> Option<Cmd> {
    let pal = app.pal;
    let mut command = None;
    let mut again = false;
    let Some(st) = app.study.as_ref() else { return None };
    let gems = app.lib.deck_gems(st.deck);
    let (level, in_jar, to_go) = stats::jar(gems);
    let (earned, repeats) = (st.earned, st.repeats);
    let name = st.name.clone();
    let batch_len = st.session.initial().len();
    let can_test = batch_len >= 2;
    let goal = app.lib.settings.study_goal.unwrap_or(0);
    let more = match st.more {
        Some(m) => m,
        None => {
            let exclude: HashSet<u64> = st.covered.iter().copied().collect();
            let m = app.lib.start_round(st.deck, st.scope, false, 0, &exclude).total();
            if let Some(st) = app.study.as_mut() {
                st.more = Some(m);
            }
            m
        }
    };
    ScrollArea::vertical().id_salt("study-done").auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 520.0, |ui| {
            ui.add_space(if app.compact { 12.0 } else { 40.0 });
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(icons::SPARKLES).font(FontId::new(40.0, theme::icons())).color(pal.accent));
                ui.label(bold_text(t("study.done_title"), 28.0));
                ui.label(RichText::new(name).color(pal.muted));
                ui.add_space(14.0);
                let anim = JarAnim { fall: None, burst: None };
                widgets::paint_jar(ui, &pal, vec2(110.0, 134.0), in_jar, level, &anim);
                ui.add_space(4.0);
                ui.label(bold_text(tf("deck.level", &[&(level + 1)]), 17.0));
                ui.label(RichText::new(tf("study.jar_to_go", &[&to_go])).color(pal.muted).size(13.5));
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    widgets::chip_with_icon(ui, icons::CHECK, &tf("study.stat_passed", &[&earned]), pal.pass, pal.pass_soft);
                    widgets::chip_with_icon(ui, icons::REPEAT, &tf("study.stat_repeats", &[&repeats]), pal.repeat, pal.repeat_soft);
                    widgets::chip_with_icon(ui, icons::GEM, &tf("study.stat_gems", &[&earned]), pal.accent_text, pal.accent_soft);
                });
                ui.add_space(16.0);
                if can_test {
                    let n = batch_len.min(funki::core::quiz::SIZES[2] as usize);
                    ui.label(RichText::new(tf("round.test_intro", &[&batch_len])).color(pal.muted));
                    ui.add_space(6.0);
                    if widgets::primary(ui, &pal, icons::LIST_CHECKS, &tf("round.test", &[&n])).clicked() {
                        command = Some(Cmd::QuickTest);
                    }
                    ui.add_space(6.0);
                }
                ui.horizontal_wrapped(|ui| {
                    if more > 0 && widgets::soft(ui, &pal, icons::ARROW_RIGHT, &tf("round.next", &[&more.min(goal.max(1) as usize)])).clicked() {
                        command = Some(Cmd::Next);
                    }
                    if widgets::soft(ui, &pal, icons::ROTATE_CCW, t("round.again")).clicked() {
                        again = true;
                    }
                    let done_label = t("act.done");
                    let clicked = if can_test { widgets::ghost(ui, &pal, icons::CHECK, done_label) } else { widgets::primary(ui, &pal, icons::CHECK, done_label) };
                    if clicked.clicked() {
                        command = Some(Cmd::Exit);
                    }
                });
                ui.add_space(6.0);
                if app.study.as_ref().is_some_and(|s| s.session.can_undo()) {
                    ui.add_space(0.0);
                    if widgets::ghost(ui, &pal, icons::UNDO_2, t("act.undo")).clicked() {
                        command = Some(Cmd::Undo);
                    }
                }
            });
        });
    });
    if again && let Some(st) = app.study.as_ref() {
        let ctx = ui.ctx().clone();
        let round = Round { deck: st.deck, scope: st.scope, batch: st.session.initial().to_vec(), covered: st.covered.clone(), number: st.round_no, test_id: None, more: 0 };
        let missed = HashSet::new();
        leave(app, &ctx);
        app.practise_again(&round, &missed, &ctx);
    }
    command
}

