// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Browsing and editing the cards of one deck.

use super::dialogs::{CardEditor, Dialog, Viewer};
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, Screen, Undo, icons};
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, Ui, UiBuilder, vec2};
use funki::core::html;
use funki::core::library::StudyScope;
use std::collections::HashSet;

const ROW_HEIGHT: f32 = 76.0;

#[derive(Default)]
pub struct State {
    query: String,
    pub selected: HashSet<u64>,
    /// (query, library revision, deck) the positions were computed for.
    key: Option<(String, u64, u64)>,
    /// (deck index, card index) of every matching card.
    found: Vec<(usize, usize)>,
}

fn refresh(app: &mut App, deck: u64) {
    let key = (app.browse.query.clone(), app.lib.revision, deck);
    if app.browse.key.as_ref() == Some(&key) {
        return;
    }
    let tree: HashSet<u64> = app.lib.tree_ids(deck).into_iter().collect();
    let needle = app.browse.query.trim().to_lowercase();
    let mut found = Vec::new();
    for (d, dk) in app.lib.decks.iter().enumerate().filter(|(_, d)| tree.contains(&d.id)) {
        for (c, card) in dk.cards.iter().enumerate() {
            let hit = needle.is_empty()
                || html::plain_text(&card.front).to_lowercase().contains(&needle)
                || html::plain_text(&card.back).to_lowercase().contains(&needle)
                || card.tags.iter().any(|tag| tag.to_lowercase().contains(&needle));
            if hit {
                found.push((d, c));
            }
        }
    }
    app.browse.found = found;
    app.browse.key = Some(key);
}

pub fn show(app: &mut App, ui: &mut Ui, deck: u64) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let Some(name) = app.lib.deck(deck).map(|d| d.short_name().to_owned()) else {
        app.screen = Screen::Decks;
        return;
    };
    refresh(app, deck);
    let mut back = false;
    let mut study = false;
    let mut add = false;
    let mut more: Option<u8> = None;
    widgets::centered_column(ui, 900.0, |ui| {
        App::flow(app.rtl, ui, |ui| {
            let start = |ui: &mut Ui| {
                if widgets::icon_button(ui, &pal, if app.rtl { icons::ARROW_RIGHT } else { icons::ARROW_LEFT }, t("act.back")).clicked() {
                    back = true;
                }
                ui.add(egui::Label::new(bold_text(&name, 26.0)).truncate());
            };
            let end = |ui: &mut Ui| {
                if widgets::primary(ui, &pal, icons::PLUS, t("deck.add_card")).clicked() {
                    add = true;
                }
                ui.menu_button(widgets::icon_text(icons::ELLIPSIS, 18.0), |ui| {
                    ui.set_min_width(190.0);
                    for (glyph, key, id) in [(icons::LIST_CHECKS, "deck.test", 1u8), (icons::ROTATE_CCW, "reset.button", 2u8)] {
                        if ui.add(egui::Button::new(widgets::icon_label(glyph, t(key), 15.0, pal.text)).frame(false).min_size(vec2(ui.available_width(), 32.0))).clicked() {
                            more = Some(id);
                            ui.close();
                        }
                    }
                });
                if !app.compact && widgets::soft(ui, &pal, icons::PLAY, t("deck.study")).clicked() {
                    study = true;
                }
            };
            App::sides(app.rtl, ui, start, end);
            if app.compact {
                if widgets::soft(ui, &pal, icons::PLAY, t("deck.study")).clicked() {
                    study = true;
                }
            }
            let (seconds, completed) = app.lib.deck_time(deck);
            if seconds > 0 {
                ui.horizontal_wrapped(|ui| {
                    widgets::chip_with_icon(ui, icons::CLOCK, &format!("{}: {}", t("time.practised"), widgets::duration(seconds)), pal.muted, pal.raised);
                    if let Some(done) = completed {
                        widgets::chip_with_icon(ui, icons::TROPHY, &super::i18n::tf("time.completed", &[&widgets::duration(done)]), pal.pass, pal.pass_soft);
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.browse.query)
                        .hint_text(widgets::icon_label(icons::SEARCH, t("browse.search"), 14.0, pal.muted))
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(12, 9)),
                );
            });
            selection_bar(app, ui, deck);
        });
    });

    // The list fills the rest of the page and scrolls by itself.
    let count = app.browse.found.len();
    let mut action: Option<(Row, u64)> = None;
    if count == 0 {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            let message = if app.browse.query.trim().is_empty() { t("browse.empty") } else { t("browse.no_match") };
            ui.label(RichText::new(message).color(pal.muted));
        });
    } else {
        ScrollArea::vertical().id_salt(("browse-list", deck)).auto_shrink([false, false]).show_rows(ui, ROW_HEIGHT + 8.0, count, |ui, range| {
            widgets::centered_column(ui, 900.0, |ui| {
                for i in range {
                    let (d, c) = app.browse.found[i];
                    let Some(deck_ref) = app.lib.decks.get(d) else { continue };
                    let Some(card) = deck_ref.cards.get(c) else { continue };
                    let selected = app.browse.selected.contains(&card.id);
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
                    let hot = response.hovered() || selected;
                    ui.painter().rect_filled(rect, 14, if selected { pal.accent_soft } else { pal.surface });
                    ui.painter().rect_stroke(rect, 14, egui::Stroke::new(1.0, if hot { pal.accent } else { pal.border }), egui::StrokeKind::Inside);
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("view.open")));
                    if response.clicked() {
                        action = Some((Row::View(i), card.id));
                    }
                    let inner_rect = rect.shrink2(vec2(10.0, 8.0));
                    let buttons_w = 3.0 * 40.0 + 2.0 * 4.0;
                    let (text_rect, button_rect) = if app.rtl {
                        (
                            egui::Rect::from_min_max(egui::pos2(inner_rect.left() + buttons_w + 8.0, inner_rect.top()), inner_rect.max),
                            egui::Rect::from_min_size(inner_rect.min, vec2(buttons_w, inner_rect.height())),
                        )
                    } else {
                        (
                            egui::Rect::from_min_max(inner_rect.min, egui::pos2(inner_rect.right() - buttons_w - 8.0, inner_rect.bottom())),
                            egui::Rect::from_min_max(egui::pos2(inner_rect.right() - buttons_w, inner_rect.top()), inner_rect.max),
                        )
                    };
                    let dir = |rtl: bool| if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
                    // Text: the term on a sky-blue strip, the meaning on a butter-yellow strip.
                    let mut text = ui.new_child(UiBuilder::new().max_rect(text_rect).layout(dir(app.rtl)));
                    let mut tick = selected;
                    if super::widgets::check(&mut text, &mut tick, "").changed() {
                        action = Some((Row::Toggle, card.id));
                    }
                    text.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let width = ui.available_width();
                        for (fill, edge, body, strong) in [
                            (pal.front, pal.front_edge, html::preview(&card.front), true),
                            (pal.back, pal.back_edge, html::preview(card.shown_back(app.lib.settings.hide_front_echo)), false),
                        ] {
                            egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, edge)).corner_radius(8).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                                let layout = if app.rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
                                ui.allocate_ui_with_layout(vec2(width - 18.0, 20.0), layout, |ui| {
                                    let rich = if strong { bold_text(body, 14.5) } else { RichText::new(body).size(13.5) };
                                    ui.add(egui::Label::new(rich.color(pal.text)).truncate().selectable(false));
                                });
                            });
                        }
                    });
                    let mut buttons = ui.new_child(UiBuilder::new().max_rect(button_rect).layout(dir(app.rtl)));
                    buttons.spacing_mut().item_spacing.x = 4.0;
                    // View, edit, delete; the layout direction mirrors them for right-to-left.
                    let order = [(icons::EYE, t("view.open"), Row::View(i)), (icons::PENCIL, t("act.edit"), Row::Edit), (icons::TRASH_2, t("act.delete"), Row::Delete)];
                    for (glyph, tip, kind) in order {
                        if widgets::icon_button(&mut buttons, &pal, glyph, tip).clicked() {
                            action = Some((kind, card.id));
                        }
                    }
                    ui.add_space(8.0);
                }
            });
        });
    }

    if back {
        app.screen = Screen::Decks;
    }
    if study {
        let scope = if app.lib.study_candidates(deck, StudyScope::NotPassed).is_empty() { StudyScope::All } else { StudyScope::NotPassed };
        let resume = app.lib.progress.sessions.get(&deck).is_some_and(|s| !s.is_finished());
        app.start_study(deck, scope, resume, &ctx);
    }
    if add {
        app.dialog = Some(Dialog::EditCard(Box::new(CardEditor::new(deck))));
    }
    match more {
        Some(1) => {
            app.quiz.select(deck);
            app.screen = Screen::Retention;
        }
        Some(2) => app.dialog = Some(Dialog::ResetDeck(super::dialogs::ResetDialog::new(deck))),
        _ => {}
    }
    if let Some((kind, id)) = action {
        match kind {
            Row::Toggle => {
                if !app.browse.selected.remove(&id) {
                    app.browse.selected.insert(id);
                }
            }
            Row::View(at) => {
                let order: Vec<u64> = app.browse.found.iter().filter_map(|&(d, c)| app.lib.decks.get(d)?.cards.get(c).map(|c| c.id)).collect();
                app.dialog = Some(Dialog::ViewCard(Box::new(Viewer::new(order, at))));
            }
            Row::Edit => {
                if let Some((d, card)) = app.lib.find_card(id) {
                    let editor = CardEditor::edit(d.id, card);
                    app.dialog = Some(Dialog::EditCard(Box::new(editor)));
                }
            }
            Row::Delete => app.dialog = Some(Dialog::DeleteCards(vec![id])),
        }
    }
}

#[derive(Clone, Copy)]
enum Row {
    Toggle,
    View(usize),
    Edit,
    Delete,
}

fn selection_bar(app: &mut App, ui: &mut Ui, deck: u64) {
    let pal = app.pal;
    let n = app.browse.selected.len();
    if n == 0 {
        return;
    }
    let mut clear = false;
    let mut delete = false;
    let mut mv = false;
    let mut all = false;
    egui::Frame::new().fill(pal.accent_soft).corner_radius(12).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(bold_text(tf("browse.selected", &[&n]), 15.0).color(pal.accent_text));
            if ui.button(t("browse.select_all")).clicked() {
                all = true;
            }
            if widgets::ghost(ui, &pal, icons::MOVE, t("browse.move")).clicked() {
                mv = true;
            }
            if widgets::ghost(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                delete = true;
            }
            if widgets::ghost(ui, &pal, icons::X, t("act.clear")).clicked() {
                clear = true;
            }
        });
    });
    if all {
        let ids: Vec<u64> = app.browse.found.iter().filter_map(|&(d, c)| app.lib.decks.get(d)?.cards.get(c).map(|c| c.id)).collect();
        app.browse.selected.extend(ids);
    }
    if clear {
        app.browse.selected.clear();
    }
    if mv {
        app.dialog = Some(Dialog::MoveCards(app.browse.selected.iter().copied().collect(), deck));
    }
    if delete {
        app.dialog = Some(Dialog::DeleteCards(app.browse.selected.iter().copied().collect()));
    }
}

impl App {
    pub fn delete_cards_now(&mut self, ids: &[u64], ctx: &egui::Context) {
        let set: HashSet<u64> = ids.iter().copied().collect();
        let removed = self.lib.delete_cards(&set);
        for id in ids {
            self.browse.selected.remove(id);
        }
        self.home.rows_revision = u64::MAX;
        let text = tf("browse.deleted", &[&removed.len()]);
        self.say_undo(&text, Undo::Cards(removed), ctx);
    }
}
