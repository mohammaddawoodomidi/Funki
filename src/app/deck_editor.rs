//! Deck editor: searchable card list on the left, card form on the right.
//! Edits apply live to the in-memory deck and are saved by the debounced autosave.

use super::widgets::{self, button, button_ex, chip, field_label, icon_button, vis, Icon, Kind};
use super::{Dialog, FunkiApp, Screen};
use crate::i18n::{tr, trf, trfl, trl};
use crate::model::{self, Card, DayNum, Deck, Schedule};
use crate::note_cards::fold;
use crate::rtl;
use crate::scheduler::{self, StudyMode};
use crate::tasks::ExportKind;
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Align, Align2, CornerRadius, FontId, Frame, Layout, Margin, RichText, Sense, TextEdit, TextStyle, Ui};
use uuid::Uuid;

pub struct EditorState {
    pub deck: Option<Uuid>,
    pub selected: Option<Uuid>,
    pub search: String,
    pub filtered: Vec<usize>,
    cache: Option<(String, usize, u64)>,
    /// Bumped on structural changes (add / delete / undo) so the filter cache is rebuilt.
    pub rev: u64,
    tags_buf: String,
    tags_for: Option<Uuid>,
    pub focus_front: bool,
    pub scroll_to_end: bool,
    pub want_new_card: bool,
    pub last_deleted: Option<(usize, Card)>,
    /// Narrow windows show either the card list or the card form; this says which.
    pub narrow_detail: bool,
}

impl EditorState {
    pub fn new(deck: Uuid) -> Self {
        EditorState {
            deck: Some(deck),
            selected: None,
            search: String::new(),
            filtered: Vec::new(),
            cache: None,
            rev: 0,
            tags_buf: String::new(),
            tags_for: None,
            focus_front: false,
            scroll_to_end: false,
            want_new_card: false,
            last_deleted: None,
            narrow_detail: false,
        }
    }
}

fn card_matches(c: &Card, q: &str) -> bool {
    fold(&c.front).contains(q) || fold(&c.back).contains(q) || c.tags.iter().any(|t| fold(t).contains(q))
}

fn refresh_filter(ed: &mut EditorState, deck: &Deck) {
    let key = (fold(ed.search.trim()), deck.cards.len(), ed.rev);
    if ed.cache.as_ref() == Some(&key) {
        return;
    }
    ed.filtered = if key.0.is_empty() {
        (0..deck.cards.len()).collect()
    } else {
        deck.cards.iter().enumerate().filter(|(_, c)| card_matches(c, &key.0)).map(|(i, _)| i).collect()
    };
    ed.cache = Some(key);
}

fn preview(s: &str) -> String {
    s.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(120).collect()).unwrap_or_default()
}

impl FunkiApp {
    pub(super) fn deck_editor_ui(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        let today = model::today();
        let Some(deck_id) = self.editor.deck else {
            self.go(Screen::Library);
            return;
        };
        let Some(di) = self.decks.iter().position(|d| d.id == deck_id) else {
            self.editor.deck = None;
            self.go(Screen::Library);
            return;
        };
        let busy = self.busy.is_some();

        let mut back = false;
        let mut study = false;
        let mut practice = false;
        let mut export = false;
        let mut reset_deck = false;
        let mut header_changed = false;
        let mut undo = false;
        let mut new_card = std::mem::take(&mut self.editor.want_new_card);
        let mut clicked: Option<Uuid> = None;
        let mut delete_id: Option<Uuid> = None;
        let mut duplicate_id: Option<Uuid> = None;
        let mut reset_id: Option<Uuid> = None;
        let mut card_changed = false;

        {
            let ed = &mut self.editor;
            let deck = &mut self.decks[di];
            refresh_filter(ed, deck);
            let stats = deck.stats(today);

            ui.horizontal(|ui| {
                if icon_button(ui, &p, Icon::Back, &tr("Decks")).clicked() {
                    back = true;
                }
                let r = ui.add(TextEdit::singleline(&mut deck.name).font(TextStyle::Heading).frame(false).hint_text(tr("Deck name")).desired_width(f32::INFINITY));
                if r.changed() {
                    deck.touch();
                    header_changed = true;
                }
                if r.lost_focus() {
                    let clean = model::normalize_name(&deck.name, "Untitled deck");
                    if clean != deck.name {
                        deck.name = clean;
                    }
                    header_changed = true;
                }
            });
            if rtl::has_rtl(&deck.name) {
                ui.label(RichText::new(vis(&deck.name)).size(15.0).color(p.text_dim));
            }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                chip(ui, p.accent, &trf("{n} new", &[("n", stats.new.to_string())]));
                chip(ui, if stats.due > 0 { p.warn } else { p.text_dim }, &trf("{n} due", &[("n", stats.due.to_string())]));
                chip(ui, p.success, &trf("{n} learned", &[("n", stats.learned.to_string())]));
                chip(ui, p.text_dim, &trf("{n} cards", &[("n", stats.total.to_string())]));
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if button_ex(ui, &p, Kind::Primary, &tr("Study"), !busy && stats.total > 0, 0.0).clicked() {
                    study = true;
                }
                if button_ex(ui, &p, Kind::Secondary, &tr("Practice all"), !busy && stats.total > 0, 0.0).on_hover_text(tr("Review every card; your schedule is not changed")).clicked() {
                    practice = true;
                }
                if button(ui, &p, Kind::Secondary, &tr("Export")).clicked() {
                    export = true;
                }
                if button_ex(ui, &p, Kind::Ghost, &tr("Reset progress…"), stats.total > 0, 0.0).on_hover_text(tr("Make every card new again")).clicked() {
                    reset_deck = true;
                }
                if ed.last_deleted.is_some() && button(ui, &p, Kind::Ghost, &tr("Undo delete")).clicked() {
                    undo = true;
                }
            });
            ui.add_space(10.0);

            if ui.available_width() < 700.0 {
                // narrow window: one pane at a time
                if ed.narrow_detail && ed.selected.is_some() {
                    if button(ui, &p, Kind::Ghost, &tr("Back to cards")).clicked() {
                        ed.narrow_detail = false;
                    }
                    ui.add_space(6.0);
                    detail_ui(ui, &p, ed, deck, today, &mut card_changed, &mut delete_id, &mut duplicate_id, &mut reset_id);
                } else {
                    list_ui(ui, &p, ed, deck, today, &mut clicked, &mut new_card);
                }
            } else {
                egui::SidePanel::left("deck_cards")
                    .resizable(true)
                    .default_width(340.0)
                    .width_range(240.0..=540.0)
                    .frame(Frame::NONE)
                    .show_inside(ui, |ui| list_ui(ui, &p, ed, deck, today, &mut clicked, &mut new_card));
                egui::CentralPanel::default()
                    .frame(Frame::NONE.inner_margin(Margin { left: 20, right: 0, top: 0, bottom: 0 }))
                    .show_inside(ui, |ui| {
                        detail_ui(ui, &p, ed, deck, today, &mut card_changed, &mut delete_id, &mut duplicate_id, &mut reset_id)
                    });
            }
        }

        // ---- apply what the user did (UI closures are finished; `self` is free again) ----
        if back {
            self.go(Screen::Library);
            return;
        }
        if header_changed || card_changed {
            self.mark_dirty(deck_id);
        }
        if let Some(cid) = clicked {
            self.editor.selected = Some(cid);
            self.editor.narrow_detail = true;
        }
        if new_card {
            let c = Card::new("", "");
            let id = c.id;
            let d = &mut self.decks[di];
            d.cards.push(c);
            d.touch();
            self.editor.selected = Some(id);
            self.editor.narrow_detail = true;
            self.editor.focus_front = true;
            self.editor.search.clear();
            self.editor.scroll_to_end = true;
            self.editor.rev += 1;
            self.mark_dirty(deck_id);
        }
        if let Some(cid) = delete_id {
            let d = &mut self.decks[di];
            if let Some(pos) = d.cards.iter().position(|c| c.id == cid) {
                let removed = d.cards.remove(pos);
                d.touch();
                let next = d.cards.get(pos).or_else(|| d.cards.last()).map(|c| c.id);
                self.editor.last_deleted = Some((pos, removed));
                self.editor.selected = next;
                self.editor.narrow_detail = false;
                self.editor.rev += 1;
                self.mark_dirty(deck_id);
            }
        }
        if undo {
            if let Some((pos, card)) = self.editor.last_deleted.take() {
                let d = &mut self.decks[di];
                let at = pos.min(d.cards.len());
                let id = card.id;
                d.cards.insert(at, card);
                d.touch();
                self.editor.selected = Some(id);
                self.editor.rev += 1;
                self.mark_dirty(deck_id);
            }
        }
        if let Some(cid) = duplicate_id {
            let d = &mut self.decks[di];
            if let Some(pos) = d.cards.iter().position(|c| c.id == cid) {
                let mut copy = Card::new(d.cards[pos].front.clone(), d.cards[pos].back.clone());
                copy.tags = d.cards[pos].tags.clone();
                let id = copy.id;
                d.cards.insert(pos + 1, copy);
                d.touch();
                self.editor.selected = Some(id);
                self.editor.rev += 1;
                self.mark_dirty(deck_id);
            }
        }
        if let Some(cid) = reset_id {
            if let Some(c) = self.decks[di].card_mut(cid) {
                c.schedule = Schedule::default();
                c.touch();
                self.mark_dirty(deck_id);
            }
        }
        if study {
            self.start_study(deck_id, StudyMode::Due);
        }
        if practice {
            self.start_study(deck_id, StudyMode::All);
        }
        if export {
            self.dialog = Some(Dialog::Export { id: deck_id, kind: ExportKind::Apkg, progress: false });
        }
        if reset_deck {
            self.dialog = Some(Dialog::ResetDeck { id: deck_id, gems: false, tests: false });
        }
        self.settings.last_card = self.editor.selected;
    }
}

fn list_ui(ui: &mut Ui, p: &Palette, ed: &mut EditorState, deck: &Deck, today: DayNum, clicked: &mut Option<Uuid>, new_card: &mut bool) {
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 110.0).max(60.0);
        ui.add(TextEdit::singleline(&mut ed.search).hint_text(tr("Search cards")).desired_width(w));
        if button(ui, p, Kind::Primary, &tr("+ Card")).on_hover_text(tr("New card (Ctrl+N)")).clicked() {
            *new_card = true;
        }
    });
    ui.label(RichText::new(trf("{shown} of {total} cards", &[("shown", ed.filtered.len().to_string()), ("total", deck.cards.len().to_string())])).size(12.5).color(p.text_dim));
    ui.add_space(4.0);

    let row_h = 56.0;
    let total = ed.filtered.len();
    let mut area = egui::ScrollArea::vertical().id_salt("card_list").auto_shrink([false, false]);
    if ed.scroll_to_end {
        area = area.vertical_scroll_offset(row_h * total as f32);
        ed.scroll_to_end = false;
    }
    area.show_rows(ui, row_h, total, |ui, range| {
        for ri in range {
            let Some(&ci) = ed.filtered.get(ri) else { continue };
            let Some(card) = deck.cards.get(ci) else { continue };
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let selected = ed.selected == Some(card.id);
            let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            if selected {
                painter.rect_filled(rect, CornerRadius::same(10), p.accent_soft);
            } else if t > 0.0 {
                painter.rect_filled(rect, CornerRadius::same(10), p.surface_hover.gamma_multiply(t));
            }
            let front = vis(&preview(&card.front));
            let (front_text, front_color) = if front.is_empty() { (tr("(empty front)"), p.text_dim.gamma_multiply(0.7)) } else { (front, p.text) };
            painter.text(rect.left_top() + vec2(14.0, 19.0), Align2::LEFT_CENTER, front_text, FontId::proportional(15.0), if front_color == p.text { p.front } else { front_color });
            painter.text(rect.left_top() + vec2(14.0, 39.0), Align2::LEFT_CENTER, vis(&preview(&card.back)), FontId::proportional(12.5), p.back);
            let dot = if card.schedule.is_new() {
                p.accent
            } else if card.schedule.is_due(today) {
                p.warn
            } else {
                p.success
            };
            painter.circle_filled(rect.right_center() - vec2(16.0, 0.0), 4.0, dot);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *clicked = Some(card.id);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn detail_ui(
    ui: &mut Ui,
    p: &Palette,
    ed: &mut EditorState,
    deck: &mut Deck,
    today: DayNum,
    changed: &mut bool,
    delete_id: &mut Option<Uuid>,
    duplicate_id: &mut Option<Uuid>,
    reset_id: &mut Option<Uuid>,
) {
    let Some(ci) = ed.selected.and_then(|id| deck.cards.iter().position(|c| c.id == id)) else {
        ui.add_space(30.0);
        if deck.cards.is_empty() {
            widgets::empty_state(ui, p, &tr("This deck is empty"), &trl("Press \"+ Card\" (or Ctrl+N) to write your first card."));
        } else {
            widgets::empty_state(ui, p, &tr("Select a card"), &trl("Pick a card on the left to edit it."));
        }
        return;
    };
    let card = &mut deck.cards[ci];
    let id = card.id;
    let mut edited = false;

    egui::ScrollArea::vertical().id_salt("card_detail").auto_shrink([false, false]).show(ui, |ui| {
        ui.label(RichText::new(tr("FRONT - the term")).size(11.5).strong().color(p.front));
        let r = ui.add(TextEdit::multiline(&mut card.front).desired_rows(3).desired_width(f32::INFINITY).hint_text(tr("Term, question or prompt")));
        if ed.focus_front {
            r.request_focus();
            ed.focus_front = false;
        }
        edited |= r.changed();
        ui.add_space(10.0);

        ui.label(RichText::new(tr("BACK - the meaning")).size(11.5).strong().color(p.back));
        let r = ui.add(TextEdit::multiline(&mut card.back).desired_rows(7).desired_width(f32::INFINITY).hint_text(tr("Meaning, answer or explanation")));
        edited |= r.changed();
        ui.add_space(10.0);

        field_label(ui, p, &tr("TAGS (separated by spaces)"));
        if ed.tags_for != Some(id) {
            ed.tags_buf = card.tags.join(" ");
            ed.tags_for = Some(id);
        }
        let r = ui.add(TextEdit::singleline(&mut ed.tags_buf).hint_text(tr("e.g. verbs unit1")).desired_width(f32::INFINITY));
        if r.changed() {
            card.tags = ed.tags_buf.split_whitespace().map(str::to_string).collect();
            edited = true;
        }
        ui.add_space(12.0);

        let max_step = scheduler::max_step().to_string();
        let lapses = card.schedule.lapses.to_string();
        let status = match card.schedule.due {
            None => trl("New - not studied yet"),
            Some(d) if d <= today => trfl("Due now · step {step}/{max} · {lapses} lapse(s)", &[("step", card.schedule.step.to_string()), ("max", max_step), ("lapses", lapses)]),
            Some(d) => trfl("Next review in {days} day(s) · step {step}/{max} · {lapses} lapse(s)", &[("days", (d - today).to_string()), ("step", card.schedule.step.to_string()), ("max", max_step), ("lapses", lapses)]),
        };
        widgets::block(ui, &status, 13.0, p.text_dim, false);
        ui.add_space(12.0);

        ui.horizontal_wrapped(|ui| {
            if button(ui, p, Kind::Secondary, &tr("Duplicate")).clicked() {
                *duplicate_id = Some(id);
            }
            if button(ui, p, Kind::Ghost, &tr("Reset progress")).clicked() {
                *reset_id = Some(id);
            }
            if button(ui, p, Kind::Danger, &tr("Delete card")).clicked() {
                *delete_id = Some(id);
            }
        });
        // Persian / Arabic / Hebrew text is edited as plain letters; show how it will really look.
        if rtl::has_rtl(&card.front) || rtl::has_rtl(&card.back) {
            ui.add_space(14.0);
            field_label(ui, p, &tr("PREVIEW (as shown while studying)"));
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::block(ui, &card.front, 20.0, p.front, false);
                ui.separator();
                widgets::block(ui, &card.back, 17.0, p.back, false);
            });
        }
    });
    if edited {
        card.touch();
        *changed = true;
    }
}
