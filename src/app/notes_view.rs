//! The notes area: a searchable list of free-form notes plus an editor. It is deliberately
//! separate from flashcards; notes only *become* cards when you ask (selection -> card, or
//! `term :: meaning` lines -> many cards).

use super::dialogs::{modal, title, Outcome};
use super::widgets::{self, button, button_ex, card_frame, chip, field_label, icon_button, vis, Icon, Kind};
use super::{Dialog, FunkiApp, ToastKind};
use crate::i18n::{tr, trf, trfl, trl};
use crate::model::{Card, Note};
use crate::note_cards::{char_slice, extract_pairs, fold, norm};
use crate::rtl;
use crate::theme::{self, Palette};
use eframe::egui::{
    self, vec2, Align, Align2, CornerRadius, FontId, Frame, Layout, Margin, RichText, Sense, TextEdit, TextStyle, Ui,
};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Default)]
pub struct NotesState {
    pub search: String,
    pub selected: Option<Uuid>,
    /// Last non-empty text selection made inside the note body (kept after focus moves to a button).
    pub selection: Option<String>,
    selection_for: Option<Uuid>,
    filtered: Vec<usize>,
    cache: Option<(String, usize, u64)>,
    /// Bumped whenever the note list is re-sorted / created / deleted, to rebuild the filter.
    pub rev: u64,
    tags_buf: String,
    tags_for: Option<Uuid>,
    pub focus_title: bool,
    pub want_new: bool,
    /// Narrow windows show either the note list or the note editor.
    pub narrow_detail: bool,
    /// Read-only view that renders Persian / Arabic / Hebrew text correctly.
    pub reading: bool,
}

pub(super) struct ExtractItem {
    pub checked: bool,
    pub front: String,
    pub back: String,
}

#[derive(Default)]
struct Flags {
    edited: bool,
    pin: bool,
    delete: bool,
    from_selection: bool,
    extract: bool,
}

fn fmt_date(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%d %b %Y, %H:%M").to_string())
        .unwrap_or_default()
}

fn preview(s: &str, max: usize) -> String {
    s.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(max).collect()).unwrap_or_default()
}

fn note_matches(n: &Note, q: &str) -> bool {
    fold(&n.title).contains(q) || fold(&n.body).contains(q) || n.tags.iter().any(|t| fold(t).contains(q))
}

fn refresh_filter(ed: &mut NotesState, notes: &[Note]) {
    let key = (fold(ed.search.trim()), notes.len(), ed.rev);
    if ed.cache.as_ref() == Some(&key) {
        return;
    }
    ed.filtered = if key.0.is_empty() {
        (0..notes.len()).collect()
    } else {
        notes.iter().enumerate().filter(|(_, n)| note_matches(n, &key.0)).map(|(i, _)| i).collect()
    };
    ed.cache = Some(key);
}

fn is_blank(n: &Note) -> bool {
    n.title.trim().is_empty() && n.body.trim().is_empty() && n.tags.is_empty()
}

impl FunkiApp {
    // ---- note operations ----------------------------------------------------------------------

    pub(super) fn mark_note_dirty(&mut self, id: Uuid) {
        self.dirty_notes.insert(id);
        self.last_change = Some(std::time::Instant::now());
    }

    fn resort_notes(&mut self) {
        self.notes.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.modified.cmp(&a.modified)));
        self.notes_ui.rev += 1;
    }

    fn create_note(&mut self) {
        self.prune_empty_notes();
        let note = Note::default();
        let id = note.id;
        self.notes.insert(0, note);
        self.resort_notes();
        self.notes_ui.selected = Some(id);
        self.notes_ui.narrow_detail = true;
        self.notes_ui.search.clear();
        self.notes_ui.focus_title = true;
        self.mark_note_dirty(id);
    }

    /// Notes that were created but never filled in are removed instead of cluttering the list.
    pub(super) fn prune_empty_notes(&mut self) {
        let empty: Vec<Uuid> = self.notes.iter().filter(|n| is_blank(n)).map(|n| n.id).collect();
        if empty.is_empty() {
            return;
        }
        for id in &empty {
            self.dirty_notes.remove(id);
            if let Err(e) = self.store.delete_note(*id) {
                log::warn!("could not remove empty note: {e}");
            }
        }
        self.notes.retain(|n| !is_blank(n));
        if self.notes_ui.selected.is_some_and(|s| empty.contains(&s)) {
            self.notes_ui.selected = None;
        }
        self.notes_ui.rev += 1;
    }

    pub(super) fn delete_note(&mut self, id: Uuid) {
        match self.store.delete_note(id) {
            Ok(()) => {
                let pos = self.notes.iter().position(|n| n.id == id);
                self.notes.retain(|n| n.id != id);
                self.dirty_notes.remove(&id);
                if self.notes_ui.selected == Some(id) {
                    self.notes_ui.selected = pos.and_then(|p| self.notes.get(p).or_else(|| self.notes.last())).map(|n| n.id);
                }
                self.notes_ui.rev += 1;
                self.toast(ToastKind::Success, trl("Note deleted. Its file was moved to the trash folder."));
            }
            Err(e) => self.toast(ToastKind::Error, trfl("Could not delete the note: {error}", &[("error", e.to_string())])),
        }
    }

    /// Add `(front, back)` pairs as cards. `target = None` creates a deck named `new_deck`.
    pub(super) fn add_cards_from_note(&mut self, note_id: Uuid, target: Option<Uuid>, new_deck: &str, pairs: Vec<(String, String)>) {
        if pairs.is_empty() {
            return;
        }
        let deck_id = match target.filter(|id| self.decks.iter().any(|d| d.id == *id)) {
            Some(id) => id,
            None => {
                if new_deck.trim().is_empty() {
                    self.toast(ToastKind::Error, trl("Choose a deck or give the new deck a name."));
                    return;
                }
                self.create_deck(new_deck, "")
            }
        };
        let tags = self.notes.iter().find(|n| n.id == note_id).map(|n| n.tags.clone()).unwrap_or_default();
        let count = pairs.len();
        let mut deck_name = String::new();
        if let Some(deck) = self.decks.iter_mut().find(|d| d.id == deck_id) {
            for (front, back) in pairs {
                let mut card = Card::new(front, back);
                card.source_note = Some(note_id);
                card.tags = tags.clone();
                deck.cards.push(card);
            }
            deck.touch();
            deck_name = deck.name.clone();
        }
        self.mark_dirty(deck_id);
        self.settings.last_deck = Some(deck_id);
        self.toast(ToastKind::Success, trfl("Added {count} card(s) to \"{deck}\".", &[("count", count.to_string()), ("deck", deck_name)]));
    }

    fn default_target_deck(&self) -> Option<Uuid> {
        self.settings.last_deck.filter(|id| self.decks.iter().any(|d| d.id == *id)).or_else(|| self.decks.first().map(|d| d.id))
    }

    // ---- screen -------------------------------------------------------------------------------

    pub(super) fn notes_screen(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let mut new_note = std::mem::take(&mut self.notes_ui.want_new);
        let mut clicked: Option<Uuid> = None;
        let mut flags = Flags::default();

        // Keep a valid selection.
        if self.notes_ui.selected.is_some_and(|id| !self.notes.iter().any(|n| n.id == id)) {
            self.notes_ui.selected = None;
        }
        if self.notes_ui.selected.is_none() {
            self.notes_ui.selected = self.notes.first().map(|n| n.id);
        }

        let wide = ui.available_width() > 640.0;
        let new_button = |ui: &mut Ui, new_note: &mut bool| {
            if button(ui, &p, Kind::Primary, &tr("New note")).on_hover_text("Ctrl+N").clicked() {
                *new_note = true;
            }
        };
        if wide {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr("Notes")).size(28.0).strong().color(p.text));
                    widgets::block(ui, &trl("Free-form notes, separate from your flashcards."), 14.0, p.text_dim, false);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| new_button(ui, &mut new_note));
            });
        } else {
            ui.label(RichText::new(tr("Notes")).size(26.0).strong().color(p.text));
            ui.horizontal_wrapped(|ui| new_button(ui, &mut new_note));
        }
        ui.add_space(12.0);

        let sidebar_w = self.settings.notes_sidebar_width;
        let mut measured_w = sidebar_w;
        {
            let ed = &mut self.notes_ui;
            let notes = &mut self.notes;
            refresh_filter(ed, notes);

            if ui.available_width() < 700.0 {
                // narrow window: one pane at a time
                let idx = ed.selected.and_then(|id| notes.iter().position(|n| n.id == id));
                match (ed.narrow_detail, idx) {
                    (true, Some(i)) => {
                        if button(ui, &p, Kind::Ghost, &tr("Back to notes")).clicked() {
                            ed.narrow_detail = false;
                        }
                        ui.add_space(6.0);
                        editor_ui(ui, &p, ed, &mut notes[i], &mut flags);
                    }
                    _ => list_ui(ui, &p, ed, notes, &mut clicked),
                }
            } else {
                let side = egui::SidePanel::left("notes_list")
                    .resizable(true)
                    .default_width(sidebar_w)
                    .width_range(200.0..=480.0)
                    .frame(Frame::NONE)
                    .show_inside(ui, |ui| list_ui(ui, &p, ed, notes, &mut clicked));
                measured_w = side.response.rect.width();

                egui::CentralPanel::default()
                    .frame(Frame::NONE.inner_margin(Margin { left: 20, right: 0, top: 0, bottom: 0 }))
                    .show_inside(ui, |ui| {
                        let idx = ed.selected.and_then(|id| notes.iter().position(|n| n.id == id));
                        match idx {
                            Some(i) => editor_ui(ui, &p, ed, &mut notes[i], &mut flags),
                            None => {
                                ui.add_space(30.0);
                                widgets::empty_state(ui, &p, &tr("No notes yet"), &trl("Press \"New note\" (or Ctrl+N) to write your first note."));
                            }
                        }
                    });
            }
        }
        if (measured_w - sidebar_w).abs() > 1.0 && measured_w.is_finite() {
            self.settings.notes_sidebar_width = measured_w;
        }

        // ---- apply what happened -----------------------------------------------------------
        if new_note {
            self.create_note();
        }
        if let Some(id) = clicked {
            self.notes_ui.narrow_detail = true;
            if self.notes_ui.selected != Some(id) {
                self.notes_ui.selected = Some(id);
                self.prune_empty_notes();
                self.resort_notes(); // most recently edited note moves up once you leave it
            }
        }
        let Some(note_id) = self.notes_ui.selected else { return };
        self.settings.last_note = Some(note_id);
        if flags.edited {
            if let Some(n) = self.notes.iter_mut().find(|n| n.id == note_id) {
                n.touch();
            }
            self.mark_note_dirty(note_id);
        }
        if flags.pin {
            if let Some(n) = self.notes.iter_mut().find(|n| n.id == note_id) {
                n.pinned = !n.pinned;
                n.touch();
            }
            self.mark_note_dirty(note_id);
            self.resort_notes();
        }
        if flags.delete {
            self.dialog = Some(Dialog::DeleteNote(note_id));
        }
        if flags.from_selection {
            if let Some(sel) = self.notes_ui.selection.clone() {
                let deck = self.default_target_deck();
                self.dialog = Some(Dialog::CardFromSelection { note: note_id, front: sel, back: String::new(), deck, new_deck: String::new(), focus: true });
            }
        }
        if flags.extract {
            let body = self.notes.iter().find(|n| n.id == note_id).map(|n| n.body.clone()).unwrap_or_default();
            let pairs = extract_pairs(&body);
            if pairs.is_empty() {
                self.toast(ToastKind::Info, trl("No \"term :: meaning\" lines found in this note."));
            } else {
                let name = self.notes.iter().find(|n| n.id == note_id).map(|n| n.display_title()).unwrap_or_default();
                let items = pairs.into_iter().map(|p| ExtractItem { checked: true, front: p.front, back: p.back }).collect();
                let deck = self.default_target_deck();
                self.dialog = Some(Dialog::ExtractCards { note: note_id, items, deck, new_deck: name, existing: HashSet::new(), existing_for: None });
            }
        }
    }
}

fn list_ui(ui: &mut Ui, p: &Palette, ed: &mut NotesState, notes: &[Note], clicked: &mut Option<Uuid>) {
    ui.add(TextEdit::singleline(&mut ed.search).hint_text(tr("Search notes")).desired_width(f32::INFINITY));
    ui.label(RichText::new(trf("{shown} of {total} notes", &[("shown", ed.filtered.len().to_string()), ("total", notes.len().to_string())])).size(12.5).color(p.text_dim));
    ui.add_space(4.0);
    let row_h = 66.0;
    let total = ed.filtered.len();
    egui::ScrollArea::vertical().id_salt("notes_scroll").auto_shrink([false, false]).show_rows(ui, row_h, total, |ui, range| {
        for ri in range {
            let Some(&ni) = ed.filtered.get(ri) else { continue };
            let Some(note) = notes.get(ni) else { continue };
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let selected = ed.selected == Some(note.id);
            let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            if selected {
                painter.rect_filled(rect, CornerRadius::same(10), p.accent_soft);
            } else if t > 0.0 {
                painter.rect_filled(rect, CornerRadius::same(10), p.surface_hover.gamma_multiply(t));
            }
            if note.pinned {
                let bar = egui::Rect::from_min_size(rect.left_top() + vec2(0.0, 12.0), vec2(3.0, row_h - 24.0));
                painter.rect_filled(bar, CornerRadius::same(2), p.accent);
            }
            painter.text(rect.left_top() + vec2(14.0, 18.0), Align2::LEFT_CENTER, vis(&note.display_title()), FontId::proportional(15.0), p.text);
            let snippet = if note.title.trim().is_empty() { String::new() } else { vis(&preview(&note.body, 80)) };
            painter.text(rect.left_top() + vec2(14.0, 38.0), Align2::LEFT_CENTER, snippet, FontId::proportional(12.5), p.text_dim);
            painter.text(rect.left_top() + vec2(14.0, 54.0), Align2::LEFT_CENTER, fmt_date(note.modified), FontId::proportional(11.5), p.text_dim.gamma_multiply(0.75));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *clicked = Some(note.id);
            }
        }
    });
}

fn editor_ui(ui: &mut Ui, p: &Palette, ed: &mut NotesState, note: &mut Note, flags: &mut Flags) {
    let id = note.id;
    if ed.selection_for != Some(id) {
        ed.selection = None;
        ed.selection_for = Some(id);
    }

    let r = ui.add(
        TextEdit::singleline(&mut note.title).font(TextStyle::Heading).frame(false).hint_text(tr("Untitled note")).desired_width(f32::INFINITY),
    );
    if ed.focus_title {
        r.request_focus();
        ed.focus_title = false;
    }
    flags.edited |= r.changed();
    if rtl::has_rtl(&note.title) {
        ui.label(RichText::new(vis(&note.title)).size(16.0).color(p.text_dim));
    }

    let words = note.body.split_whitespace().count();
    ui.label(RichText::new(trf("Edited {date} · {words} words", &[("date", fmt_date(note.modified)), ("words", words.to_string())])).size(12.5).color(p.text_dim));
    ui.add_space(8.0);

    ui.horizontal_wrapped(|ui| {
        if button(ui, p, Kind::Secondary, &tr(if note.pinned { "Unpin" } else { "Pin" })).clicked() {
            flags.pin = true;
        }
        if button(ui, p, Kind::Secondary, &tr(if ed.reading { "Edit" } else { "Reading view" }))
            .on_hover_text(tr("Reading view shows Persian, Arabic and Hebrew text with joined letters and the right direction"))
            .clicked()
        {
            ed.reading = !ed.reading;
        }
        if button_ex(ui, p, Kind::Primary, &tr("Card from selection"), ed.selection.is_some() && !ed.reading, 0.0)
            .on_hover_text(tr("Select some text in the note first, then click here"))
            .clicked()
        {
            flags.from_selection = true;
        }
        if button(ui, p, Kind::Secondary, &tr("Extract cards (term :: meaning)")).on_hover_text(tr("Turns every line written as  term :: meaning  into a card")).clicked() {
            flags.extract = true;
        }
        if button(ui, p, Kind::Danger, &tr("Delete")).clicked() {
            flags.delete = true;
        }
    });
    ui.add_space(8.0);

    field_label(ui, p, &tr("TAGS (copied onto cards made from this note)"));
    if ed.tags_for != Some(id) {
        ed.tags_buf = note.tags.join(" ");
        ed.tags_for = Some(id);
    }
    let r = ui.add(TextEdit::singleline(&mut ed.tags_buf).hint_text(tr("e.g. biology chapter3")).desired_width(f32::INFINITY));
    if r.changed() {
        note.tags = ed.tags_buf.split_whitespace().map(str::to_string).collect();
        flags.edited = true;
    }
    ui.add_space(10.0);

    let area_h = ui.available_height().max(220.0);
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if ed.reading {
            egui::ScrollArea::vertical().id_salt("note_reading").auto_shrink([false, false]).max_height(area_h - 40.0).show(ui, |ui| {
                if note.body.trim().is_empty() {
                    ui.label(RichText::new(tr("Nothing written yet.")).color(p.text_dim));
                }
                widgets::block(ui, &note.body, 16.0, p.text, false);
            });
            return;
        }
        egui::ScrollArea::vertical().id_salt("note_body").auto_shrink([false, false]).max_height(area_h - 40.0).show(ui, |ui| {
            let rows = (((area_h - 70.0) / 24.0) as usize).max(8);
            let out = TextEdit::multiline(&mut note.body)
                .font(FontId::proportional(16.0))
                .frame(false)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .hint_text(tr("Start typing…  Write  term :: meaning  on a line to make it a flashcard."))
                .show(ui);
            flags.edited |= out.response.changed();
            if out.response.has_focus() || out.response.changed() {
                let range = out.cursor_range.map(|r| r.as_sorted_char_range());
                ed.selection = match range {
                    Some(r) => {
                        // `.into()` keeps this compiling whether the range holds usize or a CharIndex type.
                        let (a, b): (usize, usize) = (r.start.into(), r.end.into());
                        if a < b {
                            let s = char_slice(&note.body, a, b);
                            (!s.trim().is_empty()).then_some(s)
                        } else {
                            None
                        }
                    }
                    None => None,
                };
            }
        });
    });
}

// ------------------------------------------------------------------------------------------
// dialogs
// ------------------------------------------------------------------------------------------

fn deck_picker(ui: &mut Ui, p: &Palette, salt: &str, decks: &[(Uuid, String)], deck: &mut Option<Uuid>, new_name: &mut String) {
    field_label(ui, p, &tr("ADD TO DECK"));
    let current = match *deck {
        Some(id) => decks.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone()).unwrap_or_else(|| tr("(deck missing)")),
        None => tr("New deck…"),
    };
    egui::ComboBox::from_id_salt(salt).selected_text(current).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
        for (id, name) in decks {
            ui.selectable_value(deck, Some(*id), vis(name));
        }
        ui.selectable_value(deck, None, tr("New deck…"));
    });
    if deck.is_none() {
        ui.add(TextEdit::singleline(new_name).hint_text(tr("Name of the new deck")).desired_width(f32::INFINITY));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn selection_dialog(
    ctx: &egui::Context,
    p: &Palette,
    decks: &[(Uuid, String)],
    front: &mut String,
    back: &mut String,
    deck: &mut Option<Uuid>,
    new_deck: &mut String,
    focus: &mut bool,
) -> Outcome {
    let mut outcome = Outcome::Keep;
    let ok = !front.trim().is_empty() && (deck.is_some() || !new_deck.trim().is_empty());
    let close = modal(ctx, "dlg_note_card", 480.0, |ui| {
        title(ui, p, &tr("New flashcard from selection"));
        field_label(ui, p, &tr("FRONT - the term"));
        let r = ui.add(TextEdit::multiline(front).desired_rows(2).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        field_label(ui, p, &tr("BACK - the meaning"));
        let r2 = ui.add(TextEdit::multiline(back).desired_rows(3).desired_width(f32::INFINITY).hint_text(tr("Type the meaning")));
        if *focus {
            r2.request_focus();
            *focus = false;
        }
        let _ = r;
        if button(ui, p, Kind::Ghost, &tr("Swap front and back")).clicked() {
            std::mem::swap(front, back);
        }
        ui.add_space(6.0);
        deck_picker(ui, p, "dlg_note_card_deck", decks, deck, new_deck);
        ui.add_space(14.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button_ex(ui, p, Kind::Primary, &tr("Add card"), ok, 0.0).clicked() {
                outcome = Outcome::Confirm;
            }
            if button(ui, p, Kind::Ghost, &tr("Cancel")).clicked() {
                outcome = Outcome::Close;
            }
        });
    });
    if close && matches!(outcome, Outcome::Keep) {
        outcome = Outcome::Close;
    }
    outcome
}

pub(super) fn extract_dialog(
    ctx: &egui::Context,
    p: &Palette,
    decks: &[(Uuid, String)],
    items: &mut Vec<ExtractItem>,
    existing: &HashSet<String>,
    deck: &mut Option<Uuid>,
    new_deck: &mut String,
) -> Outcome {
    let mut outcome = Outcome::Keep;
    let n_checked = items.iter().filter(|i| i.checked).count();
    let ok = n_checked > 0 && (deck.is_some() || !new_deck.trim().is_empty());
    let close = modal(ctx, "dlg_note_extract", 540.0, |ui| {
        title(ui, p, &tr("Make flashcards from this note"));
        ui.label(
            RichText::new(trf("Found {n} line(s) written as  term :: meaning.  Untick any you don't want.", &[("n", items.len().to_string())]))
                .size(13.5)
                .color(p.text_dim),
        );
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("extract_list").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            for it in items.iter_mut() {
                let dup = existing.contains(&norm(&it.front));
                let front: String = it.front.chars().take(40).collect();
                let back: String = it.back.replace('\n', " / ").chars().take(60).collect();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut it.checked, format!("{front}   →   {back}"));
                    if dup {
                        chip(ui, p.warn, &tr("already in deck"));
                    }
                });
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if button(ui, p, Kind::Ghost, &tr("Select all")).clicked() {
                items.iter_mut().for_each(|i| i.checked = true);
            }
            if button(ui, p, Kind::Ghost, &tr("Select none")).clicked() {
                items.iter_mut().for_each(|i| i.checked = false);
            }
        });
        ui.add_space(6.0);
        deck_picker(ui, p, "dlg_note_extract_deck", decks, deck, new_deck);
        ui.add_space(14.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button_ex(ui, p, Kind::Primary, &trf("Create {n} card(s)", &[("n", n_checked.to_string())]), ok, 0.0).clicked() {
                outcome = Outcome::Confirm;
            }
            if button(ui, p, Kind::Ghost, &tr("Cancel")).clicked() {
                outcome = Outcome::Close;
            }
        });
    });
    if close && matches!(outcome, Outcome::Keep) {
        outcome = Outcome::Close;
    }
    outcome
}
