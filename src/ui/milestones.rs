// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The milestone card (Statistics tab) and the dialogs that go with it.

use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{icons, App};
use eframe::egui::{self, Frame, Margin, RichText, Stroke, Ui};
use funki::core::milestones::{self, THRESHOLDS};
use funki::core::stats;

const NAMES: [&str; 5] = ["milestone.label0", "milestone.label1", "milestone.label2", "milestone.label3", "milestone.label4"];

pub fn name(label: usize) -> &'static str {
    t(NAMES[label.min(NAMES.len() - 1)])
}

fn thousands(n: u32) -> String {
    if n >= 1000 { format!("{},{:03}", n / 1000, n % 1000) } else { n.to_string() }
}

pub fn card(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let count = app.lib.milestones.count();
    let earned = milestones::label_for(count);
    let mut reset = false;
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.5, super::theme::mix(pal.border, pal.edge, 0.6))).corner_radius(18).inner_margin(Margin::same(18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        App::flow(app.rtl, ui, |ui| {
            // Side by side while the title and the button both fit; one above the other when the
            // card is narrow, so the title is never squeezed down to a few letters.
            if ui.available_width() < 420.0 {
                ui.add(egui::Label::new(bold_text(t("milestone.title"), 20.0)).wrap());
                if count > 0 {
                    ui.add_space(4.0);
                    if widgets::ghost(ui, &pal, icons::ROTATE_CCW, t("milestone.reset")).clicked() {
                        reset = true;
                    }
                }
            } else {
                App::sides(
                    app.rtl,
                    ui,
                    |ui| {
                        ui.label(bold_text(t("milestone.title"), 20.0));
                    },
                    |ui| {
                        if count > 0 && widgets::ghost(ui, &pal, icons::ROTATE_CCW, t("milestone.reset")).clicked() {
                            reset = true;
                        }
                    },
                );
            }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(bold_text(tf("milestone.learned", &[&thousands(count)]), 17.0).color(pal.text));
                if let Some(i) = earned {
                    widgets::chip_with_icon(ui, icons::AWARD, name(i), pal.accent_text, pal.accent_soft);
                }
            });
            match milestones::next_label(count) {
                Some((i, left)) => {
                    let from = if i == 0 { 0 } else { THRESHOLDS[i - 1] };
                    let fraction = (count - from) as f32 / (THRESHOLDS[i] - from) as f32;
                    ui.add_space(4.0);
                    widgets::progress_bar(ui, fraction.clamp(0.0, 1.0), 10.0, pal.accent, pal.raised);
                    let text = if earned.is_none() && count == 0 { t("milestone.none").to_owned() } else { tf("milestone.next", &[&thousands(left), &name(i)]) };
                    ui.add(egui::Label::new(RichText::new(text).color(pal.muted).size(13.5)).wrap());
                }
                None => {
                    ui.add(egui::Label::new(RichText::new(t("milestone.top")).color(pal.pass).size(14.0)).wrap());
                }
            }
            ui.add_space(6.0);
            // A grid of equal badges: as many per row as keep each one wide enough to read.
            let gap = 8.0;
            let width = ui.available_width();
            let per_row = [5usize, 3, 2].into_iter().find(|&n| (width - gap * (n as f32 - 1.0)) / n as f32 >= 170.0).unwrap_or(1);
            let badge_w = ((width - gap * (per_row as f32 - 1.0)) / per_row as f32).floor();
            for row in THRESHOLDS.chunks(per_row).enumerate() {
                let (r, chunk) = row;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (k, &need) in chunk.iter().enumerate() {
                        let i = r * per_row + k;
                        let on = earned.is_some_and(|e| i <= e);
                        let (fill, edge, fg) = if on { (pal.accent_soft, pal.accent, pal.accent_text) } else { (pal.surface, pal.edge, pal.muted) };
                        Frame::new().fill(fill).stroke(Stroke::new(if on { 1.5 } else { 1.0 }, edge)).corner_radius(12).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                            ui.set_width(badge_w - 25.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.add(egui::Label::new(widgets::icon_label(icons::AWARD, name(i), 13.5, fg)).wrap());
                                ui.label(RichText::new(thousands(need)).color(fg).size(12.0));
                            });
                        });
                    }
                });
            }
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(t("milestone.rules")).color(pal.muted).size(12.5)).wrap());
            let day = stats::today();
            let seconds = app.lib.progress.activity.get(&day).map_or(0, |a| a.seconds);
            ui.label(RichText::new(tf("milestone.today", &[&app.lib.milestones.credited_on(day), &milestones::Milestones::allowed_today(seconds)])).color(pal.muted).size(12.5));
        });
    });
    if reset {
        app.dialog = Some(super::Dialog::ResetMilestones);
    }
}
