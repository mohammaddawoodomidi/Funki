//! Statistics: totals, streak, a 14-day activity chart, card maturity and per-deck progress.

use super::widgets::{self, bar, card_frame, paint_gem, section};
use super::FunkiApp;
use crate::i18n::{tr, trf, trl};
use crate::model::{self, DayNum};
use crate::stats::{bucket, BUCKET_SIZE};
use crate::theme::{self, Palette};
use chrono::Datelike;
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui};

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
        let today_stat = self.stats.day(today);
        let streak = self.stats.streak(today);

        widgets::page_title(ui, &p, &tr("Statistics"), &trl("How your studying is going."));
        ui.add_space(12.0);
        egui::ScrollArea::vertical().id_salt("stats_scroll").auto_shrink([false, false]).show(ui, |ui| {
            if total == 0 && self.stats.total_passed() == 0 {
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
        });
    }
}
