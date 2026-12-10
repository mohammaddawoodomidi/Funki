//! The Tests tab: pick a deck and a length (20 / 50 / 100), answer multiple-choice questions that
//! ask for the front or the back of random cards, then review a full answer key. Every finished
//! test is stored so the Statistics tab can analyse it.

use super::face::{render_face, size_for, SoundSpots};
use super::widgets::{self, bar, button, button_ex, card_frame, chip, empty_state, paint_icon, vis, Icon, Kind};
use super::{FunkiApp, Screen, ToastKind};
use crate::htmltext::safe_media_name;
use crate::i18n::{tr, trf, trl};
use crate::media::{split_media, Seg};
use crate::model;
use crate::quiz::{self, make_record, plain, Question, Selection, Side, Source, TestRecord, LENGTHS};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, Frame, Id, Margin, RichText, Sense, Stroke, Ui};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Setup,
    Running,
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    None,
    Finish,
    Exit,
}

/// What to repeat when the user presses "Take another test".
#[derive(Clone)]
pub(super) enum Retake {
    Deck(Uuid, usize),
    Cards(Vec<Uuid>, usize),
}

pub(super) struct Run {
    qs: Vec<Question>,
    answers: Vec<Option<usize>>,
    secs: Vec<u32>,
    idx: usize,
    q_started: Instant,
    title: String,
    deck: Option<Uuid>,
    retake: Retake,
    confirm: Confirm,
    played: Option<usize>,
    /// Media folder of each deck that contributes questions.
    dirs: HashMap<Uuid, PathBuf>,
}

struct Row {
    prompt: String,
    prompt_side: Side,
    correct: String,
    given: Option<String>,
    ok: bool,
}

pub(super) struct Results {
    record: TestRecord,
    rows: Vec<Row>,
    wrong_only: bool,
    retake: Retake,
}

pub(super) struct QuizUi {
    pub(super) phase: Phase,
    pub(super) setup_deck: Option<Uuid>,
    pub(super) count: usize,
    pub(super) run: Option<Run>,
    pub(super) results: Option<Results>,
}

impl Default for QuizUi {
    fn default() -> Self {
        QuizUi { phase: Phase::Setup, setup_deck: None, count: LENGTHS[0], run: None, results: None }
    }
}

fn side_name(side: Side) -> String {
    tr(if side == Side::Front { "TERM" } else { "MEANING" })
}

fn direction_name(prompt_side: Side) -> String {
    tr(if prompt_side == Side::Front { "Term to meaning" } else { "Meaning to term" })
}

fn tier_color(p: &Palette, score: u32) -> egui::Color32 {
    if score >= 75 {
        p.success
    } else if score >= 50 {
        p.warn
    } else {
        p.danger
    }
}

fn clock(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl FunkiApp {
    pub(super) fn mark_tests_dirty(&mut self) {
        self.tests_dirty = true;
        self.last_change = Some(Instant::now());
    }

    /// Build a test and switch to the Tests tab.
    pub(super) fn start_quiz(&mut self, retake: Retake) {
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        let (qs, title, deck, requested) = {
            let (sources, selection, n, title, deck): (Vec<Source>, Selection, usize, String, Option<Uuid>) = match &retake {
                Retake::Deck(id, n) => match self.decks.iter().find(|d| d.id == *id) {
                    Some(d) => (vec![Source { deck: d.id, cards: &d.cards }], Selection::Random, *n, d.name.clone(), Some(d.id)),
                    None => return,
                },
                Retake::Cards(ids, n) => {
                    let wanted: std::collections::HashSet<Uuid> = ids.iter().copied().collect();
                    let sources: Vec<Source> = self.decks.iter().filter(|d| d.cards.iter().any(|c| wanted.contains(&c.id))).map(|d| Source { deck: d.id, cards: &d.cards }).collect();
                    (sources, Selection::Cards(ids.clone()), *n, "Difficult cards".to_string(), None)
                }
            };
            (quiz::build(&sources, &selection, n, seed), title, deck, n)
        };
        if qs.is_empty() {
            self.toast(ToastKind::Info, trl("This deck has no cards that can be tested yet (a test needs at least 2 cards with text on both sides)."));
            return;
        }
        let dirs: HashMap<Uuid, PathBuf> = self
            .decks
            .iter()
            .filter(|d| qs.iter().any(|q| q.deck == d.id))
            .filter_map(|d| d.media_dir.as_ref().filter(|m| safe_media_name(m) == **m).map(|m| (d.id, self.store.media_dir().join(m))))
            .collect();
        let n = qs.len();
        self.quiz.run = Some(Run {
            answers: vec![None; n],
            secs: vec![0; n],
            qs,
            idx: 0,
            q_started: Instant::now(),
            title,
            deck,
            retake,
            confirm: Confirm::None,
            played: None,
            dirs,
        });
        self.quiz.results = None;
        self.quiz.phase = Phase::Running;
        let _ = requested;
        self.go(Screen::Quiz);
    }

    fn finish_quiz(&mut self) {
        let Some(mut run) = self.quiz.run.take() else { return };
        let spent = run.q_started.elapsed().as_secs().min(120) as u32;
        if let Some(s) = run.secs.get_mut(run.idx) {
            *s += spent;
        }
        let record = make_record(&run.title, run.deck, &run.qs, &run.answers, &run.secs, model::now_ts(), model::today());
        let rows: Vec<Row> = run
            .qs
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let text = plain(&q.prompt);
                Row {
                    prompt: if text.is_empty() { tr("(picture or sound)") } else { text },
                    prompt_side: q.prompt_side,
                    correct: q.options[q.correct].clone(),
                    given: run.answers[i].and_then(|a| q.options.get(a).cloned()),
                    ok: run.answers[i] == Some(q.correct),
                }
            })
            .collect();
        self.tests.push(record.clone());
        self.mark_tests_dirty();
        self.quiz.results = Some(Results { record, rows, wrong_only: false, retake: run.retake.clone() });
        self.quiz.phase = Phase::Results;
    }

    pub(super) fn quiz_screen(&mut self, ui: &mut Ui) {
        match self.quiz.phase {
            Phase::Setup => self.quiz_setup(ui),
            Phase::Running => self.quiz_running(ui),
            Phase::Results => self.quiz_results(ui),
        }
    }

    // ---- setup --------------------------------------------------------------------------------

    fn quiz_setup(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        ui.label(RichText::new(tr("Tests")).size(28.0).strong().color(p.text));
        widgets::block(ui, &trl("Pick a deck and a test length. Each question shows one side of a card at random and asks for the other side; the answer key comes at the end."), 14.0, p.text_dim, false);
        ui.add_space(12.0);

        if self.decks.is_empty() {
            empty_state(ui, &p, &tr("No decks yet"), &trl("Create a deck, or import an Anki package (.apkg) or a CSV file. You can also drag files into this window."));
            return;
        }
        if self.quiz.setup_deck.map_or(true, |id| !self.decks.iter().any(|d| d.id == id)) {
            self.quiz.setup_deck = self.settings.last_deck.filter(|id| self.decks.iter().any(|d| d.id == *id)).or_else(|| self.decks.first().map(|d| d.id));
        }
        let selected = self.quiz.setup_deck;
        let usable = selected.and_then(|id| self.decks.iter().find(|d| d.id == id)).map_or(0, quiz::testable_count);
        let mut picked: Option<Uuid> = None;
        let mut count = self.quiz.count;
        let mut start = false;

        egui::ScrollArea::vertical().id_salt("quiz_setup_scroll").auto_shrink([false, false]).show(ui, |ui| {
            widgets::section(ui, &p, &tr("Deck"), |ui| {
                egui::ScrollArea::vertical().id_salt("quiz_decks").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                    for d in &self.decks {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                        let is_sel = selected == Some(d.id);
                        let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
                        let painter = ui.painter();
                        if is_sel {
                            painter.rect_filled(rect, CornerRadius::same(12), p.accent.gamma_multiply(0.7));
                            painter.rect_filled(rect.shrink(1.5), CornerRadius::same(11), p.surface.lerp_to_gamma(p.accent, 0.12));
                        } else {
                            painter.rect_filled(rect, CornerRadius::same(12), p.surface_hover.gamma_multiply(hover));
                        }
                        painter.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, vis(&d.name), FontId::proportional(15.0), p.text);
                        let n = quiz::testable_count(d);
                        painter.text(rect.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, trf("{n} testable cards", &[("n", n.to_string())]), FontId::proportional(12.5), p.text_dim);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            picked = Some(d.id);
                        }
                    }
                });
            });

            widgets::section(ui, &p, &tr("Questions"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for n in LENGTHS {
                        if button(ui, &p, if count == n { Kind::Primary } else { Kind::Secondary }, &n.to_string()).clicked() {
                            count = n;
                        }
                    }
                });
                ui.add_space(4.0);
                let note = if usable < 2 {
                    trl("This deck has no cards that can be tested yet (a test needs at least 2 cards with text on both sides).")
                } else if usable < count {
                    crate::i18n::trfl("Only {n} testable cards: the test will have {n} questions.", &[("n", usable.to_string())])
                } else {
                    crate::i18n::trfl("{n} random questions. Each one asks for a card's front or back at random.", &[("n", count.to_string())])
                };
                widgets::block(ui, &note, 13.0, if usable < 2 { p.warn } else { p.text_dim }, false);
            });

            if button_ex(ui, &p, Kind::Primary, &tr("Start test"), usable >= 2, 180.0).clicked() {
                start = true;
            }
            ui.add_space(16.0);

            widgets::section(ui, &p, &tr("Recent tests"), |ui| {
                if self.tests.records.is_empty() {
                    ui.label(RichText::new(tr("No tests taken yet.")).color(p.text_dim));
                }
                for r in self.tests.records.iter().rev().take(5) {
                    ui.horizontal_wrapped(|ui| {
                        chip(ui, tier_color(&p, r.score()), &format!("{}%", r.score()));
                        let title = if r.deck.is_none() { tr(&r.title) } else { vis(&r.title) };
                        ui.label(RichText::new(format!("{title}  ·  {}/{}  ·  {}", r.correct, r.total, widgets::fmt_date(r.ts))).size(13.0).color(p.text_dim));
                    });
                }
            });
        });

        if let Some(id) = picked {
            self.quiz.setup_deck = Some(id);
        }
        self.quiz.count = count;
        if start {
            if let Some(id) = self.quiz.setup_deck {
                self.start_quiz(Retake::Deck(id, count));
            }
        }
    }

    // ---- running ------------------------------------------------------------------------------

    fn quiz_running(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let ctx = ui.ctx().clone();
        let autoplay = self.settings.autoplay_audio;
        let Some(run) = self.quiz.run.as_mut() else {
            self.quiz.phase = Phase::Setup;
            return;
        };
        let total = run.qs.len();
        let answered = run.answers.iter().filter(|a| a.is_some()).count();

        let mut select: Option<usize> = None;
        let mut goto: Option<usize> = None;
        let mut play: Option<String> = None;
        let (mut want_finish, mut want_exit, mut confirm_finish, mut confirm_exit, mut cancel) = (false, false, false, false, false);

        // ---- keyboard: 1-4 choose, arrows / Enter move ----
        let keys = ctx.input_mut(|i| {
            let mut sel = None;
            for (n, key) in [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4].into_iter().enumerate() {
                if i.consume_key(egui::Modifiers::NONE, key) {
                    sel = Some(n);
                }
            }
            (sel, i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft))
        });
        if run.confirm == Confirm::None {
            if let Some(n) = keys.0 {
                if n < run.qs[run.idx].options.len() {
                    select = Some(n);
                }
            }
            if keys.1 && run.idx + 1 < total {
                goto = Some(run.idx + 1);
            }
            if keys.2 && run.idx > 0 {
                goto = Some(run.idx - 1);
            }
        }

        // ---- header ----
        ui.horizontal_wrapped(|ui| {
            if button(ui, &p, Kind::Ghost, &tr("Exit test")).clicked() {
                want_exit = true;
            }
            ui.label(RichText::new(trf("Question {n} of {total}", &[("n", (run.idx + 1).to_string()), ("total", total.to_string())])).size(16.0).strong().color(p.text));
            ui.label(RichText::new(trf("{n} answered", &[("n", answered.to_string())])).size(13.0).color(p.text_dim));
            if button(ui, &p, Kind::Secondary, &tr("Finish test")).clicked() {
                want_finish = true;
            }
        });
        ui.add_space(4.0);
        bar(ui, &p, ui.available_width().min(900.0), 6.0, &[(answered as f32 / total.max(1) as f32, p.accent)]);
        ui.add_space(10.0);

        // ---- confirmations ----
        if run.confirm != Confirm::None {
            let unanswered = total - answered;
            card_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if run.confirm == Confirm::Exit {
                    widgets::block(ui, &trl("Exit this test? Your answers will not be saved."), 15.0, p.text, false);
                } else {
                    widgets::block(ui, &crate::i18n::trfl("{n} question(s) are unanswered and will count as wrong. Finish the test anyway?", &[("n", unanswered.to_string())]), 15.0, p.text, false);
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if run.confirm == Confirm::Exit {
                        if button(ui, &p, Kind::Danger, &tr("Exit without saving")).clicked() {
                            confirm_exit = true;
                        }
                        if button(ui, &p, Kind::Secondary, &tr("Keep going")).clicked() {
                            cancel = true;
                        }
                    } else {
                        if button(ui, &p, Kind::Primary, &tr("Finish")).clicked() {
                            confirm_finish = true;
                        }
                        if button(ui, &p, Kind::Secondary, &tr("Go back")).clicked() {
                            cancel = true;
                        }
                    }
                });
            });
        } else {
            let idx = run.idx;
            let q = &run.qs[idx];
            let front = q.prompt_side == Side::Front;
            let tint = p.side(front);
            let dir = run.dirs.get(&q.deck).map(|d| d.as_path());

            egui::ScrollArea::vertical().id_salt("quiz_scroll").auto_shrink([false, false]).show(ui, |ui| {
                let mut sounds: SoundSpots = Vec::new();
                Frame::new()
                    .fill(p.face_fill(front))
                    .stroke(Stroke::new(1.0_f32, tint.gamma_multiply(0.5)))
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(side_name(q.prompt_side)).size(12.0).strong().color(tint));
                            ui.label(RichText::new(tr(if front { "Choose the meaning" } else { "Choose the term" })).size(12.5).color(p.text_dim));
                        });
                        ui.add_space(8.0);
                        let size = size_for(&q.prompt, 30.0, 20.0);
                        ui.vertical_centered(|ui| render_face(ui, &p, &mut self.media, dir, &q.prompt, size, p.text, &mut sounds));
                    });
                for (i, (rect, name)) in sounds.iter().enumerate() {
                    if ui.interact(*rect, Id::new(("quiz_sound", idx, i)), Sense::click()).clicked() {
                        play = Some(name.clone());
                    }
                }
                ui.add_space(12.0);

                // options
                for (i, option) in q.options.iter().enumerate() {
                    let chosen = run.answers[idx] == Some(i);
                    let frame = Frame::new()
                        .fill(if chosen { p.accent_soft } else { p.surface })
                        .stroke(Stroke::new(if chosen { 1.6_f32 } else { 1.0_f32 }, if chosen { p.accent } else { p.border }))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(14, 12));
                    let shown = frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (badge, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                            ui.painter().circle_filled(badge.center(), 14.0, if chosen { p.accent } else { p.surface_hover });
                            ui.painter().text(badge.center(), Align2::CENTER_CENTER, ["A", "B", "C", "D"][i.min(3)], FontId::proportional(13.0), if chosen { p.accent_text } else { p.text_dim });
                            ui.vertical(|ui| widgets::block(ui, option, 16.0, p.text, false));
                        });
                    });
                    let hit = ui.interact(shown.response.rect, Id::new(("quiz_option", idx, i)), Sense::click());
                    if hit.hovered() {
                        ui.painter().rect_filled(shown.response.rect, CornerRadius::same(14), p.accent.gamma_multiply(0.06));
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if hit.clicked() {
                        select = Some(i);
                    }
                    ui.add_space(6.0);
                }

                // navigation
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if button_ex(ui, &p, Kind::Secondary, &tr("Previous"), idx > 0, 120.0).clicked() {
                        goto = Some(idx - 1);
                    }
                    if button_ex(ui, &p, Kind::Primary, &tr("Next"), idx + 1 < total, 120.0).clicked() {
                        goto = Some(idx + 1);
                    }
                });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for i in 0..total {
                        let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
                        let fill = if i == idx {
                            p.accent
                        } else if run.answers[i].is_some() {
                            p.accent_soft
                        } else {
                            p.surface_hover
                        };
                        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(12.0), if i == idx { p.accent_text } else { p.text_dim });
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            goto = Some(i);
                        }
                    }
                });
            });

            if run.played != Some(idx) {
                if autoplay {
                    play = play.or_else(|| split_media(&run.qs[idx].prompt).into_iter().find_map(|s| if let Seg::Sound(n) = s { Some(n.to_string()) } else { None }));
                }
                run.played = Some(idx);
            }
        }

        // ---- apply ----
        if let Some(s) = select {
            let idx = run.idx;
            run.answers[idx] = Some(s);
        }
        if let Some(g) = goto {
            if g < total && g != run.idx {
                let spent = run.q_started.elapsed().as_secs().min(120) as u32;
                let cur = run.idx;
                run.secs[cur] += spent;
                run.idx = g;
                run.q_started = Instant::now();
            }
        }
        if want_finish {
            run.confirm = if answered == total { Confirm::None } else { Confirm::Finish };
        }
        if want_exit {
            run.confirm = Confirm::Exit;
        }
        if cancel {
            run.confirm = Confirm::None;
        }
        let dir_for_play = play.as_ref().and_then(|name| {
            let q = &run.qs[run.idx];
            run.dirs.get(&q.deck).filter(|_| safe_media_name(name) == *name).map(|d| d.join(name))
        });
        let finish_now = confirm_finish || (want_finish && answered == total);
        if let Some(path) = dir_for_play {
            self.audio.play(path);
        }
        if finish_now {
            self.finish_quiz();
        } else if confirm_exit {
            self.quiz.run = None;
            self.quiz.phase = Phase::Setup;
        }
    }

    // ---- results & answer key -----------------------------------------------------------------

    fn quiz_results(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let Some(res) = self.quiz.results.as_mut() else {
            self.quiz.phase = Phase::Setup;
            return;
        };
        let r = res.record.clone();
        let score = r.score();
        let wrong = r.answered.saturating_sub(r.correct);
        let skipped = r.total.saturating_sub(r.answered);
        let (mut again, mut back, mut toggle) = (false, false, false);

        egui::ScrollArea::vertical().id_salt("quiz_results_scroll").auto_shrink([false, false]).show(ui, |ui| {
            card_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{score}%")).size(44.0).strong().color(tier_color(&p, score)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(tr("Test results")).size(20.0).strong().color(p.text));
                        ui.label(RichText::new(trf("{correct} of {total} correct", &[("correct", r.correct.to_string()), ("total", r.total.to_string())])).size(14.0).color(p.text_dim));
                        let title = if r.deck.is_none() { tr(&r.title) } else { vis(&r.title) };
                        ui.label(RichText::new(title).size(13.0).color(p.text_dim));
                    });
                });
                ui.add_space(6.0);
                widgets::block(
                    ui,
                    &trl(if score >= 90 { "Excellent! You know this material very well." } else if score >= 75 { "Good job - a little more practice and it will be perfect." } else if score >= 50 { "Getting there - review the cards you missed." } else { "Keep practising - study the cards first, then test again." }),
                    14.0,
                    p.text,
                    false,
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    chip(ui, p.success, &trf("Correct {n}", &[("n", r.correct.to_string())]));
                    chip(ui, p.danger, &trf("Wrong {n}", &[("n", wrong.to_string())]));
                    chip(ui, p.text_dim, &trf("Skipped {n}", &[("n", skipped.to_string())]));
                    chip(ui, p.text_dim, &trf("Time {time}", &[("time", clock(r.seconds))]));
                });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, &p, Kind::Primary, &tr("Take another test")).clicked() {
                        again = true;
                    }
                    if button(ui, &p, Kind::Secondary, &tr("Back to tests")).clicked() {
                        back = true;
                    }
                });
            });
            ui.add_space(14.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Answer key")).size(20.0).strong().color(p.text));
                if button(ui, &p, Kind::Ghost, &tr(if res.wrong_only { "Show all" } else { "Show only mistakes" })).clicked() {
                    toggle = true;
                }
            });
            ui.add_space(6.0);
            let mut shown = 0;
            for (i, row) in res.rows.iter().enumerate() {
                if res.wrong_only && row.ok {
                    continue;
                }
                shown += 1;
                let front = row.prompt_side == Side::Front;
                let tint = p.side(front);
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, if row.ok { p.border } else { p.danger.gamma_multiply(0.6) }))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("#{}", i + 1)).size(13.0).strong().color(p.text_dim));
                            ui.label(RichText::new(direction_name(row.prompt_side)).size(12.0).strong().color(tint));
                            let (mark, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            paint_icon(ui.painter(), mark, if row.ok { Icon::Check } else { Icon::Close }, if row.ok { p.success } else { p.danger });
                        });
                        widgets::block(ui, &row.prompt, 16.0, p.text, false);
                        ui.add_space(4.0);
                        ui.label(RichText::new(tr("Correct answer")).size(11.5).strong().color(p.success));
                        widgets::block(ui, &row.correct, 15.0, p.text, false);
                        if !row.ok {
                            ui.label(RichText::new(tr("Your answer")).size(11.5).strong().color(p.danger));
                            match &row.given {
                                Some(g) => widgets::block(ui, g, 15.0, p.text_dim, false),
                                None => {
                                    ui.label(RichText::new(tr("No answer")).size(14.0).color(p.text_dim));
                                }
                            }
                        }
                    });
                ui.add_space(8.0);
            }
            if shown == 0 {
                ui.label(RichText::new(tr("No mistakes - perfect score!")).color(p.success));
            }
        });

        if toggle {
            res.wrong_only = !res.wrong_only;
        }
        let retake = res.retake.clone();
        if again {
            self.start_quiz(retake);
        } else if back {
            self.quiz.results = None;
            self.quiz.phase = Phase::Setup;
        }
    }
}
