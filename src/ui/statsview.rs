// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Statistics: totals, streaks, per-deck progress and what the tests showed.

use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{self, Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use funki::core::quiz::{self, DeckDifficulty, TestResult};
use funki::core::retention::RETENTION_DECK;
use funki::core::stats;
use std::sync::Arc;

fn duration(seconds: u64) -> String {
    let (h, m) = (seconds / 3600, seconds % 3600 / 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else if seconds >= 60 {
        format!("{m} min")
    } else {
        format!("{seconds} s")
    }
}

/// The colours of one section of this page. Every section has its own hue, the same in every
/// colour theme, so they can be told apart at a glance.
#[derive(Clone, Copy)]
struct Hue {
    strong: egui::Color32,
    soft: egui::Color32,
}

impl Hue {
    fn new(degrees: f32, dark: bool) -> Self {
        if dark {
            Self { strong: super::theme::hsl(degrees, 0.62, 0.70), soft: super::theme::hsl(degrees, 0.38, 0.19) }
        } else {
            Self { strong: super::theme::hsl(degrees, 0.62, 0.38), soft: super::theme::hsl(degrees, 0.75, 0.93) }
        }
    }
}

const PROGRESS: f32 = 215.0;
const EFFORT: f32 = 28.0;
const TESTS: f32 = 150.0;
const HARD_TESTS: f32 = 345.0;
const HARD_DECKS: f32 = 295.0;

/// A section heading: a bar and an icon in the section's colour.
fn head(ui: &mut Ui, hue: Hue, glyph: &str, title: &str, size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (bar, _) = ui.allocate_exact_size(egui::vec2(5.0, size + 4.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 3, hue.strong);
        ui.label(widgets::icon_text(glyph, size).color(hue.strong));
        ui.label(bold_text(title, size));
    });
}

/// A box in a section's colour for one finding or one ranked row.
fn row_frame(pal: &super::theme::Palette, hue: Hue, margin: Margin, radius: u8) -> Frame {
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, super::theme::mix(pal.border, hue.strong, 0.55))).corner_radius(radius).inner_margin(margin)
}

fn tile(ui: &mut Ui, app: &App, hue: Hue, width: f32, glyph: &str, value: &str, label: &str, sub: Option<String>) {
    let pal = app.pal;
    let shown = Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, super::theme::mix(pal.border, hue.strong, 0.4)))
        .corner_radius(16)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            // Frame margin (14 x 2) and stroke (1 x 2) are added around this.
            ui.set_width(width - 30.0);
            ui.set_min_height(104.0);
            App::flow(app.rtl, ui, |ui| {
                ui.label(widgets::icon_text(glyph, 18.0).color(hue.strong));
                ui.add(egui::Label::new(bold_text(value, 24.0)).truncate());
                ui.add(egui::Label::new(RichText::new(label).color(pal.muted).size(13.0)).truncate());
                if let Some(sub) = sub {
                    ui.add(egui::Label::new(RichText::new(sub).color(pal.muted).size(12.0)).truncate());
                }
            });
        });
    let r = shown.response.rect;
    ui.painter().rect_filled(egui::Rect::from_min_size(r.min + egui::vec2(16.0, 0.0), egui::vec2((r.width() - 32.0).max(0.0), 3.0)), 2, hue.strong);
}

/// Everything worked out from the test history, kept until the history changes.
#[derive(Clone)]
struct Insights {
    overall: Option<quiz::Overall>,
    hardest_tests: Vec<TestResult>,
    decks: Vec<DeckDifficulty>,
    directions: ((usize, usize), (usize, usize)),
    trend: Option<f32>,
    /// Exams taken, exams passed, and the average exam score.
    exams: (usize, usize, f32),
    /// Scores of the latest tests, oldest first.
    scores: Vec<f32>,
}

/// Decks with fewer answers than this are left out of the "hardest decks" ranking.
const MIN_DECK_ANSWERS: usize = 10;
const TREND_WINDOW: usize = 3;
/// How many of the hardest flashcards are listed.

fn insights(ui: &Ui, tests: &[TestResult]) -> Arc<Insights> {
    let key = (tests.len(), tests.first().map(|t| t.id), tests.last().map(|t| t.id));
    let id = egui::Id::unique("test-insights");
    if let Some((k, cached)) = ui.ctx().data(|d| d.get_temp::<((usize, Option<u64>, Option<u64>), Arc<Insights>)>(id))
        && k == key
    {
        return cached;
    }
    // Retention checks have their own page; these figures are about tests and exams.
    let own: Vec<TestResult> = tests.iter().filter(|t| t.deck != RETENTION_DECK).cloned().collect();
    let tests = &own[..];
    let taken: Vec<&TestResult> = tests.iter().filter(|t| t.exam.is_some()).collect();
    let passed = taken.iter().filter(|t| t.passed() == Some(true)).count();
    let scored: Vec<f32> = taken.iter().filter_map(|t| t.score()).collect();
    let exam_avg = if scored.is_empty() { 0.0 } else { scored.iter().sum::<f32>() / scored.len() as f32 };
    let mut by_time: Vec<(i64, f32)> = tests.iter().filter_map(|t| t.score().map(|s| (t.finished_ms, s))).collect();
    by_time.sort_by_key(|c| c.0);
    let fresh = Arc::new(Insights {
        overall: quiz::overall(tests),
        hardest_tests: quiz::hardest_tests(tests, 5).into_iter().cloned().collect(),
        decks: quiz::deck_difficulty(tests, MIN_DECK_ANSWERS),
        directions: quiz::direction_accuracy(tests),
        trend: quiz::trend(tests, TREND_WINDOW),
        exams: (taken.len(), passed, exam_avg),
        scores: by_time.iter().rev().take(12).rev().map(|c| c.1).collect(),
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, (key, fresh.clone())));
    fresh
}

fn pct(fraction: f32) -> u32 {
    (fraction * 100.0).round() as u32
}

fn rate_color(pal: &super::theme::Palette, fraction: f32) -> egui::Color32 {
    if fraction >= 0.8 {
        pal.pass
    } else if fraction >= 0.5 {
        pal.accent_text
    } else {
        pal.repeat
    }
}

fn test_section(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let hue = Hue::new(TESTS, pal.dark);
    ui.add_space(14.0);
    head(ui, hue, icons::LIST_CHECKS, t("stats.tests_title"), 22.0);
    let data = insights(ui, &app.lib.tests);
    let Some(overall) = data.overall.clone() else {
        Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(16).inner_margin(Margin::same(16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(t("stats.no_tests")).color(pal.muted)).wrap());
            if widgets::primary(ui, &pal, icons::LIST_CHECKS, t("stats.take_test")).clicked() {
                app.screen = super::Screen::Retention;
            }
        });
        return;
    };
    let cols = if ui.available_width() >= 700.0 { 4 } else { 2 };
    let gap = ui.spacing().item_spacing.x;
    let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let tiles = [
        (icons::LIST_CHECKS, overall.tests.to_string(), "stats.tests_taken", Some(duration(overall.seconds))),
        (icons::TARGET, overall.questions.to_string(), "stats.questions_answered", Some(tf("stats.correct_count", &[&overall.correct]))),
        (icons::ZAP, format!("{}%", pct(overall.average)), "stats.avg_score", None),
        (icons::TROPHY, format!("{}%", pct(overall.best)), "stats.best_score", None),
    ];
    for row in tiles.chunks(cols) {
        ui.horizontal(|ui| {
            for (glyph, value, key, sub) in row {
                tile(ui, app, hue, w, glyph, value, t(key), sub.clone());
            }
        });
    }

    // Plain-language findings.
    let ((ft_n, ft_ok), (bt_n, bt_ok)) = data.directions;
    let mut findings: Vec<String> = Vec::new();
    if ft_n >= 10 && bt_n >= 10 {
        let (ft, bt) = (ft_ok as f32 / ft_n as f32, bt_ok as f32 / bt_n as f32);
        if bt + 0.15 <= ft {
            findings.push(tf("stats.insight_terms_harder", &[&pct(bt), &pct(ft)]));
        } else if ft + 0.15 <= bt {
            findings.push(tf("stats.insight_meanings_harder", &[&pct(ft), &pct(bt)]));
        }
    }
    if let Some(delta) = data.trend {
        findings.push(if delta >= 2.0 {
            tf("stats.trend_up", &[&delta.round()])
        } else if delta <= -2.0 {
            tf("stats.trend_down", &[&(-delta).round()])
        } else {
            t("stats.trend_flat").to_owned()
        });
    }
    let (exams, exams_passed, exam_avg) = data.exams;
    if exams > 0 {
        findings.push(tf("stats.exams_line", &[&exams_passed, &exams, &pct(exam_avg)]));
    }
    for line in findings {
        Frame::new().fill(hue.soft).corner_radius(12).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(widgets::note(icons::SPARKLES, &line, 14.0, pal.text)).wrap());
        });
    }

    if data.scores.len() >= 3 {
        ui.add_space(4.0);
        widgets::sparkline(ui, &data.scores, 56.0, hue.strong, pal.raised, rtl);
    }

    // Hardest tests.
    let hue = Hue::new(HARD_TESTS, pal.dark);
    ui.add_space(10.0);
    head(ui, hue, icons::FLAG, t("stats.hardest_tests"), 18.0);
    ui.label(RichText::new(t("stats.hardest_tests_sub")).color(pal.muted).size(13.5));
    for r in &data.hardest_tests {
        let Some(score) = r.score() else { continue };
        row_frame(&pal, hue, Margin::symmetric(14, 8), 12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            App::sides(
                rtl,
                ui,
                |ui| {
                    ui.label(bold_text(format!("{}%", pct(score)), 17.0).color(rate_color(&pal, score)));
                    ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", r.deck_name, date_text(r.finished_ms))).size(14.0)).truncate());
                },
                |ui| {
                    ui.label(RichText::new(format!("{}/{}", r.correct(), r.total())).color(pal.muted));
                },
            );
        });
    }

    // Hardest decks.
    let hue = Hue::new(HARD_DECKS, pal.dark);
    ui.add_space(10.0);
    head(ui, hue, icons::LAYERS, t("stats.hardest_decks"), 18.0);
    ui.label(RichText::new(tf("stats.hardest_decks_sub", &[&MIN_DECK_ANSWERS])).color(pal.muted).size(13.5));
    if data.decks.is_empty() {
        ui.label(RichText::new(t("stats.decks_more")).color(pal.muted));
    }
    for d in data.decks.iter().take(8) {
        row_frame(&pal, hue, Margin::symmetric(14, 8), 12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            App::sides(
                rtl,
                ui,
                |ui| {
                    ui.add(egui::Label::new(bold_text(&d.name, 15.0)).truncate());
                },
                |ui| {
                    ui.label(RichText::new(format!("{}  ·  {}", tf("stats.deck_tests", &[&d.tests]), tf("stats.deck_answers", &[&d.questions]))).color(pal.muted).size(13.0));
                    ui.label(bold_text(format!("{}%", pct(d.accuracy)), 15.0).color(rate_color(&pal, d.accuracy)));
                },
            );
            widgets::progress_bar(ui, d.accuracy, 7.0, rate_color(&pal, d.accuracy), pal.raised);
        });
    }
}

fn date_text(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let day = stats::today();
    ScrollArea::vertical().id_salt("stats-page").auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 900.0, |ui| {
            App::flow(app.rtl, ui, |ui| {
                ui.label(bold_text(t("nav.stats"), 30.0));
                // A brand-new library has nothing to count yet; the milestones appear with the first cards.
                let fresh = app.lib.progress.activity.is_empty() && app.lib.milestones.count() == 0 && app.lib.decks.iter().all(|d| d.cards.is_empty());
                if !fresh {
                    super::milestones::card(app, ui);
                }
                ui.add_space(8.0);
                let (current, best) = stats::streaks(&app.lib.progress.activity, day);
                let total_cards: usize = app.lib.decks.iter().map(|d| d.cards.len()).sum();
                let passed_cards = app.lib.decks.iter().flat_map(|d| &d.cards).filter(|c| app.lib.progress.cards.get(&c.id).is_some_and(|p| p.passed)).count();
                let (passes, repeats): (u64, u64) = app.lib.progress.cards.values().fold((0, 0), |(a, b), p| (a + u64::from(p.passes), b + u64::from(p.repeats)));
                let rate = if passes + repeats > 0 { passes * 100 / (passes + repeats) } else { 0 };
                let seconds: u64 = app.lib.progress.activity.values().map(|a| u64::from(a.seconds)).sum();
                let today = app.lib.today_answers(day);
                let memory = app.lib.retention_overview(None, funki::core::model::now_ms());
                let answered_in = |from: i32, to: i32| -> u64 { (from..=to).filter_map(|d| app.lib.progress.activity.get(&d)).map(|a| u64::from(a.passes) + u64::from(a.repeats)).sum() };
                let week = answered_in(day - 6, day);
                let before = answered_in(day - 13, day - 7);

                if app.lib.progress.activity.is_empty() && total_cards == 0 {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| {
                        ui.label(widgets::icon_text(icons::CHART_COLUMN, 44.0).color(pal.accent));
                        ui.add(egui::Label::new(RichText::new(t("stats.empty")).color(pal.muted)).wrap());
                    });
                    if app.lib.tests.is_empty() {
                        return;
                    }
                    test_section(app, ui);
                    return;
                }

                let cols = if ui.available_width() >= 700.0 { 4 } else { 2 };
                let gap = ui.spacing().item_spacing.x;
                let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                let percent = if total_cards > 0 { passed_cards * 100 / total_cards } else { 0 };
                type Tile = (&'static str, String, &'static str, Option<String>);
                let progress: Vec<Tile> = vec![
                    (icons::LAYERS, total_cards.to_string(), "stats.cards", None),
                    (icons::CHECK, format!("{percent}%"), "stats.passed", Some(format!("{passed_cards} / {total_cards}"))),
                    (icons::BRAIN, memory.solid.to_string(), "stats.solid", Some(tf("stats.fading_sub", &[&memory.fading]))),
                    (icons::ZAP, format!("{rate}%"), "stats.rate", Some(format!("{passes} / {}", passes + repeats))),
                ];
                let effort: Vec<Tile> = vec![
                    (icons::TARGET, today.answers().to_string(), "stats.today", Some(duration(u64::from(today.seconds)))),
                    (icons::FLAME, current.to_string(), "stats.streak", Some(tf("stats.best", &[&best]))),
                    (icons::GEM, app.lib.total_gems().to_string(), "stats.gems", None),
                    (icons::CLOCK, duration(seconds), "stats.time", None),
                ];
                for (hue, glyph, title, tiles) in [(Hue::new(PROGRESS, pal.dark), icons::SPROUT, "stats.progress_title", progress), (Hue::new(EFFORT, pal.dark), icons::FLAME, "stats.effort_title", effort)] {
                    ui.add_space(6.0);
                    head(ui, hue, glyph, t(title), 18.0);
                    for row in tiles.chunks(cols) {
                        ui.horizontal(|ui| {
                            for (glyph, value, key, sub) in row {
                                tile(ui, app, hue, w, glyph, value, t(key), sub.clone());
                            }
                        });
                    }
                    if title == "stats.effort_title" && week > 0 {
                        let change = if before > 0 { (week as f32 / before as f32 - 1.0) * 100.0 } else { 0.0 };
                        let line = if before == 0 {
                            tf("stats.week_first", &[&week])
                        } else if change >= 5.0 {
                            tf("stats.week_up", &[&week, &change.round()])
                        } else if change <= -5.0 {
                            tf("stats.week_down", &[&week, &(-change).round()])
                        } else {
                            tf("stats.week_same", &[&week])
                        };
                        Frame::new().fill(hue.soft).corner_radius(12).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(widgets::note(icons::SPARKLES, &line, 14.0, pal.text)).wrap());
                        });
                    }
                }

                test_section(app, ui);
                ui.add_space(24.0);
            });
        });
    });
}
