//! Statistics: totals, streak, a 14-day activity chart, card maturity and per-deck progress.

use super::widgets::{self, bar, button, card_frame, chip, empty_state, fmt_date, paint_gem, section, vis, Kind};
use super::FunkiApp;
use crate::i18n::{tr, trf, trfl, trl};
use crate::model::{self, DayNum};
use crate::quiz::{plain, Insight, Side};
use crate::stats::{bucket, BUCKET_SIZE};
use crate::theme::{self, Palette};
use chrono::Datelike;
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

fn day_of_month(day: DayNum) -> String {
    chrono::NaiveDate::from_num_days_from_ce_opt(day).map(|d| d.day().to_string()).unwrap_or_default()
}

fn tile(ui: &mut Ui, p: &Palette, value: String, label: &str) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(138.0);
        ui.set_min_height(54.0);
        ui.label(RichText::new(value).size(26.0).strong().color(p.accent));
        ui.label(RichText::new(label).size(12.5).color(p.text_dim));
    });
}

fn chart(ui: &mut Ui, p: &Palette, data: &[(DayNum, u32)]) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
    let painter = ui.painter();
    let max = data.iter().map(|d| d.1).max().unwrap_or(0).max(1) as f32;
    let slot = w / data.len().max(1) as f32;
    let bar_w = (slot * 0.6).min(34.0);
    let (base_y, top) = (rect.bottom() - 22.0, rect.top() + 16.0);
    painter.line_segment([Pos2::new(rect.left(), base_y), Pos2::new(rect.right(), base_y)], Stroke::new(1.0_f32, p.border));
    for (i, (day, v)) in data.iter().enumerate() {
        let cx = rect.left() + slot * (i as f32 + 0.5);
        let mut bh = (base_y - top) * (*v as f32 / max);
        if *v > 0 {
            bh = bh.max(3.0);
        }
        let r = Rect::from_min_max(Pos2::new(cx - bar_w / 2.0, base_y - bh), Pos2::new(cx + bar_w / 2.0, base_y));
        let is_today = i + 1 == data.len();
        painter.rect_filled(r, CornerRadius::same(4), if is_today { p.accent } else { p.accent.gamma_multiply(0.45) });
        if *v > 0 {
            painter.text(Pos2::new(cx, r.top() - 3.0), Align2::CENTER_BOTTOM, v.to_string(), FontId::proportional(11.0), p.text_dim);
        }
        if slot >= 26.0 || i % 2 == 0 {
            painter.text(Pos2::new(cx, base_y + 4.0), Align2::CENTER_TOP, day_of_month(*day), FontId::proportional(11.0), p.text_dim);
        }
    }
}

fn legend(ui: &mut Ui, p: &Palette, items: &[(egui::Color32, String)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for (color, text) in items {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(3), *color);
            ui.label(RichText::new(text).size(12.5).color(p.text_dim));
        }
    });
}

impl FunkiApp {
    pub(super) fn stats_screen(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let today = model::today();

        // card maturity across all decks
        let (mut new, mut learning, mut young, mut mature, mut due, mut total) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for d in &self.decks {
            for c in &d.cards {
                total += 1;
                if c.schedule.is_due(today) {
                    due += 1;
                }
                match c.schedule.step {
                    0 => new += 1,
                    1..=2 => learning += 1,
                    3..=4 => young += 1,
                    _ => mature += 1,
                }
            }
        }
        let learned = total - new;
        let mut retest: Option<Vec<Uuid>> = None;
        let mut goto_tests = false;
        let today_stat = self.stats.day(today);
        let streak = self.stats.streak(today);

        widgets::page_title(ui, &p, &tr("Statistics"), &trl("How your studying is going."));
        ui.add_space(12.0);
        egui::ScrollArea::vertical().id_salt("stats_scroll").auto_shrink([false, false]).show(ui, |ui| {
            if total == 0 && self.stats.total_passed() == 0 && self.tests.records.is_empty() {
                widgets::empty_state(ui, &p, &tr("No statistics yet"), &trl("Study a few cards and your progress will show up here."));
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                tile(ui, &p, total.to_string(), &tr("cards in total"));
                tile(ui, &p, if total > 0 { format!("{}%", learned * 100 / total) } else { "0%".into() }, &tr("learned"));
                tile(ui, &p, due.to_string(), &tr("due today"));
                tile(ui, &p, streak.to_string(), &tr("day streak"));
                tile(ui, &p, today_stat.passed.to_string(), &tr("passed today"));
                tile(ui, &p, trf("{n} min", &[("n", (today_stat.seconds / 60).to_string())]), &tr("studied today"));
                tile(ui, &p, self.stats.total_gems().to_string(), &tr("gems earned"));
                if let Some(rate) = self.stats.first_try_rate(today) {
                    tile(ui, &p, format!("{rate}%"), &tr("first try (30 days)"));
                }
            });
            ui.add_space(14.0);

            section(ui, &p, &tr("Cards passed per day"), |ui| {
                chart(ui, &p, &self.stats.last_days(today, 14));
            });

            section(ui, &p, &tr("Card maturity"), |ui| {
                let t = total.max(1) as f32;
                let (c_new, c_learn, c_young, c_mature) = (p.text_dim.gamma_multiply(0.6), p.warn, p.accent, p.success);
                let share = |n: usize| n as f32 / t;
                bar(
                    ui,
                    &p,
                    ui.available_width(),
                    14.0,
                    &[(1.0, c_new), (share(learning + young + mature), c_learn), (share(young + mature), c_young), (share(mature), c_mature)],
                );
                ui.add_space(6.0);
                legend(
                    ui,
                    &p,
                    &[
                        (c_new, trf("New {n}", &[("n", new.to_string())])),
                        (c_learn, trf("Learning {n}", &[("n", learning.to_string())])),
                        (c_young, trf("Young {n}", &[("n", young.to_string())])),
                        (c_mature, trf("Mature {n}", &[("n", mature.to_string())])),
                    ],
                );
            });

            section(ui, &p, &tr("Decks"), |ui| {
                if self.decks.is_empty() {
                    ui.label(RichText::new(tr("No decks yet")).color(p.text_dim));
                }
                for d in &self.decks {
                    let (introduced, mature) = d.introduced_mature();
                    let n = d.cards.len().max(1) as f32;
                    let dstat = self.stats.deck(d.id);
                    let tint = p.deck_tint(d.id);
                    ui.label(RichText::new(widgets::vis(&d.name)).size(15.0).strong().color(p.text));
                    bar(ui, &p, ui.available_width().min(560.0), 8.0, &[(introduced as f32 / n, tint.gamma_multiply(0.55)), (mature as f32 / n, p.success)]);
                    ui.horizontal_wrapped(|ui| {
                        let (level, _, inside) = bucket(dstat.gems);
                        ui.label(RichText::new(trf("{learned} of {total} learned · {passed} passes", &[("learned", introduced.to_string()), ("total", d.cards.len().to_string()), ("passed", dstat.passed.to_string())])).size(12.5).color(p.text_dim));
                        let (g, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        paint_gem(ui.painter(), g.center(), 7.0, p.gem, 1.0);
                        ui.label(RichText::new(trf("{gems} gems · level {level} ({inside}/{size})", &[("gems", dstat.gems.to_string()), ("level", level.to_string()), ("inside", inside.to_string()), ("size", BUCKET_SIZE.to_string())])).size(12.5).color(p.text_dim));
                    });
                    ui.add_space(10.0);
                }
            });
            self.tests_section(ui, &p, &mut retest, &mut goto_tests);
        });
        if let Some(ids) = retest {
            self.start_quiz(super::quiz_view::Retake::Cards(ids, 10));
        } else if goto_tests {
            self.go(super::Screen::Quiz);
        }
    }
}

// ------------------------------------------------------------------------------------------
// test analysis
// ------------------------------------------------------------------------------------------

fn score_color(p: &Palette, score: u32) -> egui::Color32 {
    if score >= 75 {
        p.success
    } else if score >= 50 {
        p.warn
    } else {
        p.danger
    }
}

fn score_chart(ui: &mut Ui, p: &Palette, data: &[(i64, u32)]) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
    let painter = ui.painter();
    let slot = w / data.len().max(1) as f32;
    let bar_w = (slot * 0.6).min(34.0);
    let (base_y, top) = (rect.bottom() - 22.0, rect.top() + 16.0);
    painter.line_segment([Pos2::new(rect.left(), base_y), Pos2::new(rect.right(), base_y)], Stroke::new(1.0_f32, p.border));
    for (i, (_, score)) in data.iter().enumerate() {
        let cx = rect.left() + slot * (i as f32 + 0.5);
        let bh = ((base_y - top) * (*score as f32 / 100.0)).max(3.0);
        let r = Rect::from_min_max(Pos2::new(cx - bar_w / 2.0, base_y - bh), Pos2::new(cx + bar_w / 2.0, base_y));
        painter.rect_filled(r, CornerRadius::same(4), score_color(p, *score));
        painter.text(Pos2::new(cx, r.top() - 3.0), Align2::CENTER_BOTTOM, format!("{score}"), FontId::proportional(11.0), p.text_dim);
        if slot >= 26.0 || i % 2 == 0 {
            painter.text(Pos2::new(cx, base_y + 4.0), Align2::CENTER_TOP, (i + 1).to_string(), FontId::proportional(11.0), p.text_dim);
        }
    }
}

fn insight_text(i: &Insight) -> String {
    match i {
        Insight::NotEnoughData => trl("Take at least two tests and smart insights about your results will appear here."),
        Insight::Improving { delta } => trfl("Your latest tests are better than the ones before: +{delta} points.", &[("delta", delta.to_string())]),
        Insight::Declining { delta } => trfl("Your latest tests scored {delta} points lower than the ones before. A short review session may help.", &[("delta", delta.to_string())]),
        Insight::WeakestDeck { title, avg } => trfl("Your weakest deck in tests is \"{deck}\" ({avg}% average).", &[("deck", title.clone()), ("avg", avg.to_string())]),
        Insight::DirectionGap { stronger: Side::Front, gap } => trfl("You recall meanings from terms better than terms from meanings ({gap} points difference).", &[("gap", gap.to_string())]),
        Insight::DirectionGap { stronger: Side::Back, gap } => trfl("You recall terms from meanings better than meanings from terms ({gap} points difference).", &[("gap", gap.to_string())]),
        Insight::RepeatMisses { count } => trfl("{n} flashcard(s) were missed again and again - they are your priority.", &[("n", count.to_string())]),
        Insight::Slow { secs } => trfl("You need about {secs} seconds per answer; slow answers often mark shaky knowledge.", &[("secs", secs.to_string())]),
    }
}

fn short(s: &str, max: usize) -> String {
    let t = plain(s);
    let t = if t.is_empty() { tr("(picture or sound)") } else { t };
    if t.chars().count() > max {
        let mut c: String = t.chars().take(max).collect();
        c.push('…');
        c
    } else {
        t
    }
}

impl FunkiApp {
    fn tests_section(&self, ui: &mut Ui, p: &Palette, retest: &mut Option<Vec<Uuid>>, goto_tests: &mut bool) {
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Test results")).size(22.0).strong().color(p.text));
        ui.add_space(8.0);
        let Some(o) = self.tests.overall() else {
            empty_state(ui, p, &tr("No tests taken yet."), &trl("Take a test in the Tests tab and a detailed analysis of your results will appear here."));
            if button(ui, p, Kind::Primary, &tr("Go to Tests")).clicked() {
                *goto_tests = true;
            }
            return;
        };

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            tile(ui, p, o.tests.to_string(), &tr("tests taken"));
            tile(ui, p, format!("{}%", o.avg), &tr("average score"));
            tile(ui, p, format!("{}%", o.best), &tr("best score"));
            tile(ui, p, o.questions.to_string(), &tr("questions asked"));
            if let Some(secs) = self.tests.avg_seconds_per_question() {
                tile(ui, p, trf("{n} s", &[("n", secs.to_string())]), &tr("time per answer"));
            }
        });
        ui.add_space(14.0);

        section(ui, p, &tr("Score trend (last tests)"), |ui| {
            score_chart(ui, p, &self.tests.trend(12));
        });

        section(ui, p, &tr("Insights"), |ui| {
            for ins in self.tests.insights() {
                ui.horizontal_top(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, p.accent);
                    ui.vertical(|ui| widgets::block(ui, &insight_text(&ins), 14.0, p.text, false));
                });
                ui.add_space(4.0);
            }
        });

        let mut tests = self.tests.hardest_tests(5, 5);
        if tests.is_empty() {
            tests = self.tests.hardest_tests(5, 1);
        }
        section(ui, p, &tr("Hardest tests"), |ui| {
            widgets::block(ui, &trl("Your lowest-scoring tests."), 12.5, p.text_dim, false);
            ui.add_space(4.0);
            for r in tests {
                ui.horizontal_wrapped(|ui| {
                    chip(ui, score_color(p, r.score()), &format!("{}%", r.score()));
                    let title = if r.deck.is_none() { tr(&r.title) } else { vis(&r.title) };
                    ui.label(RichText::new(format!("{title}  ·  {}/{}  ·  {}", r.correct, r.total, fmt_date(r.ts))).size(13.0).color(p.text_dim));
                });
            }
        });

        // difficult flashcards: a flashcard is its front and back together
        let all = self.tests.difficult_cards(usize::MAX);
        let wanted: HashSet<Uuid> = all.iter().map(|c| c.card).collect();
        let mut lookup: HashMap<Uuid, (&str, &crate::model::Card)> = HashMap::new();
        for d in &self.decks {
            for c in &d.cards {
                if wanted.contains(&c.id) {
                    lookup.insert(c.id, (d.name.as_str(), c));
                }
            }
        }
        let top: Vec<_> = all.iter().filter(|c| lookup.contains_key(&c.card)).take(10).collect();
        section(ui, p, &tr("Top 10 difficult flashcards"), |ui| {
            widgets::block(ui, &trl("A flashcard counts front and back together. Ranking uses how often you missed it in tests, weighted by how often it was asked."), 12.5, p.text_dim, false);
            ui.add_space(6.0);
            if top.is_empty() {
                ui.label(RichText::new(tr("No missed flashcards yet - great!")).color(p.success));
            }
            for (rank, cd) in top.iter().enumerate() {
                let Some((deck_name, card)) = lookup.get(&cd.card) else { continue };
                Frame::new()
                    .fill(p.surface_hover.gamma_multiply(0.6))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("#{}", rank + 1)).strong().color(p.text_dim));
                            ui.label(RichText::new(vis(&short(&card.front, 70))).size(15.0).strong().color(p.front));
                            ui.label(RichText::new("·").color(p.text_dim));
                            ui.label(RichText::new(vis(&short(&card.back, 70))).size(15.0).color(p.back));
                        });
                        bar(ui, p, ui.available_width().min(240.0), 6.0, &[(cd.miss_pct as f32 / 100.0, p.danger)]);
                        ui.label(RichText::new(trf("Missed {m} of {a} ({pct}%)", &[("m", cd.misses.to_string()), ("a", cd.attempts.to_string()), ("pct", cd.miss_pct.to_string())])).size(12.5).color(p.danger));
                        ui.label(RichText::new(trf("{deck} · last tested {date}", &[("deck", vis(deck_name)), ("date", fmt_date(cd.last_ts))])).size(12.0).color(p.text_dim));
                    });
                ui.add_space(6.0);
            }
            if !top.is_empty() && button(ui, p, Kind::Primary, &tr("Retest these cards")).clicked() {
                *retest = Some(top.iter().map(|c| c.card).collect());
            }
        });

        section(ui, p, &tr("Accuracy by direction"), |ui| {
            let (f, b) = self.tests.direction_accuracy();
            for (label, (ok, n), color) in [(tr("Term to meaning"), f, p.front), (tr("Meaning to term"), b, p.back)] {
                let pct = crate::quiz::pct(ok, n);
                ui.label(RichText::new(trf("{label}: {pct}% of {n} answers correct", &[("label", label), ("pct", pct.to_string()), ("n", n.to_string())])).size(13.5).color(p.text));
                bar(ui, p, ui.available_width().min(420.0), 8.0, &[(if n == 0 { 0.0 } else { pct as f32 / 100.0 }, color)]);
                ui.add_space(6.0);
            }
        });

        let decks = self.tests.deck_scores();
        if !decks.is_empty() {
            section(ui, p, &tr("Test results by deck"), |ui| {
                for d in decks {
                    ui.label(RichText::new(vis(&d.title)).size(14.5).strong().color(p.text));
                    bar(ui, p, ui.available_width().min(420.0), 8.0, &[(d.avg as f32 / 100.0, score_color(p, d.avg))]);
                    ui.label(RichText::new(trf("{avg}% average · {tests} test(s)", &[("avg", d.avg.to_string()), ("tests", d.tests.to_string())])).size(12.5).color(p.text_dim));
                    ui.add_space(8.0);
                }
            });
        }
    }
}
