// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Statistics: totals, streaks, per-deck progress and what the tests showed.

use super::home;
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{self, Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use funki::core::html;
use funki::core::quiz::{self, CardDifficulty, DeckDifficulty, TestResult};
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

fn tile(ui: &mut Ui, app: &App, width: f32, glyph: &str, value: &str, label: &str, sub: Option<String>) {
    let pal = app.pal;
    Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(16)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            // Frame margin (14 x 2) and stroke (1 x 2) are added around this.
            ui.set_width(width - 30.0);
            ui.set_min_height(104.0);
            App::flow(app.rtl, ui, |ui| {
                ui.label(widgets::icon_text(glyph, 18.0).color(pal.accent_text));
                ui.add(egui::Label::new(bold_text(value, 24.0)).truncate());
                ui.add(egui::Label::new(RichText::new(label).color(pal.muted).size(13.0)).truncate());
                if let Some(sub) = sub {
                    ui.add(egui::Label::new(RichText::new(sub).color(pal.muted).size(12.0)).truncate());
                }
            });
        });
}

/// Everything worked out from the test history, kept until the history changes.
#[derive(Clone)]
struct Insights {
    overall: Option<quiz::Overall>,
    hardest_tests: Vec<TestResult>,
    decks: Vec<DeckDifficulty>,
    cards: Vec<CardDifficulty>,
    directions: ((usize, usize), (usize, usize)),
    trend: Option<f32>,
}

/// Decks with fewer answers than this are left out of the "hardest decks" ranking.
const MIN_DECK_ANSWERS: usize = 10;
const TREND_WINDOW: usize = 3;
/// How many of the hardest flashcards are listed.
const HARDEST_CARDS: usize = 5;

fn insights(ui: &Ui, tests: &[TestResult]) -> Arc<Insights> {
    let key = (tests.len(), tests.first().map(|t| t.id), tests.last().map(|t| t.id));
    let id = egui::Id::unique("test-insights");
    if let Some((k, cached)) = ui.ctx().data(|d| d.get_temp::<((usize, Option<u64>, Option<u64>), Arc<Insights>)>(id))
        && k == key
    {
        return cached;
    }
    let fresh = Arc::new(Insights {
        overall: quiz::overall(tests),
        hardest_tests: quiz::hardest_tests(tests, 5).into_iter().cloned().collect(),
        decks: quiz::deck_difficulty(tests, MIN_DECK_ANSWERS),
        cards: quiz::hardest_cards(tests, HARDEST_CARDS),
        directions: quiz::direction_accuracy(tests),
        trend: quiz::trend(tests, TREND_WINDOW),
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
    ui.add_space(14.0);
    ui.label(bold_text(t("stats.tests_title"), 22.0));
    let data = insights(ui, &app.lib.tests);
    let Some(overall) = data.overall.clone() else {
        Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(16).inner_margin(Margin::same(16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(t("stats.no_tests")).color(pal.muted)).wrap());
            if widgets::primary(ui, &pal, icons::LIST_CHECKS, t("stats.take_test")).clicked() {
                app.screen = super::Screen::Tests;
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
                tile(ui, app, w, glyph, value, t(key), sub.clone());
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
    for line in findings {
        Frame::new().fill(pal.accent_soft).corner_radius(12).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(widgets::note(icons::SPARKLES, &line, 14.0, pal.text)).wrap());
        });
    }

    // Hardest tests.
    ui.add_space(6.0);
    ui.label(bold_text(t("stats.hardest_tests"), 18.0));
    ui.label(RichText::new(t("stats.hardest_tests_sub")).color(pal.muted).size(13.5));
    for r in &data.hardest_tests {
        let Some(score) = r.score() else { continue };
        Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(12).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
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
    ui.add_space(6.0);
    ui.label(bold_text(t("stats.hardest_decks"), 18.0));
    ui.label(RichText::new(tf("stats.hardest_decks_sub", &[&MIN_DECK_ANSWERS])).color(pal.muted).size(13.5));
    if data.decks.is_empty() {
        ui.label(RichText::new(t("stats.decks_more")).color(pal.muted));
    }
    for d in data.decks.iter().take(8) {
        Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(12).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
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

    // Hardest flashcards: front and back count as one.
    ui.add_space(6.0);
    ui.label(bold_text(t("stats.hardest_cards"), 18.0));
    ui.label(RichText::new(t("stats.hardest_cards_sub")).color(pal.muted).size(13.5));
    if data.cards.is_empty() {
        ui.label(RichText::new(t("stats.no_misses")).color(pal.muted));
    }
    for (rank, c) in data.cards.iter().enumerate() {
        let live = app.lib.find_card(c.card).map(|(_, card)| (html::preview(&card.front), html::preview(&card.back)));
        let (front, back, gone) = match live {
            Some((f, b)) => (f, b, false),
            None => (c.front.clone(), c.back.clone(), true),
        };
        Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(14).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            App::flow(rtl, ui, |ui| {
                App::sides(
                    rtl,
                    ui,
                    |ui| {
                        ui.label(bold_text(format!("#{}", rank + 1), 15.0).color(pal.muted));
                        ui.add(egui::Label::new(RichText::new(&c.deck_name).color(pal.muted).size(12.5)).truncate());
                    },
                    |ui| {
                        widgets::chip_with_icon(ui, icons::X, &tf("stats.card_misses", &[&c.wrong, &c.attempts]), pal.repeat, pal.repeat_soft);
                    },
                );
                for (text, is_front) in [(front, true), (back, false)] {
                    let (fill, edge) = if is_front { (pal.front, pal.front_edge) } else { (pal.back, pal.back_edge) };
                    Frame::new().fill(fill).stroke(Stroke::new(1.0, edge)).corner_radius(8).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(text).color(pal.text).size(14.0)).truncate().selectable(false));
                    });
                }
                let mut detail = tf("stats.card_dirs", &[&c.front_to_back.1, &c.front_to_back.0, &c.back_to_front.1, &c.back_to_front.0]);
                if gone {
                    detail.push_str("  ·  ");
                    detail.push_str(t("stats.card_deleted"));
                }
                ui.label(RichText::new(detail).color(pal.muted).size(12.5));
            });
        });
    }
}

fn date_text(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
}

pub fn show(app: &mut App, ui: &mut Ui) {
    home::ensure_rows(app);
    let pal = app.pal;
    let day = stats::today();
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 900.0, |ui| {
            App::flow(app.rtl, ui, |ui| {
                ui.label(bold_text(t("nav.stats"), 30.0));
                super::milestones::card(app, ui);
                ui.add_space(8.0);
                let (current, best) = stats::streaks(&app.lib.progress.activity, day);
                let total_cards: usize = app.lib.decks.iter().map(|d| d.cards.len()).sum();
                let passed_cards = app.lib.decks.iter().flat_map(|d| &d.cards).filter(|c| app.lib.progress.cards.get(&c.id).is_some_and(|p| p.passed)).count();
                let (passes, repeats): (u64, u64) = app.lib.progress.cards.values().fold((0, 0), |(a, b), p| (a + u64::from(p.passes), b + u64::from(p.repeats)));
                let rate = if passes + repeats > 0 { passes * 100 / (passes + repeats) } else { 0 };
                let seconds: u64 = app.lib.progress.activity.values().map(|a| u64::from(a.seconds)).sum();
                let today = app.lib.today_answers(day);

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
                let tiles: Vec<(&str, String, &str, Option<String>)> = vec![
                    (icons::LAYERS, total_cards.to_string(), "stats.cards", None),
                    (icons::CHECK, format!("{percent}%"), "stats.passed", Some(format!("{passed_cards} / {total_cards}"))),
                    (icons::FLAME, current.to_string(), "stats.streak", Some(tf("stats.best", &[&best]))),
                    (icons::TARGET, today.answers().to_string(), "stats.today", Some(duration(u64::from(today.seconds)))),
                    (icons::GEM, app.lib.total_gems().to_string(), "stats.gems", None),
                    (icons::ZAP, format!("{rate}%"), "stats.rate", Some(format!("{passes} / {}", passes + repeats))),
                    (icons::CLOCK, duration(seconds), "stats.time", None),
                    (icons::REPEAT, repeats.to_string(), "stats.repeats", None),
                ]
                .into_iter()
                .map(|(g, v, k, s)| (g, v, k, s))
                .collect();
                for row in tiles.chunks(cols) {
                    ui.horizontal(|ui| {
                        for (glyph, value, key, sub) in row {
                            tile(ui, app, w, glyph, value, t(key), sub.clone());
                        }
                    });
                }

                ui.add_space(8.0);
                ui.label(bold_text(t("stats.decks"), 18.0));
                let rows = app.home.rows.clone();
                if rows.is_empty() {
                    ui.label(RichText::new(t("stats.no_decks")).color(pal.muted));
                }
                for row in rows.iter().filter(|r| r.depth == 0) {
                    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(14).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        App::sides(app.rtl,
                            ui,
                            |ui| {
                                ui.add(egui::Label::new(bold_text(&row.name, 16.0)).truncate());
                            },
                            |ui| {
                                ui.label(RichText::new(format!("{} / {}", row.passed, row.cards)).color(pal.muted));
                                widgets::chip_with_icon(ui, icons::GEM, &row.gems.to_string(), pal.accent_text, pal.accent_soft);
                            },
                        );
                        let f = if row.cards == 0 { 0.0 } else { row.passed as f32 / row.cards as f32 };
                        widgets::progress_bar(ui, f, 7.0, if f >= 1.0 { pal.pass } else { pal.accent }, pal.raised);
                    });
                }

                test_section(app, ui);
                ui.add_space(24.0);
            });
        });
    });
}
