// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Create tab: two ways to make study material.
//!
//! * **Create Notes** is the notes library and editor (see `notes.rs`).
//! * **Create Flashcards** writes cards straight into a deck, one by one or pasted in bulk, and
//!   lists the cards made here so they can be deleted again.

use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, icons, notes};
use eframe::egui::{self, Color32, Id, Key, Modifiers, RichText, ScrollArea, TextEdit, Ui};
use funki::core::html;
use funki::core::library::StudyScope;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Section {
    #[default]
    Notes,
    Flashcards,
}

impl Section {
    pub fn key(self) -> &'static str {
        match self {
            Section::Notes => "notes",
            Section::Flashcards => "cards",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "cards" => Section::Flashcards,
            _ => Section::Notes,
        }
    }
}

#[derive(Default)]
pub struct State {
    pub section: Section,

    // ----- Create Flashcards -----
    deck: u64,
    new_deck: String,
    term: String,
    meaning: String,
    bulk: String,
    bulk_open: bool,
    refocus: bool,

}

impl State {
    pub fn save_prefs(&self, prefs: &mut funki::core::model::UiPrefs) {
        prefs.create_section = self.section.key().into();
        prefs.create_deck = Some(self.deck).filter(|d| *d != 0);
    }

    pub fn load_prefs(&mut self, prefs: &funki::core::model::UiPrefs) {
        self.section = Section::from_key(&prefs.create_section);
        self.deck = prefs.create_deck.unwrap_or(0);
    }
}

/// Used by the screenshot hook in `dev.rs`.
#[cfg(feature = "dev")]
pub fn dev_open(app: &mut App) {
    app.create.section = Section::Flashcards;
    app.create.term = "der Schmetterling".into();
    app.create.meaning = "the butterfly".into();
    app.create.bulk_open = true;
    app.create.bulk = "dog - Hund\ncat: Katze\nnonsense line".into();
}

pub fn show(app: &mut App, ui: &mut Ui) {
    // An open note takes the whole tab, like a document.
    if app.create.section == Section::Notes && notes::is_editing(app) {
        notes::show(app, ui);
        return;
    }
    let pal = app.pal;
    let rtl = app.rtl;
    App::flow(rtl, ui, |ui| {
        ui.add(egui::Label::new(bold_text(t("nav.create"), if app.narrow { 26.0 } else { 30.0 })).truncate());
        ui.add_space(2.0);
        switcher(app, ui);
        ui.add_space(8.0);
    });
    let _ = pal;
    match app.create.section {
        Section::Notes => notes::show(app, ui),
        Section::Flashcards => cards(app, ui),
    }
}

/// The sections as one segmented control that fills the row.
fn switcher(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let short = ui.available_width() < 640.0;
    let items = [
        (Section::Notes, icons::NOTEBOOK_PEN, if short { "create.notes_short" } else { "create.notes" }),
        (Section::Flashcards, icons::LAYERS, if short { "create.cards_short" } else { "create.cards" }),
    ];
    let order: Vec<_> = if rtl { items.iter().rev().copied().collect() } else { items.to_vec() };
    egui::Frame::new().fill(pal.raised).corner_radius(14).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let width = ((ui.available_width() - 4.0 * 3.0) / 2.0).floor().max(40.0);
        ui.horizontal(|ui| {
            for (section, glyph, key) in order {
                let on = app.create.section == section;
                let label = widgets::icon_label(glyph, if ui.available_width() < 400.0 && width < 100.0 { "" } else { t(key) }, 15.0, if on { pal.accent_text } else { pal.muted });
                let r = ui.add_sized(
                    [width, 36.0],
                    egui::Button::new(label).fill(if on { pal.surface } else { Color32::TRANSPARENT }).corner_radius(11).wrap_mode(egui::TextWrapMode::Truncate),
                );
                if r.on_hover_text(t(key)).clicked() {
                    app.create.section = section;
                }
            }
        });
    });
}

fn text_box(ui: &mut Ui, text: &mut String, hint: &str, rows: usize, id: Id) -> egui::Response {
    ui.add(
        TextEdit::multiline(text)
            .id(id)
            .hint_text(hint)
            .desired_rows(rows)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(12, 10)),
    )
}

/// A deck chooser: the existing decks in a list, or a new name typed beside it.
fn deck_picker(ui: &mut Ui, pal: &super::theme::Palette, decks: &[(u64, String)], deck: &mut u64, new_name: &mut String, salt: &str) {
    if !decks.iter().any(|d| d.0 == *deck) {
        *deck = decks.first().map_or(0, |d| d.0);
    }
    ui.horizontal_wrapped(|ui| {
        if !decks.is_empty() {
            let shown = decks.iter().find(|d| d.0 == *deck).map(|d| d.1.clone()).unwrap_or_default();
            let enabled = new_name.trim().is_empty();
            ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt(salt).selected_text(shown).width(ui.available_width().min(260.0)).show_ui(ui, |ui| {
                    for (id, name) in decks {
                        ui.selectable_value(deck, *id, name);
                    }
                });
            });
        }
        ui.add(
            TextEdit::singleline(new_name)
                .hint_text(RichText::new(t("create.new_deck_hint")).color(pal.muted))
                .desired_width(ui.available_width().max(140.0))
                .margin(egui::Margin::symmetric(12, 9)),
        );
    });
}

/// Splits pasted lines into (term, meaning) pairs. Returns the pairs and how many lines had no meaning.
pub fn parse_bulk(text: &str) -> (Vec<(String, String)>, usize) {
    let mut pairs = Vec::new();
    let mut skipped = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // The first separator that splits the line in two non-empty parts wins; a tab beats the rest.
        let found = ["\t", " :: ", " - ", " – ", " — ", " ; ", ";", ": ", "="].iter().find_map(|sep| {
            let (a, b) = line.split_once(sep)?;
            let (a, b) = (a.trim(), b.trim());
            (!a.is_empty() && !b.is_empty()).then(|| (a.to_owned(), b.to_owned()))
        });
        match found {
            Some(pair) => pairs.push(pair),
            None => skipped += 1,
        }
    }
    (pairs, skipped)
}

// ------------------------------------------------------------ Create Flashcards

fn cards(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let ctx = ui.ctx().clone();
    let decks: Vec<(u64, String)> = app.lib.decks.iter().map(|d| (d.id, d.name.clone())).collect();
    let term_id = Id::unique("create-term");
    let meaning_id = Id::unique("create-meaning");
    let mut add_one = false;
    let mut add_bulk = false;
    let mut practise = None;
    let mut delete: Option<Vec<u64>> = None;
    let mut delete_all: Option<Vec<u64>> = None;

    ScrollArea::vertical().id_salt("create-cards").auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 860.0, |ui| {
            App::flow(rtl, ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(t("create.deck")).color(pal.muted).size(13.0));
                if decks.is_empty() {
                    ui.add(egui::Label::new(RichText::new(t("create.no_decks")).color(pal.muted)).wrap());
                }
                deck_picker(ui, &pal, &decks, &mut app.create.deck, &mut app.create.new_deck, "create-deck");
                ui.add_space(6.0);

                // Term and meaning side by side when there is room, stacked when there isn't.
                let wide = ui.available_width() >= 560.0;
                let mut text_fields = |ui: &mut Ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t("card.term")).color(pal.front_label).size(13.0));
                        text_box(ui, &mut app.create.term, t("card.term"), 4, term_id);
                    });
                };
                if wide {
                    ui.columns(2, |cols| {
                        cols[0].vertical(|ui| {
                            ui.label(RichText::new(t("card.term")).color(pal.front_label).size(13.0));
                            text_box(ui, &mut app.create.term, t("card.term"), 4, term_id);
                        });
                        cols[1].vertical(|ui| {
                            ui.label(RichText::new(t("card.meaning")).color(pal.back_label).size(13.0));
                            text_box(ui, &mut app.create.meaning, t("card.meaning"), 4, meaning_id);
                        });
                    });
                } else {
                    text_fields(ui);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t("card.meaning")).color(pal.back_label).size(13.0));
                        text_box(ui, &mut app.create.meaning, t("card.meaning"), 4, meaning_id);
                    });
                }
                if app.create.refocus {
                    app.create.refocus = false;
                    ui.memory_mut(|m| m.request_focus(term_id));
                }

                // A repeat of a term already in the deck is allowed, but not a surprise.
                let target = current_deck(app);
                let typed = html::plain_text(&html::from_editor(app.create.term.trim())).to_lowercase();
                if let Some(deck) = target.and_then(|id| app.lib.deck(id))
                    && !typed.is_empty()
                    && deck.cards.iter().any(|c| html::plain_text(&c.front).to_lowercase() == typed)
                {
                    ui.add(egui::Label::new(widgets::note(icons::TRIANGLE_ALERT, t("create.exists"), 13.5, pal.repeat)).wrap());
                }

                let ready = !app.create.term.trim().is_empty() && !app.create.meaning.trim().is_empty();
                ui.horizontal_wrapped(|ui| {
                    if widgets::primary(ui, &pal, icons::PLUS, t("create.add_card")).clicked() {
                        add_one = true;
                    }
                    if widgets::ghost(ui, &pal, "", t("act.clear")).clicked() {
                        app.create.term.clear();
                        app.create.meaning.clear();
                        app.create.refocus = true;
                    }
                });
                let _ = ready;
                ui.add(egui::Label::new(RichText::new(t("create.add_hint")).color(pal.muted).size(12.5)).wrap());
                if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)) {
                    add_one = true;
                }

                // ----- bulk -----
                ui.add_space(10.0);
                let header = egui::CollapsingHeader::new(RichText::new(t("create.bulk")).color(pal.accent_text).size(15.5))
                    .default_open(app.create.bulk_open)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(t("create.bulk_help")).color(pal.muted).size(13.0)).wrap());
                        text_box(ui, &mut app.create.bulk, "dog - Hund\ncat - Katze", 6, Id::unique("create-bulk"));
                        let (pairs, skipped) = parse_bulk(&app.create.bulk);
                        if !app.create.bulk.trim().is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                widgets::chip(ui, &tf("create.bulk_count", &[&pairs.len()]), pal.accent_text, pal.accent_soft);
                                if skipped > 0 {
                                    widgets::chip(ui, &tf("create.bulk_skipped", &[&skipped]), pal.repeat, pal.repeat_soft);
                                }
                            });
                        }
                        ui.add_enabled_ui(!pairs.is_empty(), |ui| {
                            if widgets::primary(ui, &pal, icons::PLUS, &tf("create.bulk_add", &[&pairs.len()])).clicked() {
                                add_bulk = true;
                            }
                        });
                    });
                app.create.bulk_open = header.openness > 0.5;

                // ----- the cards made here, which can be deleted again -----
                if let Some(deck) = target.and_then(|id| app.lib.deck(id)) {
                    ui.add_space(14.0);
                    let mine: Vec<(u64, String, String)> = deck
                        .cards
                        .iter()
                        .rev()
                        .filter(|c| c.mine)
                        .map(|c| (c.id, html::plain_text(&c.front), html::plain_text(&c.back)))
                        .collect();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(bold_text(t("create.mine"), 16.0));
                        ui.label(RichText::new(format!("· {} · {}", deck.short_name(), mine.len())).color(pal.muted));
                    });
                    if mine.is_empty() {
                        ui.add(egui::Label::new(RichText::new(t("create.mine_none")).color(pal.muted)).wrap());
                    } else {
                        let row = 58.0;
                        ScrollArea::vertical().id_salt("create-mine").max_height(row * 6.0).auto_shrink([false, true]).show_rows(ui, row, mine.len(), |ui, range| {
                            for i in range {
                                let (id, front, back) = &mine[i];
                                egui::Frame::new().fill(pal.raised).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_height(row - 16.0);
                                    App::sides(
                                        rtl,
                                        ui,
                                        |ui| {
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.add(egui::Label::new(bold_text(front, 14.5)).truncate());
                                                ui.add(egui::Label::new(RichText::new(back).color(pal.muted).size(13.5)).truncate());
                                            });
                                        },
                                        |ui| {
                                            if widgets::icon_button(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                                                delete = Some(vec![*id]);
                                            }
                                        },
                                    );
                                });
                                ui.add_space(6.0);
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !deck.cards.is_empty() && widgets::soft(ui, &pal, icons::PLAY, t("create.practise")).clicked() {
                            practise = Some(deck.id);
                        }
                        if mine.len() > 1 && widgets::danger(ui, &pal, icons::TRASH_2, &tf("create.delete_mine", &[&mine.len()])).clicked() {
                            delete_all = Some(mine.iter().map(|m| m.0).collect());
                        }
                    });
                }
                ui.add_space(20.0);
            });
        });
    });

    if add_one {
        add_single(app, &ctx);
    }
    if add_bulk {
        add_many(app, &ctx);
    }
    if let Some(id) = practise {
        app.start_study(id, StudyScope::All, false, &ctx);
    }
    if let Some(ids) = delete {
        // One card goes at once (the toast offers Undo); many ask first.
        app.delete_cards_now(&ids, &ctx);
    }
    if let Some(ids) = delete_all {
        app.dialog = Some(super::dialogs::Dialog::DeleteCards(ids));
    }
}

/// The deck cards would go to right now: the typed new name (made when first needed) or the chosen one.
fn current_deck(app: &App) -> Option<u64> {
    let name = app.create.new_deck.trim();
    if name.is_empty() { app.lib.deck(app.create.deck).map(|d| d.id).or_else(|| app.lib.decks.first().map(|d| d.id)) } else { app.lib.deck_by_name(name) }
}

fn target_deck(app: &mut App) -> u64 {
    let name = app.create.new_deck.trim().to_owned();
    if name.is_empty() {
        current_deck(app).unwrap_or_else(|| app.lib.ensure_deck(""))
    } else {
        let id = app.lib.ensure_deck(&name);
        // From now on the deck exists, so it is picked instead of typed.
        app.create.deck = id;
        app.create.new_deck.clear();
        id
    }
}

fn add_single(app: &mut App, ctx: &egui::Context) {
    if app.create.term.trim().is_empty() || app.create.meaning.trim().is_empty() {
        app.say_error(t("create.need_both"), ctx);
        return;
    }
    let deck = target_deck(app);
    let (front, back) = (html::from_editor(app.create.term.trim()), html::from_editor(app.create.meaning.trim()));
    match app.lib.add_card(deck, front, back, vec![], None) {
        Ok(_) => {
            let name = app.lib.deck(deck).map(|d| d.short_name().to_owned()).unwrap_or_default();
            app.create.term.clear();
            app.create.meaning.clear();
            app.create.refocus = true;
            app.home.rows_revision = u64::MAX;
            app.say(&tf("create.added", &[&name]), ctx);
        }
        Err(e) => app.say_error(&e, ctx),
    }
}

fn add_many(app: &mut App, ctx: &egui::Context) {
    let (pairs, _) = parse_bulk(&app.create.bulk);
    if pairs.is_empty() {
        return;
    }
    let deck = target_deck(app);
    let mut made = 0;
    for (term, meaning) in pairs {
        if app.lib.add_card(deck, html::from_editor(&term), html::from_editor(&meaning), vec![], None).is_ok() {
            made += 1;
        }
    }
    let name = app.lib.deck(deck).map(|d| d.short_name().to_owned()).unwrap_or_default();
    app.create.bulk.clear();
    app.home.rows_revision = u64::MAX;
    app.say(&tf("create.conv_done", &[&made, &name]), ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_lines_split_on_the_common_separators() {
        let (pairs, skipped) = parse_bulk("dog - Hund\ncat: Katze\nbird ; Vogel\nfish\tFisch\n\nkeyword\nA :: B");
        assert_eq!(
            pairs,
            vec![
                ("dog".to_owned(), "Hund".to_owned()),
                ("cat".to_owned(), "Katze".to_owned()),
                ("bird".to_owned(), "Vogel".to_owned()),
                ("fish".to_owned(), "Fisch".to_owned()),
                ("A".to_owned(), "B".to_owned()),
            ]
        );
        assert_eq!(skipped, 1, "a line with no separator is skipped, blank lines are not counted");
    }

    #[test]
    fn bulk_keeps_hyphens_inside_words_and_the_first_split_only() {
        let (pairs, _) = parse_bulk("well-known - bekannt\nratio: a : b");
        assert_eq!(pairs[0], ("well-known".to_owned(), "bekannt".to_owned()));
        assert_eq!(pairs[1], ("ratio".to_owned(), "a : b".to_owned()));
    }

    #[test]
    fn bulk_handles_right_to_left_text() {
        let (pairs, skipped) = parse_bulk("سلام - hello\n   \nکتاب: book");
        assert_eq!(pairs.len(), 2);
        assert_eq!(skipped, 0);
    }

    #[test]
    fn section_keys_round_trip() {
        for s in [Section::Notes, Section::Flashcards] {
            assert_eq!(Section::from_key(s.key()), s);
        }
        assert_eq!(Section::from_key("something old"), Section::Notes);
    }
}
