//! Statistics: totals, streaks, an activity chart, per-deck progress and the
//! cards that need the most repeats.

use super::home;
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{self, Align2, FontId, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use funki::core::html;
use funki::core::quiz::{self, CardDifficulty, DeckDifficulty, TestResult};
use funki::core::stats::{self, DayActivity};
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

fn chart(ui: &mut Ui, app: &App, days: usize) {
    let pal = app.pal;
    let data = stats::recent(&app.lib.progress.activity, stats::today(), days);
    let top = data.iter().map(|d| d.1.answers()).max().unwrap_or(0).max(5);
    let step = 10u32.pow((top as f32).log10().floor() as u32).max(1);
    let nice = top.div_ceil(step) * step;
    let height = if app.compact { 170.0 } else { 210.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = egui::Rect::from_min_max(rect.min + vec2(34.0, 8.0), rect.max - vec2(4.0, 24.0));
    let painter = ui.painter_at(rect);
    for i in 0..=3 {
        let y = plot.bottom() - plot.height() * i as f32 / 3.0;
        painter.line_segment([egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], Stroke::new(1.0, if i == 0 { pal.border } else { pal.raised }));
        painter.text(egui::pos2(plot.left() - 6.0, y), Align2::RIGHT_CENTER, (nice as f32 * i as f32 / 3.0).round().to_string(), FontId::proportional(11.5), pal.muted);
    }
    let slot = plot.width() / days as f32;
    let bar = (slot * 0.62).clamp(3.0, 28.0);
    let hover = response.hover_pos().filter(|p| plot.expand2(vec2(0.0, 30.0)).contains(*p)).map(|p| (((p.x - plot.left()) / slot) as usize).min(days - 1));
    for (i, (day, a)) in data.iter().enumerate() {
        let cx = plot.left() + slot * (i as f32 + 0.5);
        let scale = plot.height() / nice as f32;
        let (ph, rh) = (a.passes as f32 * scale, a.repeats as f32 * scale);
        let x = egui::Rangef::new(cx - bar / 2.0, cx + bar / 2.0);
        if hover == Some(i) {
            painter.rect_filled(egui::Rect::from_x_y_ranges(egui::Rangef::new(cx - slot / 2.0, cx + slot / 2.0), plot.y_range()), 6, pal.accent_soft);
        }
        if ph > 0.0 {
            painter.rect_filled(egui::Rect::from_x_y_ranges(x, egui::Rangef::new(plot.bottom() - ph, plot.bottom())), 4, pal.pass.gamma_multiply(0.55));
        }
        if rh > 0.0 {
            painter.rect_filled(egui::Rect::from_x_y_ranges(x, egui::Rangef::new(plot.bottom() - ph - rh, plot.bottom() - ph)), 4, pal.repeat.gamma_multiply(0.55));
        }
        let every = if days <= 10 { 1 } else if days <= 16 { 2 } else { 5 };
        if (days - 1 - i) % every == 0 {
            painter.text(egui::pos2(cx, plot.bottom() + 6.0), Align2::CENTER_TOP, stats::day_label(*day).0.to_string(), FontId::proportional(11.5), pal.muted);
        }
    }
    if let Some(i) = hover {
        let (day, a): (i32, DayActivity) = data[i];
        let (d, m) = stats::day_label(day);
        response.on_hover_ui_at_pointer(|ui| {
            ui.label(bold_text(format!("{d}.{m}."), 14.0));
            ui.label(RichText::new(tf("stats.tip_passed", &[&a.passes])).color(pal.pass));
            ui.label(RichText::new(tf("stats.tip_repeats", &[&a.repeats])).color(pal.repeat));
            ui.label(RichText::new(duration(u64::from(a.seconds))).color(pal.muted));
        });
    }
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
        cards: quiz::hardest_cards(tests, 10),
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
                let mut days = app.lib.settings.ui.stats_days.max(1) as usize;
                App::sides(app.rtl,
                    ui,
                    |ui| {
                        ui.label(bold_text(t("stats.activity"), 18.0));
                    },
                    |ui| {
                        for n in [30usize, 14, 7] {
                            if ui.selectable_label(days == n, tf("stats.days", &[&n])).clicked() {
                                days = n;
                            }
                        }
                    },
                );
                if app.lib.settings.ui.stats_days as usize != days {
                    app.lib.settings.ui.stats_days = days as u32;
                    app.lib.mark_settings();
                }
                Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(16).inner_margin(Margin::same(14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    chart(ui, app, days);
                    ui.horizontal_wrapped(|ui| {
                        widgets::chip(ui, t("study.pass"), pal.pass, pal.pass_soft);
                        widgets::chip(ui, t("study.repeat"), pal.repeat, pal.repeat_soft);
                    });
                });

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

                // Cards that were repeated most often.
                let mut hard: Vec<(u64, u32)> = app.lib.progress.cards.iter().filter(|(_, p)| p.repeats > 0).map(|(id, p)| (*id, p.repeats)).collect();
                hard.sort_by_key(|&(id, n)| (std::cmp::Reverse(n), id));
                let hard: Vec<(String, u32)> = hard.into_iter().filter_map(|(id, n)| Some((html::preview(&app.lib.find_card(id)?.1.front), n))).take(8).collect();
                if !hard.is_empty() {
                    ui.add_space(8.0);
                    ui.label(bold_text(t("stats.hard"), 18.0));
                    ui.label(RichText::new(t("stats.hard_hint")).color(pal.muted).size(13.5));
                    for (front, n) in hard {
                        Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(12).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            App::sides(app.rtl,
                                ui,
                                |ui| {
                                    ui.add(egui::Label::new(front.as_str()).truncate());
                                },
                                |ui| widgets::chip_with_icon(ui, icons::REPEAT, &n.to_string(), pal.repeat, pal.repeat_soft),
                            );
                        });
                    }
                }
                test_section(app, ui);
                ui.add_space(24.0);
            });
        });
    });
}
