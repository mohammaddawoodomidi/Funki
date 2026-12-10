//! The deck library: a responsive grid of fixed-size deck cards (so adding decks can never push
//! content off-screen), with per-deck progress bars and reward counters.

use super::widgets::{self, bar, button, button_ex, empty_state, paint_gem, Kind};
use super::{Dialog, FunkiApp};
use crate::i18n::{tr, trf, trfl, trl};
use crate::model::{self, DayNum, Deck};
use crate::note_cards::fold;
use crate::scheduler::StudyMode;
use crate::stats::{bucket, DeckStat};
use crate::tasks::ExportKind;
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Align, Label, Layout, Pos2, Rect, RichText, Sense, TextEdit, TextWrapMode, Ui, UiBuilder};
use uuid::Uuid;

const CARD_H: f32 = 214.0;
const GAP: f32 = 16.0;

enum Act {
    Open(Uuid),
    Study(Uuid),
    Practice(Uuid),
    Rename(Uuid),
    Reset(Uuid),
    Export(Uuid),
    Delete(Uuid),
}

impl FunkiApp {
    pub(super) fn library_ui(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let today = model::today();
        let busy = self.busy.is_some();
        let total_cards: usize = self.decks.iter().map(|d| d.cards.len()).sum();
        let total_due: usize = self.decks.iter().map(|d| d.stats(today).due).sum();

        let mut want_new = false;
        let mut want_import = false;
        let wide = ui.available_width() > 640.0;
        let sub = if self.decks.is_empty() {
            trl("Nothing here yet")
        } else {
            trfl("{decks} deck(s) · {cards} cards · {due} due today", &[("decks", self.decks.len().to_string()), ("cards", total_cards.to_string()), ("due", total_due.to_string())])
        };
        let buttons = |ui: &mut Ui, want_new: &mut bool, want_import: &mut bool| {
            if button(ui, &p, Kind::Primary, &tr("New deck")).clicked() {
                *want_new = true;
            }
            if button_ex(ui, &p, Kind::Secondary, &tr("Import"), !busy, 0.0).on_hover_text(tr("Anki .apkg / .colpkg, CSV, TSV or text files (Ctrl+O)")).clicked() {
                *want_import = true;
            }
        };
        if wide {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr("Your decks")).size(28.0).strong().color(p.text));
                    widgets::block(ui, &sub, 14.0, p.text_dim, false);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| buttons(ui, &mut want_new, &mut want_import));
            });
        } else {
            ui.label(RichText::new(tr("Your decks")).size(26.0).strong().color(p.text));
            widgets::block(ui, &sub, 13.5, p.text_dim, false);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| buttons(ui, &mut want_new, &mut want_import));
        }
        ui.add_space(14.0);

        let mut act: Option<Act> = None;
        if self.decks.is_empty() {
            empty_state(ui, &p, &tr("No decks yet"), &trl("Create a deck, or import an Anki package (.apkg) or a CSV file. You can also drag files into this window."));
        } else {
            ui.add(TextEdit::singleline(&mut self.library_search).hint_text(tr("Search decks")).desired_width(ui.available_width().min(320.0)));
            ui.add_space(12.0);

            let q = fold(self.library_search.trim());
            let idxs: Vec<usize> = self
                .decks
                .iter()
                .enumerate()
                .filter(|(_, d)| q.is_empty() || fold(&d.name).contains(&q) || fold(&d.description).contains(&q))
                .map(|(i, _)| i)
                .collect();
            if idxs.is_empty() {
                ui.label(RichText::new(tr("No deck matches your search.")).color(p.text_dim));
            }

            let avail = (ui.available_width() - 2.0).max(160.0);
            let cols = (((avail + GAP) / (290.0 + GAP)).floor() as usize).max(1);
            let card_w = ((avail - GAP * (cols as f32 - 1.0)) / cols as f32).max(160.0).min(avail);
            let rows = idxs.len().div_ceil(cols);
            ui.spacing_mut().item_spacing.y = GAP;
            egui::ScrollArea::vertical().id_salt("library_scroll").auto_shrink([false, false]).show_rows(ui, CARD_H, rows, |ui, range| {
                for r in range {
                    let (row_rect, _) = ui.allocate_exact_size(vec2(avail, CARD_H), Sense::hover());
                    for c in 0..cols {
                        let Some(&di) = idxs.get(r * cols + c) else { break };
                        let deck = &self.decks[di];
                        let rect = Rect::from_min_size(Pos2::new(row_rect.left() + c as f32 * (card_w + GAP), row_rect.top()), vec2(card_w, CARD_H));
                        let dstat = self.stats.deck(deck.id);
                        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                            deck_card(ui, &p, deck, &dstat, today, rect, !busy, &mut act);
                        });
                    }
                }
            });
        }

        if want_new {
            self.dialog = Some(Dialog::NewDeck { name: String::new(), desc: String::new(), focus: true });
        }
        if want_import {
            let ctx = ui.ctx().clone();
            self.start_import(&ctx, None);
        }
        match act {
            Some(Act::Open(id)) => self.open_deck(id),
            Some(Act::Study(id)) => self.start_study(id, StudyMode::Due),
            Some(Act::Practice(id)) => self.start_study(id, StudyMode::All),
            Some(Act::Rename(id)) => {
                let name = self.decks.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default();
                self.dialog = Some(Dialog::RenameDeck { id, name, focus: true });
            }
            Some(Act::Reset(id)) => self.dialog = Some(Dialog::ResetDeck { id, gems: false, tests: false }),
            Some(Act::Export(id)) => self.dialog = Some(Dialog::Export { id, kind: ExportKind::Apkg, progress: false }),
            Some(Act::Delete(id)) => self.dialog = Some(Dialog::DeleteDeck(id)),
            None => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn deck_card(ui: &mut Ui, p: &Palette, deck: &Deck, dstat: &DeckStat, today: DayNum, rect: Rect, can_run: bool, act: &mut Option<Act>) {
    let s = deck.stats(today);
    let (introduced, mature) = deck.introduced_mature();
    let total = s.total.max(1) as f32;
    let (learned_f, mature_f) = (introduced as f32 / total, mature as f32 / total);
    let tint = p.deck_tint(deck.id);
    let inner_w = rect.width() - 38.0;

    ui.set_clip_rect(rect);
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_min_size(vec2(inner_w, CARD_H - 38.0));
        ui.set_max_width(inner_w);
        ui.spacing_mut().item_spacing.y = 3.0;
        // soft colour tab identifying the deck
        ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(18.0, 0.0), vec2(36.0, 4.0)), eframe::egui::CornerRadius::same(2), tint);

        let title = Label::new(RichText::new(widgets::vis(&deck.name)).size(18.0).strong().color(p.text)).wrap_mode(TextWrapMode::Truncate).sense(Sense::click());
        if ui.add(title).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *act = Some(Act::Open(deck.id));
        }
        let desc = deck.description.lines().next().unwrap_or("").trim();
        let (desc_text, desc_color) = if desc.is_empty() { (tr("No description"), p.text_dim.gamma_multiply(0.6)) } else { (widgets::vis(desc), p.text_dim) };
        ui.add(Label::new(RichText::new(desc_text).size(13.0).color(desc_color)).wrap_mode(TextWrapMode::Truncate));

        ui.add_space(6.0);
        let line = trf("{new} new · {due} due · {total} cards", &[("new", s.new.to_string()), ("due", s.due.to_string()), ("total", s.total.to_string())]);
        ui.add(Label::new(RichText::new(line).size(12.5).color(if s.due > 0 { p.warn } else { p.text_dim })).wrap_mode(TextWrapMode::Truncate));
        ui.add_space(4.0);
        bar(ui, p, inner_w, 8.0, &[(learned_f, tint.gamma_multiply(0.55)), (mature_f, p.success)]);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let pct = (learned_f * 100.0).round() as u32;
            ui.label(RichText::new(trf("{pct}% learned", &[("pct", pct.to_string())])).size(12.0).color(p.text_dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (level, _, _) = bucket(dstat.gems);
                let txt = if level > 0 { trf("{gems} gems · level {level}", &[("gems", dstat.gems.to_string()), ("level", level.to_string())]) } else { trf("{gems} gems", &[("gems", dstat.gems.to_string())]) };
                ui.label(RichText::new(txt).size(12.0).color(p.text_dim));
                let (gem_rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                paint_gem(ui.painter(), gem_rect.center(), 7.0, p.gem, 1.0);
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if button_ex(ui, p, Kind::Primary, &tr("Study"), can_run && s.due + s.new > 0, 0.0).clicked() {
                *act = Some(Act::Study(deck.id));
            }
            if inner_w >= 235.0 && button(ui, p, Kind::Secondary, &tr("Open")).clicked() {
                *act = Some(Act::Open(deck.id));
            }
            ui.menu_button("…", |ui| {
                if ui.add_enabled(can_run && s.total > 0, egui::Button::new(tr("Practice all cards"))).clicked() {
                    *act = Some(Act::Practice(deck.id));
                }
                if ui.button(tr("Rename")).clicked() {
                    *act = Some(Act::Rename(deck.id));
                }
                if ui.button(tr("Export…")).clicked() {
                    *act = Some(Act::Export(deck.id));
                }
                if ui.add_enabled(s.total > 0, egui::Button::new(tr("Reset progress…"))).clicked() {
                    *act = Some(Act::Reset(deck.id));
                }
                if ui.button(RichText::new(tr("Delete…")).color(p.danger)).clicked() {
                    *act = Some(Act::Delete(deck.id));
                }
            });
        });
    });
}
