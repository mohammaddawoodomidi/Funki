// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Retention tab: every card you have learned, from any deck, ready for a quick random check.

use super::exam::{self, RunKind};
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, Screen, icons};
use eframe::egui::{self, Color32, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use funki::core::model::now_ms;
use funki::core::quiz::AnswerStyle;
use funki::core::retention::{self, Overview, Pick, RETENTION_DECK};
use std::collections::HashSet;

/// What the tab shows, worked out again only when the library or the minute changes.
#[derive(Default)]
pub struct Cache {
    key: Option<(u64, i64, Option<u64>)>,
    overview: Overview,
    /// Retention checks in the last 30 days: (answers, right answers).
    month: (usize, usize),
    /// Scores of the latest checks, oldest first.
    scores: Vec<f32>,
    /// Why the last start did not happen, if it did not.
    notice: Option<String>,
}

fn refresh(app: &mut App) {
    let now = now_ms();
    let key = (app.lib.revision, now / 60_000, app.quiz.ret_deck);
    if app.retention.key == Some(key) {
        return;
    }
    let mut checks: Vec<(i64, f32)> = app.lib.tests.iter().filter(|r| r.deck == RETENTION_DECK).filter_map(|r| r.score().map(|s| (r.finished_ms, s))).collect();
    checks.sort_by_key(|c| c.0);
    app.retention = Cache {
        notice: app.retention.notice.take(),
        key: Some(key),
        overview: app.lib.retention_overview(app.quiz.ret_deck, now),
        month: app.lib.retention_accuracy(now, 30),
        scores: checks.iter().rev().take(14).rev().map(|c| c.1).collect(),
    };
}

/// A card chosen for a check, as the ids to ask.
fn choose(app: &App, kind: RunKind) -> HashSet<u64> {
    let cards = app.lib.retention_cards(app.quiz.ret_deck);
    let (count, mode) = match kind {
        RunKind::Quick => (retention::QUICK, Pick::Random),
        RunKind::Fading => (retention::QUICK, Pick::Fading),
        RunKind::Survival => (retention::SURVIVAL_MAX, Pick::Random),
    };
    let mut rng = funki::core::quiz::Rng::from_entropy();
    retention::pick(&cards, count, mode, now_ms(), &mut rng).into_iter().collect()
}

pub fn show(app: &mut App, ui: &mut Ui) {
    refresh(app);
    if let Some(n) = app.quiz.take_notice() {
        app.retention.notice = Some(n);
    }
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let o = app.retention.overview;
    let mut start: Option<RunKind> = None;
    let mut go_learn = false;
    let mut acts = exam::SetupActs::default();
    let max_w = if ui.available_width() >= 960.0 { 1000.0 } else { 760.0 };
    widgets::centered_column(ui, max_w, |ui| {
        ScrollArea::vertical().id_salt("retention-page").auto_shrink([false, false]).show(ui, |ui| {
            App::flow(app.rtl, ui, |ui| {
                ui.label(bold_text(t("nav.retention"), 28.0));
                ui.add(egui::Label::new(RichText::new(t("ret.subtitle")).color(pal.muted)).wrap());
                ui.add_space(10.0);
                if o.total == 0 || o.learned == 0 {
                    empty(app, ui, o, &mut go_learn);
                } else {
                    overview_card(app, ui, o);
                    ui.add_space(16.0);
                    ui.label(bold_text(t("ret.checks_title"), 22.0));
                    ui.add_space(6.0);
                    tiles(app, ui, o, &mut start);
                    ui.add_space(10.0);
                    options(app, ui);
                    if let Some(notice) = &app.retention.notice {
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new(notice).color(pal.repeat)).wrap());
                    }
                    ui.add_space(12.0);
                    month_card(app, ui);
                }
                if o.total > 0 {
                    // Custom tests and exams live under the quick checks, in the same tab.
                    ui.add_space(22.0);
                    ui.separator();
                    ui.add_space(14.0);
                    exam::setup_body(app, ui, &mut acts);
                }
                ui.add_space(20.0);
            });
        });
    });
    if go_learn {
        app.screen = Screen::Decks;
    }
    if let Some(kind) = start {
        app.retention.notice = None;
        let ids = choose(app, kind);
        exam::start_retention(app, kind, ids, &ctx);
        return;
    }
    exam::apply_setup(app, acts, &ctx);
}

fn empty(app: &mut App, ui: &mut Ui, o: Overview, go_learn: &mut bool) {
    let pal = app.pal;
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(20).inner_margin(Margin::same(28)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(icons::SPROUT).font(egui::FontId::new(44.0, super::theme::icons())).color(pal.pass));
            ui.add_space(6.0);
            ui.label(bold_text(t(if o.total == 0 { "ret.no_cards" } else { "ret.none_yet" }), 20.0));
            ui.add(egui::Label::new(RichText::new(t("ret.none_body")).color(pal.muted)).wrap());
            ui.add_space(8.0);
            if widgets::primary(ui, &pal, icons::LAYERS, t("nav.learn")).clicked() {
                *go_learn = true;
            }
        });
    });
}

fn overview_card(app: &mut App, ui: &mut Ui, o: Overview) {
    let pal = app.pal;
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(20).inner_margin(Margin::same(20)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        App::flow(app.rtl, ui, |ui| {
            let stacked = ui.available_width() < 520.0;
            let fraction = if o.total == 0 { 0.0 } else { o.learned as f32 / o.total as f32 };
            let ring = |ui: &mut Ui| {
                widgets::score_ring(ui, 120.0, fraction, pal.accent, pal.raised, &format!("{}%", (fraction * 100.0).floor() as u32), 28.0, pal.accent_text);
            };
            let numbers = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add(egui::Label::new(bold_text(tf("ret.learned_of", &[&o.learned, &o.total]), 22.0)).wrap());
                ui.add(egui::Label::new(RichText::new(tf("ret.left", &[&o.left()])).color(pal.muted)).wrap());
                ui.add_space(6.0);
                memory_bar(ui, &pal, o);
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    widgets::chip_with_icon(ui, icons::SHIELD_CHECK, &tf("ret.solid", &[&o.solid]), pal.pass, pal.pass_soft);
                    widgets::chip_with_icon(ui, icons::HOURGLASS, &tf("ret.fading", &[&o.fading]), pal.repeat, pal.repeat_soft);
                    widgets::chip_with_icon(ui, icons::SPROUT, &tf("ret.fresh", &[&o.fresh]), pal.accent_text, pal.accent_soft);
                });
            };
            if stacked {
                ui.vertical_centered(ring);
                ui.add_space(8.0);
                App::flow(app.rtl, ui, numbers);
            } else {
                let layout = if app.rtl { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
                let size = vec2(ui.available_width(), 124.0);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ring(ui);
                    ui.add_space(18.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        App::flow(app.rtl, ui, numbers);
                    });
                });
            }
        });
    });
}

/// One bar for every card: solid, fading, not yet checked, and not yet learned.
fn memory_bar(ui: &mut Ui, pal: &super::theme::Palette, o: Overview) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    ui.painter().rect_filled(rect, 7, pal.raised);
    let total = o.total.max(1) as f32;
    let parts = [(o.solid, pal.pass), (o.fading, pal.repeat), (o.fresh, pal.accent)];
    let mut x = rect.left();
    // Segments are clipped to the rounded bar, so the ends stay round.
    let painter = ui.painter().with_clip_rect(rect);
    for (count, color) in parts {
        let w = rect.width() * count as f32 / total;
        if w >= 0.5 {
            painter.rect_filled(egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, rect.height())), 0, color);
            x += w;
        }
    }
    // Rounded ends over the clipped segments.
    let outline = Stroke::new(3.0, pal.surface);
    ui.painter().rect_stroke(rect.expand(1.5), 8, outline, egui::StrokeKind::Outside);
    response.on_hover_text(tf("ret.learned_of", &[&o.learned, &o.total]));
}

fn tiles(app: &mut App, ui: &mut Ui, o: Overview, start: &mut Option<RunKind>) {
    let pal = app.pal;
    let enough = o.learned >= 2;
    let best = app.lib.progress.best_run;
    let list: [(RunKind, &'static str, &'static str, String, bool, Color32); 3] = [
        (RunKind::Quick, icons::DICES, "ret.quick", tf("ret.quick_body", &[&retention::QUICK.min(o.learned)]), enough, pal.accent),
        (RunKind::Fading, icons::HOURGLASS, "ret.fading_run", if o.fading == 0 { t("ret.fading_none").to_owned() } else { tf("ret.fading_body", &[&o.fading]) }, o.fading >= 1 && o.learned >= 2, pal.repeat),
        (RunKind::Survival, icons::HEART, "ret.survival", if best > 0 { tf("ret.survival_best", &[&best]) } else { t("ret.survival_body").to_owned() }, enough, pal.pass),
    ];
    let wide = ui.available_width() >= 640.0;
    let gap = 12.0;
    let width = if wide { (ui.available_width() - gap * 2.0) / 3.0 } else { ui.available_width() };
    let mut draw = |ui: &mut Ui, (kind, glyph, title, body, on, color): (RunKind, &'static str, &'static str, String, bool, Color32)| {
        let h = if wide { 132.0 } else { 84.0 };
        let (rect, r) = ui.allocate_exact_size(vec2(width, h), if on { Sense::click() } else { Sense::hover() });
        let hot = on && r.hovered();
        ui.painter().rect_filled(rect, 18, if on { pal.surface } else { pal.raised });
        ui.painter().rect_stroke(rect, 18, Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { color } else { pal.border }), egui::StrokeKind::Inside);
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fade = if on { 1.0 } else { 0.5 };
        let badge = egui::pos2(rect.left() + 34.0, rect.top() + if wide { 36.0 } else { rect.height() / 2.0 });
        ui.painter().circle_filled(badge, 22.0, color.gamma_multiply(0.16 * fade));
        ui.painter().text(badge, egui::Align2::CENTER_CENTER, glyph, egui::FontId::new(22.0, super::theme::icons()), color.gamma_multiply(fade));
        let text_x = if wide { rect.left() + 18.0 } else { rect.left() + 68.0 };
        let top = if wide { rect.top() + 70.0 } else { rect.top() + 16.0 };
        ui.painter().text(egui::pos2(text_x, top), egui::Align2::LEFT_TOP, t(title), egui::FontId::new(17.0, super::theme::bold()), pal.text.gamma_multiply(fade));
        let job = {
            let mut job = egui::text::LayoutJob::simple(body, egui::FontId::proportional(13.0), pal.muted, rect.right() - text_x - 14.0);
            job.wrap.max_rows = 2;
            job.wrap.break_anywhere = false;
            job
        };
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(egui::pos2(text_x, top + 24.0), galley, pal.muted);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, t(title)));
        if on && r.clicked() {
            *start = Some(kind);
        }
    };
    if wide {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for tile in list {
                draw(ui, tile);
            }
        });
    } else {
        for tile in list {
            draw(ui, tile);
            ui.add_space(8.0);
        }
    }
}

fn options(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t("test.answer_by")).color(pal.muted).size(13.0));
        for (style, glyph, key) in [(AnswerStyle::Choose, icons::LIST_CHECKS, "test.by_choose"), (AnswerStyle::Type, icons::KEYBOARD, "test.by_type"), (AnswerStyle::Mixed, icons::SHUFFLE, "test.by_mixed")] {
            let on = app.quiz.ret_style == style;
            if widgets::choice(ui, &pal, widgets::icon_label(glyph, t(key), 14.0, if on { pal.accent_text } else { pal.text }), on).clicked() {
                app.quiz.ret_style = style;
            }
        }
    });
    if app.lib.decks.len() > 1 {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t("test.deck")).color(pal.muted).size(13.0));
            let shown = app.quiz.ret_deck.and_then(|d| app.lib.deck(d)).map_or_else(|| t("test.all_decks").to_owned(), |d| d.name.clone());
            egui::ComboBox::from_id_salt("ret-deck").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut app.quiz.ret_deck, None, t("test.all_decks"));
                for d in &app.lib.decks {
                    ui.selectable_value(&mut app.quiz.ret_deck, Some(d.id), &d.name);
                }
            });
        });
    }
}

fn month_card(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let (n, ok) = app.retention.month;
    if n == 0 {
        return;
    }
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.0, pal.border)).corner_radius(18).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        App::flow(app.rtl, ui, |ui| {
            let rate = ok as f32 / n as f32;
            ui.add(egui::Label::new(bold_text(tf("ret.month", &[&((rate * 100.0).round() as u32), &n]), 16.0)).wrap());
            ui.add_space(4.0);
            widgets::progress_bar(ui, rate, 8.0, pal.pass, pal.raised);
            if app.retention.scores.len() >= 2 {
                ui.add_space(6.0);
                widgets::sparkline(ui, &app.retention.scores, 52.0, pal.accent, pal.raised, app.rtl);
            }
        });
    });
}
