//! Modal dialogs: new / rename / delete deck, export options, reset settings.
//! A dialog is taken out of `self.dialog` while it is drawn, so its closures can borrow freely.

use super::notes_view;
use super::widgets::{button, button_ex, field_label, Kind};
use crate::i18n::{tr, trf, trfl, trl};
use crate::note_cards::{fronts_of, norm};
use super::widgets;
use uuid::Uuid;
use super::{Dialog, FunkiApp};
use crate::settings::Settings;
use crate::tasks::ExportKind;
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, TextEdit};

pub(super) enum Outcome {
    Keep,
    Close,
    Confirm,
}

pub(super) fn modal(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    // never wider than the window, so dialogs stay usable when it is resized small
    let width = width.min(ctx.screen_rect().width() - 56.0).max(240.0);
    egui::Modal::new(egui::Id::new(id))
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui);
        })
        .should_close()
}

pub(super) fn title(ui: &mut egui::Ui, p: &theme::Palette, text: &str) {
    ui.label(RichText::new(text).size(22.0).strong().color(p.text));
    ui.add_space(10.0);
}

impl FunkiApp {
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.dialog.take() else { return };
        let p = theme::pal(ctx);
        let mut outcome = Outcome::Keep;

        match &mut dlg {
            Dialog::NewDeck { name, desc, focus } => {
                let ok = !name.trim().is_empty();
                let close = modal(ctx, "dlg_new_deck", 400.0, |ui| {
                    title(ui, &p, &tr("New deck"));
                    field_label(ui, &p, &tr("NAME"));
                    let r = ui.add(TextEdit::singleline(name).hint_text(tr("e.g. Spanish - Unit 1")).desired_width(f32::INFINITY));
                    if *focus {
                        r.request_focus();
                        *focus = false;
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(8.0);
                    field_label(ui, &p, &tr("DESCRIPTION (OPTIONAL)"));
                    ui.add(TextEdit::multiline(desc).desired_rows(3).desired_width(f32::INFINITY));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_ex(ui, &p, Kind::Primary, &tr("Create deck"), ok, 0.0).clicked() || (enter && ok) {
                            outcome = Outcome::Confirm;
                        }
                        if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                            outcome = Outcome::Close;
                        }
                    });
                });
                if close && matches!(outcome, Outcome::Keep) {
                    outcome = Outcome::Close;
                }
            }

            Dialog::RenameDeck { name, focus, .. } => {
                let ok = !name.trim().is_empty();
                let close = modal(ctx, "dlg_rename_deck", 400.0, |ui| {
                    title(ui, &p, &tr("Rename deck"));
                    let r = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if *focus {
                        r.request_focus();
                        *focus = false;
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_ex(ui, &p, Kind::Primary, &tr("Rename"), ok, 0.0).clicked() || (enter && ok) {
                            outcome = Outcome::Confirm;
                        }
                        if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                            outcome = Outcome::Close;
                        }
                    });
                });
                if close && matches!(outcome, Outcome::Keep) {
                    outcome = Outcome::Close;
                }
            }

            Dialog::DeleteDeck(id) => {
                let info = self.decks.iter().find(|d| d.id == *id).map(|d| (d.name.clone(), d.cards.len()));
                match info {
                    None => outcome = Outcome::Close,
                    Some((name, n)) => {
                        let close = modal(ctx, "dlg_delete_deck", 420.0, |ui| {
                            title(ui, &p, &trf("Delete \"{name}\"?", &[("name", name.clone())]));
                            widgets::block(ui, &trfl("{n} card(s) will be removed from Funki. The deck file is moved to the trash folder inside your data folder, so it can still be restored by hand.", &[("n", n.to_string())]), 14.0, p.text_dim, false);
                            ui.add_space(14.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button(ui, &p, Kind::Danger, &tr("Delete deck")).clicked() {
                                    outcome = Outcome::Confirm;
                                }
                                if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                                    outcome = Outcome::Close;
                                }
                            });
                        });
                        if close && matches!(outcome, Outcome::Keep) {
                            outcome = Outcome::Close;
                        }
                    }
                }
            }

            Dialog::Export { kind, progress, .. } => {
                let close = modal(ctx, "dlg_export", 440.0, |ui| {
                    title(ui, &p, &tr("Export deck"));
                    for k in [ExportKind::Apkg, ExportKind::Csv, ExportKind::AnkiText] {
                        ui.radio_value(kind, k, tr(k.label()));
                    }
                    ui.add_space(6.0);
                    let hint = match *kind {
                        ExportKind::Apkg => trl("Opens in Anki, AnkiDroid and AnkiMobile. Images and sounds are included."),
                        ExportKind::Csv => trl("Columns: Front, Back, Tags. Opens in Excel, Numbers and Google Sheets."),
                        ExportKind::AnkiText => trl("Tab-separated text that Anki's File > Import understands."),
                    };
                    widgets::block(ui, &hint, 13.0, p.text_dim, false);
                    if *kind == ExportKind::Apkg {
                        ui.add_space(6.0);
                        ui.checkbox(progress, tr("Include my review progress"));
                    }
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, &p, Kind::Primary, &tr("Choose file…")).clicked() {
                            outcome = Outcome::Confirm;
                        }
                        if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                            outcome = Outcome::Close;
                        }
                    });
                });
                if close && matches!(outcome, Outcome::Keep) {
                    outcome = Outcome::Close;
                }
            }

            Dialog::DeleteNote(id) => {
                let name = self.notes.iter().find(|n| n.id == *id).map(|n| n.display_title());
                match name {
                    None => outcome = Outcome::Close,
                    Some(name) => {
                        let close = modal(ctx, "dlg_delete_note", 420.0, |ui| {
                            title(ui, &p, &trf("Delete \"{name}\"?", &[("name", name.clone())]));
                            widgets::block(ui, &trl("The note file is moved to the trash folder inside your data folder. Flashcards already made from it are not affected."), 14.0, p.text_dim, false);
                            ui.add_space(14.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button(ui, &p, Kind::Danger, &tr("Delete note")).clicked() {
                                    outcome = Outcome::Confirm;
                                }
                                if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                                    outcome = Outcome::Close;
                                }
                            });
                        });
                        if close && matches!(outcome, Outcome::Keep) {
                            outcome = Outcome::Close;
                        }
                    }
                }
            }

            Dialog::CardFromSelection { front, back, deck, new_deck, focus, .. } => {
                let decks: Vec<(Uuid, String)> = self.decks.iter().map(|d| (d.id, d.name.clone())).collect();
                outcome = notes_view::selection_dialog(ctx, &p, &decks, front, back, deck, new_deck, focus);
            }

            Dialog::ExtractCards { items, deck, new_deck, existing, existing_for, .. } => {
                if *existing_for != Some(*deck) {
                    *existing = fronts_of(self.decks.iter().find(|d| Some(d.id) == *deck));
                    *existing_for = Some(*deck);
                    for it in items.iter_mut() {
                        it.checked = !existing.contains(&norm(&it.front));
                    }
                }
                let decks: Vec<(Uuid, String)> = self.decks.iter().map(|d| (d.id, d.name.clone())).collect();
                outcome = notes_view::extract_dialog(ctx, &p, &decks, items, existing, deck, new_deck);
            }

            Dialog::ResetDeck { id, gems, tests } => {
                let info = self.decks.iter().find(|d| d.id == *id).map(|d| (d.name.clone(), d.cards.len()));
                match info {
                    None => outcome = Outcome::Close,
                    Some((name, n)) => {
                        let close = modal(ctx, "dlg_reset_deck", 440.0, |ui| {
                            title(ui, &p, &tr("Reset deck progress?"));
                            widgets::block(ui, &trfl("Every one of the {n} cards of \"{name}\" becomes new again and all review dates are cleared. The cards themselves are kept. This cannot be undone.", &[("n", n.to_string()), ("name", name.clone())]), 14.0, p.text_dim, false);
                            ui.add_space(8.0);
                            ui.checkbox(gems, tr("Also reset this deck's gems and study statistics"));
                            ui.checkbox(tests, tr("Also delete this deck's test history"));
                            ui.add_space(14.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button(ui, &p, Kind::Danger, &tr("Reset deck")).clicked() {
                                    outcome = Outcome::Confirm;
                                }
                                if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                                    outcome = Outcome::Close;
                                }
                            });
                        });
                        if close && matches!(outcome, Outcome::Keep) {
                            outcome = Outcome::Close;
                        }
                    }
                }
            }

            Dialog::ResetSettings => {
                let close = modal(ctx, "dlg_reset", 420.0, |ui| {
                    title(ui, &p, &tr("Reset settings?"));
                    widgets::block(ui, &trl("Theme, size and study options return to their defaults. Your decks and notes are not touched."), 14.0, p.text_dim, false);
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, &p, Kind::Danger, &tr("Reset")).clicked() {
                            outcome = Outcome::Confirm;
                        }
                        if button(ui, &p, Kind::Ghost, &tr("Cancel")).clicked() {
                            outcome = Outcome::Close;
                        }
                    });
                });
                if close && matches!(outcome, Outcome::Keep) {
                    outcome = Outcome::Close;
                }
            }
        }

        match outcome {
            Outcome::Keep => self.dialog = Some(dlg),
            Outcome::Close => {}
            Outcome::Confirm => self.confirm_dialog(ctx, dlg),
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, dlg: Dialog) {
        match dlg {
            Dialog::NewDeck { name, desc, .. } => {
                let id = self.create_deck(&name, &desc);
                self.open_deck(id);
            }
            Dialog::RenameDeck { id, name, .. } => self.rename_deck(id, &name),
            Dialog::DeleteDeck(id) => self.delete_deck(id),
            Dialog::Export { id, kind, progress } => self.start_export(ctx, id, kind, progress),
            Dialog::DeleteNote(id) => self.delete_note(id),
            Dialog::CardFromSelection { note, front, back, deck, new_deck, .. } => {
                let (f, b) = (front.trim().to_string(), back.trim().to_string());
                if !f.is_empty() {
                    self.add_cards_from_note(note, deck, &new_deck, vec![(f, b)]);
                }
            }
            Dialog::ExtractCards { note, items, deck, new_deck, .. } => {
                let pairs: Vec<(String, String)> = items.into_iter().filter(|i| i.checked).map(|i| (i.front, i.back)).collect();
                self.add_cards_from_note(note, deck, &new_deck, pairs);
            }
            Dialog::ResetDeck { id, gems, tests } => self.reset_deck(id, gems, tests),
            Dialog::ResetSettings => {
                let keep = (self.settings.last_view, self.settings.last_deck, self.settings.last_card, self.settings.editor_open);
                self.settings = Settings::default();
                (self.settings.last_view, self.settings.last_deck, self.settings.last_card, self.settings.editor_open) = keep;
                theme::install(ctx, self.settings.theme, self.settings.palette);
                crate::i18n::set_lang(self.settings.language.unwrap_or_else(crate::i18n::detect_system));
                self.toast(super::ToastKind::Info, trl("Settings were reset to defaults."));
            }
        }
    }
}
