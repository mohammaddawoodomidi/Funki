// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The deck list: every deck with its progress, rewards and actions.

use super::dialogs::{Dialog, NameEditor};
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, ExportKind, Screen, Undo, icons};
use eframe::egui::{self, Align, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Ui};
use funki::core::library::{DueCounts, StudyScope};
use funki::core::order;
use funki::core::stats;

#[derive(Clone)]
pub struct Row {
    pub id: u64,
    pub name: String,
    /// Full name with `::`, used for ordering.
    pub full: String,
    pub depth: usize,
    pub cards: usize,
    pub passed: usize,
    pub gems: u64,
    pub resumable: bool,
    /// Practice time of the deck and its sub-decks, in seconds.
    pub seconds: u64,
    /// How long it took to pass every card, once that has happened.
    pub completed: Option<u64>,
    /// Place among the decks that share its parent, and how many there are.
    pub nth: usize,
    pub of: usize,
    /// The deck this one sits under, if it exists as a deck of its own.
    pub parent: Option<u64>,
    /// Direct sub-decks.
    pub kids: usize,
    /// Folded: its sub-decks are hidden (set while drawing).
    pub collapsed: bool,
    /// The deck colour (see `theme::deck_tint`).
    pub tint: u8,
    /// Set when a scheduled method is chosen: what is due now (sub-decks included).
    pub scheduled: bool,
    pub due: DueCounts,
}

#[derive(Default)]
pub struct State {
    /// What is shown, in display order.
    pub rows: Vec<Row>,
    /// Library revision the rows were built for; `u64::MAX` forces a rebuild.
    pub rows_revision: u64,
    /// The minute the counts of a scheduled method were taken; they go stale as cards fall due.
    pub built_minute: i64,
    pub base: Vec<Row>,
    pub order_key: (u64, usize),
    /// The deck being dragged by its handle.
    pub dragging: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Cards,
    List,
    Grid,
}

impl View {
    fn from_key(key: &str) -> View {
        match key {
            "list" => View::List,
            "grid" => View::Grid,
            _ => View::Cards,
        }
    }
    fn key(self) -> &'static str {
        match self {
            View::Cards => "cards",
            View::List => "list",
            View::Grid => "grid",
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Open(u64),
    Study(u64, StudyScope, bool),
    AddCard(u64),
    NewSubdeck(u64),
    Rename(u64),
    Export(u64, ExportKind),
    Delete(u64),
    Test(u64),
    Reset(u64),
    Clean(u64),
    Fold(u64),
}

/// One pass over all cards; parents add up their sub-decks.
fn build_rows(app: &App) -> Vec<Row> {
    let lib = &app.lib;
    let own: Vec<(usize, usize)> = lib
        .decks
        .iter()
        .map(|d| {
            let passed = d
                .cards
                .iter()
                .filter(|c| lib.progress.cards.get(&c.id).is_some_and(|p| p.passed))
                .count();
            (d.cards.len(), passed)
        })
        .collect();
    let scheduled = lib.settings.algorithm.is_scheduled();
    let algo = lib.settings.algorithm;
    let lowers: Vec<String> = lib.decks.iter().map(|d| d.name.to_lowercase()).collect();
    lib.decks
        .iter()
        .zip(&lowers)
        .map(|(d, lower)| {
            let prefix = format!("{lower}::");
            let (mut cards, mut passed, mut gems) = (0, 0, 0);
            for ((other, name), (c, p)) in lib.decks.iter().zip(&lowers).zip(&own) {
                if name == lower || name.starts_with(&prefix) {
                    cards += c;
                    passed += p;
                    gems += lib.progress.gems.get(&other.id).copied().unwrap_or(0);
                }
            }
            let time = lib.deck_time(d.id);
            Row {
                id: d.id,
                name: d.short_name().to_owned(),
                full: d.name.clone(),
                depth: d.depth(),
                cards,
                passed,
                gems,
                resumable: lib.progress.sessions.get(&d.id).is_some_and(|s| !s.is_finished() && (!s.is_scheduled() || (scheduled && s.algorithm() == algo))),
                seconds: time.0,
                completed: time.1,
                nth: 0,
                of: 1,
                parent: None,
                kids: 0,
                collapsed: false,
                tint: lib.deck_colour(d.id),
                scheduled,
                due: if scheduled { lib.due_counts(d.id) } else { DueCounts::default() },
            }
        })
        .collect()
}

fn items(rows: &[Row]) -> Vec<order::Item<'_>> {
    rows.iter().map(|r| order::Item { id: r.id, name: &r.full }).collect()
}

/// Rebuilds the rows when the library changed, and puts them in the chosen order.
pub fn ensure_rows(app: &mut App) {
    let key = (app.lib.revision, app.lib.settings.ui.deck_order.len());
    // Cards fall due as time passes without the library changing, so a scheduled method refreshes every minute.
    let minute = if app.lib.settings.algorithm.is_scheduled() { funki::core::model::now_ms() / 60_000 } else { 0 };
    if minute != app.home.built_minute {
        app.home.built_minute = minute;
        app.home.rows_revision = u64::MAX;
    }
    if app.home.rows_revision != app.lib.revision {
        app.home.base = build_rows(app);
        app.home.rows_revision = app.lib.revision;
    } else if app.home.order_key == key {
        return;
    }
    let custom = app.lib.settings.ui.deck_order.clone();
    let it = items(&app.home.base);
    let arranged = order::arrange(&it, &custom);
    let by_id: std::collections::HashMap<u64, &Row> = app.home.base.iter().map(|r| (r.id, r)).collect();
    let mut rows: Vec<Row> = arranged.iter().filter_map(|id| by_id.get(id).map(|r| (*r).clone())).collect();
    let parent_of = order::parents(&it);
    let mut kids: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    for parent in parent_of.values().flatten() {
        *kids.entry(*parent).or_default() += 1;
    }
    // Each deck's place among its siblings, counted in one pass (asking `order::siblings` per deck
    // would rebuild the whole parent map every time and make this quadratic).
    let mut seen: std::collections::HashMap<Option<u64>, usize> = std::collections::HashMap::new();
    let mut place: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    for id in &arranged {
        if let Some(parent) = parent_of.get(id) {
            let slot = seen.entry(*parent).or_default();
            place.insert(*id, *slot);
            *slot += 1;
        }
    }
    for row in &mut rows {
        row.parent = parent_of.get(&row.id).copied().flatten();
        row.kids = kids.get(&row.id).copied().unwrap_or(0);
        row.nth = place.get(&row.id).copied().unwrap_or(0);
        row.of = parent_of.get(&row.id).and_then(|p| seen.get(p)).copied().unwrap_or(0).max(1);
    }
    app.home.rows = rows;
    app.home.order_key = key;
}

/// Saves a hand-made order (and switches to it) so it survives a restart.
fn save_order(app: &mut App, order: Vec<u64>) {
    app.lib.settings.ui.deck_order = order;
    app.lib.mark_settings();
    // The count may not change, so make sure the next frame rebuilds.
    app.home.rows_revision = u64::MAX;
}

/// The rows to draw: everything under a folded deck is left out.
fn visible_rows(app: &App) -> Vec<Row> {
    let folded: std::collections::HashSet<u64> = app.lib.settings.ui.deck_collapsed.iter().copied().collect();
    let mut hidden: std::collections::HashSet<u64> = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(app.home.rows.len());
    for row in &app.home.rows {
        if row.parent.is_some_and(|p| hidden.contains(&p) || folded.contains(&p)) {
            hidden.insert(row.id);
            continue;
        }
        let mut row = row.clone();
        row.collapsed = row.kids > 0 && folded.contains(&row.id);
        out.push(row);
    }
    out
}

fn toggle_fold(app: &mut App, id: u64) {
    let list = &mut app.lib.settings.ui.deck_collapsed;
    if let Some(at) = list.iter().position(|x| *x == id) {
        list.remove(at);
    } else {
        list.push(id);
    }
    app.lib.mark_settings();
}

/// The fold arrow in front of a deck that has sub-decks; decks without any keep the same gap so
/// names line up.
fn fold_arrow(ui: &mut Ui, pal: &super::theme::Palette, rtl: bool, row: &Row, room: bool, slot: &std::cell::Cell<Option<Action>>) {
    if row.kids == 0 {
        if room {
            ui.add_space(26.0);
        }
        return;
    }
    let glyph = match (row.collapsed, rtl) {
        (false, _) => icons::CHEVRON_DOWN,
        (true, false) => icons::CHEVRON_RIGHT,
        (true, true) => icons::CHEVRON_LEFT,
    };
    let tip = if row.collapsed { t("deck.expand") } else { t("deck.collapse") };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(26.0, 28.0), Sense::click());
    let color = if r.hovered() { pal.accent } else { pal.muted };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, egui::FontId::new(16.0, super::theme::icons()), color);
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, !row.collapsed, tip));
    if r.on_hover_text(tip).clicked() {
        slot.set(Some(Action::Fold(row.id)));
    }
}

/// A reminder, on a folded deck, that decks are tucked away under it.
fn folded_note(ui: &mut Ui, pal: &super::theme::Palette, row: &Row) {
    if row.collapsed {
        widgets::chip_with_icon(ui, icons::FOLDER, &tf("deck.subdecks", &[&row.kids]), pal.muted, pal.raised);
    }
}

/// One of the view switches: an icon on a pill, lit when chosen.
fn view_button(ui: &mut Ui, pal: &super::theme::Palette, glyph: &str, on: bool, tip: &str) -> egui::Response {
    let (fg, bg) = if on { (pal.accent_text, pal.accent_soft) } else { (pal.muted, egui::Color32::TRANSPARENT) };
    let r = ui.add(egui::Button::new(widgets::icon_text(glyph, 17.0).color(fg)).fill(bg).corner_radius(10).min_size(egui::vec2(38.0, 34.0)));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, tip));
    r.on_hover_text(tip)
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ensure_rows(app);
    let pal = app.pal;
    let mut action = None;
    let mut new_deck = false;
    let mut import = false;
    let mut delete_all = false;
    let mut fold_all: Option<bool> = None;
    let view = View::from_key(&app.lib.settings.ui.deck_view);
    let mut new_view = view;
    let mut rects: Vec<(u64, Rect)> = Vec::new();
    let mut dragging = app.home.dragging;
    let mut started: Option<u64> = None;
    ScrollArea::vertical().id_salt("decks-page").auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 900.0, |ui| {
            App::flow(app.rtl, ui, |ui| {
                let total: usize = app.lib.decks.iter().map(|d| d.cards.len()).sum();
                let rtl = app.rtl;
                let title = |ui: &mut Ui| {
                    App::flow(rtl, ui, |ui| {
                        ui.label(bold_text(t("nav.cards"), 30.0));
                        ui.label(RichText::new(tf("home.subtitle", &[&app.lib.decks.len(), &total])).color(pal.muted));
                    });
                };
                let buttons = |ui: &mut Ui| {
                    if widgets::primary(ui, &pal, icons::PLUS, t("home.new_deck")).clicked() {
                        new_deck = true;
                    }
                    if widgets::soft(ui, &pal, icons::UPLOAD, t("home.import")).clicked() {
                        import = true;
                    }
                };
                if app.narrow {
                    title(ui);
                    ui.horizontal_wrapped(buttons);
                } else {
                    App::sides(app.rtl, ui, title, buttons);
                }
                ui.add_space(4.0);

                // Today at a glance, with the message of the day on the same line (below the
                // buttons) when the window is wide enough, and under it otherwise.
                let day = stats::today();
                let today = app.lib.today_answers(day);
                let (streak, _) = stats::streaks(&app.lib.progress.activity, day);
                let gems = app.lib.total_gems();
                let chips = |ui: &mut Ui| {
                    widgets::chip_with_icon(ui, icons::TARGET, &tf("home.today", &[&today.answers()]), pal.accent_text, pal.accent_soft);
                    widgets::chip_with_icon(ui, icons::FLAME, &tf("side.streak", &[&streak]), pal.repeat, pal.repeat_soft);
                    widgets::chip_with_icon(ui, icons::GEM, &tf("side.gems", &[&gems]), pal.pass, pal.pass_soft);
                };
                let row = ui.available_width();
                let beside = !app.narrow && !app.rtl && row >= 820.0 && app.lib.settings.daily.show;
                if beside {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        chips(ui);
                        let room = ui.available_width() - 16.0;
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            super::daily::card(app, ui, Some(room.clamp(200.0, 520.0)));
                        });
                    });
                } else {
                    ui.horizontal_wrapped(chips);
                    if app.lib.settings.daily.show {
                        ui.add_space(6.0);
                        super::daily::card(app, ui, None);
                    }
                }
                ui.add_space(8.0);

                if app.home.rows.is_empty() {
                    empty_state(app, ui);
                } else {
                    // How decks are shown and ordered, and the one-click clear-out.
                    ui.horizontal_wrapped(|ui| {
                        for (v, glyph, tip) in [(View::Cards, icons::ROWS_3, t("view.cards")), (View::List, icons::LIST, t("view.list")), (View::Grid, icons::LAYOUT_GRID, t("view.grid"))] {
                            if view_button(ui, &pal, glyph, view == v, tip).clicked() {
                                new_view = v;
                            }
                        }
                        ui.add_space(6.0);
                        if app.home.rows.iter().any(|r| r.kids > 0) {
                            let folded = !app.lib.settings.ui.deck_collapsed.is_empty();
                            let (glyph, label) = if folded { (icons::FOLDER_OPEN, t("deck.expand_all")) } else { (icons::FOLDER, t("deck.collapse_all")) };
                            if widgets::ghost(ui, &pal, glyph, label).clicked() {
                                fold_all = Some(!folded);
                            }
                        }
                        if widgets::ghost(ui, &pal, icons::TRASH_2, t("deck.delete_all")).clicked() {
                            delete_all = true;
                        }
                    });
                    ui.add_space(4.0);
                    ui.add_space(4.0);
                    let rows = visible_rows(app);
                    let room = rows.iter().any(|r| r.kids > 0);
                    match view {
                        View::Cards | View::List => {
                            for row in &rows {
                                let result = if view == View::Cards { deck_row(app, ui, row, room, &mut rects) } else { list_row(app, ui, row, room, &mut rects) };
                                if let Some(a) = result.0 {
                                    action = Some(a);
                                }
                                if result.1 {
                                    started = Some(row.id);
                                }
                            }
                        }
                        View::Grid => {
                            let gap = 12.0;
                            let min_w = 250.0;
                            let avail = ui.available_width();
                            let cols = (((avail + gap) / (min_w + gap)).floor() as usize).max(1);
                            let w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                            for chunk in rows.chunks(cols) {
                                let layout = if rtl { Layout::right_to_left(Align::Min) } else { Layout::left_to_right(Align::Min) };
                                ui.allocate_ui_with_layout(egui::vec2(avail, 0.0), layout, |ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                                    for row in chunk {
                                        ui.allocate_ui_with_layout(egui::vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                                            let result = tile(app, ui, row, w, room, &mut rects);
                                            if let Some(a) = result.0 {
                                                action = Some(a);
                                            }
                                            if result.1 {
                                                started = Some(row.id);
                                            }
                                        });
                                    }
                                });
                                ui.add_space(gap);
                            }
                        }
                    }
                }
                ui.add_space(24.0);
            });
        });
        // Dragging near the top or bottom edge scrolls the list.
        if dragging.is_some() || started.is_some() {
            let clip = ui.clip_rect();
            if let Some(p) = ui.ctx().pointer_latest_pos() {
                if p.y < clip.top() + 48.0 {
                    ui.scroll_with_delta(egui::vec2(0.0, 16.0));
                } else if p.y > clip.bottom() - 48.0 {
                    ui.scroll_with_delta(egui::vec2(0.0, -16.0));
                }
            }
            ui.ctx().request_repaint();
        }
    });

    let ctx = ui.ctx().clone();
    // --- drag and drop: the deck follows the pointer to the nearest sibling's place
    if started.is_some() {
        dragging = started;
    }
    if let Some(id) = dragging {
        let it = items(&app.home.base);
        let arranged: Vec<u64> = app.home.rows.iter().map(|r| r.id).collect();
        let group = order::siblings(&it, &arranged, id);
        let pointer = ctx.pointer_latest_pos();
        let target = pointer.and_then(|p| {
            rects
                .iter()
                .filter(|(other, _)| group.contains(other))
                .min_by(|a, b| {
                    let da = if a.1.contains(p) { 0.0 } else { a.1.center().distance(p) };
                    let db = if b.1.contains(p) { 0.0 } else { b.1.center().distance(p) };
                    da.total_cmp(&db)
                })
                .map(|(other, rect)| (*other, *rect))
        });
        let released = !ctx.input(|i| i.pointer.any_down());
        let cancelled = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if let Some((_, rect)) = target {
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("deck-drop"));
            ctx.layer_painter(layer).rect_stroke(rect.expand(2.0), 14, egui::Stroke::new(3.0, pal.accent), egui::StrokeKind::Outside);
            if let (Some(p), Some(row)) = (pointer, app.home.rows.iter().find(|r| r.id == id)) {
                let painter = ctx.layer_painter(layer);
                let galley = painter.layout_no_wrap(row.name.clone(), egui::FontId::new(15.0, super::theme::bold()), pal.on_accent);
                let box_rect = Rect::from_min_size(p + egui::vec2(14.0, 10.0), galley.size() + egui::vec2(20.0, 12.0));
                painter.rect_filled(box_rect, 10, pal.accent);
                painter.galley(box_rect.min + egui::vec2(10.0, 6.0), galley, pal.on_accent);
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if cancelled {
            dragging = None;
        } else if released {
            if let Some((other, _)) = target
                && other != id
                && let Some(to) = group.iter().position(|x| *x == other)
            {
                let saved = order::move_to(&it, &arranged, id, to);
                save_order(app, saved);
            }
            dragging = None;
        }
        ctx.request_repaint();
    }
    app.home.dragging = dragging;

    if new_view != view {
        app.lib.settings.ui.deck_view = new_view.key().to_owned();
        app.lib.mark_settings();
    }
    if new_deck {
        app.dialog = Some(Dialog::NewDeck(NameEditor::new(String::new(), None)));
    }
    if import {
        app.pick_import(&ctx);
    }
    if delete_all {
        app.dialog = Some(Dialog::DeleteAllDecks);
    }
    if let Some(collapse) = fold_all {
        app.lib.settings.ui.deck_collapsed = if collapse { app.home.rows.iter().filter(|r| r.kids > 0).map(|r| r.id).collect() } else { Vec::new() };
        app.lib.mark_settings();
    }
    if let Some(a) = action {
        run(app, a, &ctx);
    }
}

fn empty_state(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icons::SPARKLES).font(egui::FontId::new(46.0, super::theme::icons())).color(pal.accent));
        ui.add_space(6.0);
        ui.label(bold_text(t("home.empty_title"), 22.0));
        ui.add(egui::Label::new(RichText::new(t("home.empty_body")).color(pal.muted)).wrap());
        ui.label(RichText::new(t("home.drop_hint")).color(pal.muted).size(13.0));
    });
}

/// The title and buttons all three views share.
struct Parts {
    main_scope: StudyScope,
    open_cards: usize,
    main_action: Action,
}

fn parts(row: &Row) -> Parts {
    let open_cards = row.cards - row.passed;
    let main_scope = if row.scheduled {
        StudyScope::Due
    } else if open_cards > 0 && row.passed > 0 {
        StudyScope::NotPassed
    } else {
        StudyScope::All
    };
    Parts { main_scope, open_cards, main_action: Action::Study(row.id, main_scope, row.resumable) }
}

/// The grip that starts a drag; returns true on the frame the drag begins.
fn handle(ui: &mut Ui, pal: &super::theme::Palette) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(20.0, 28.0), Sense::drag());
    let color = if r.hovered() || r.dragged() { pal.accent } else { pal.muted };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icons::MOVE, egui::FontId::new(15.0, super::theme::icons()), color);
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("sort.drag")));
    r.on_hover_text(t("sort.drag")).drag_started()
}

/// The deck's "more" menu.
fn menu(ui: &mut Ui, pal: &super::theme::Palette, row: &Row, p: &Parts, slot: &std::cell::Cell<Option<Action>>) {
    ui.menu_button(widgets::icon_text(icons::ELLIPSIS, 18.0), |ui| {
        ui.set_min_width(210.0);
        let item = |ui: &mut Ui, glyph: &str, key: &'static str, a: Action, enabled: bool| {
            let button = egui::Button::new(widgets::icon_label(glyph, t(key), 15.0, pal.text)).frame(false).min_size(egui::vec2(ui.available_width(), 32.0));
            if ui.add_enabled(enabled, button).clicked() {
                slot.set(Some(a));
                ui.close();
            }
        };
        item(ui, icons::BOOK_OPEN, "deck.browse", Action::Open(row.id), true);
        item(ui, icons::PLUS, "deck.add_card", Action::AddCard(row.id), true);
        item(ui, icons::FOLDER_PLUS, "deck.new_sub", Action::NewSubdeck(row.id), true);
        ui.separator();
        // Only what the big button doesn't already do.
        let mut study_items = false;
        if row.cards > 0 && (row.resumable || p.main_scope != StudyScope::All) {
            let key = if row.scheduled { "deck.practise_free" } else { "deck.study_all" };
            item(ui, icons::LAYERS, key, Action::Study(row.id, StudyScope::All, false), true);
            study_items = true;
        }
        if row.cards > 0 && !row.scheduled && row.resumable && p.open_cards > 0 && row.passed > 0 {
            item(ui, icons::TARGET, "deck.study_open", Action::Study(row.id, StudyScope::NotPassed, false), true);
            study_items = true;
        }
        if row.cards > 0 {
            item(ui, icons::LIST_CHECKS, "deck.test", Action::Test(row.id), true);
            study_items = true;
        }
        if study_items {
            ui.separator();
        }
        item(ui, icons::PENCIL, "deck.rename", Action::Rename(row.id), true);
        item(ui, icons::FILE_DOWN, "deck.export_apkg", Action::Export(row.id, ExportKind::Apkg), true);
        ui.separator();
        item(ui, icons::WAND_SPARKLES, "deck.clean", Action::Clean(row.id), true);
        item(ui, icons::ROTATE_CCW, "reset.button", Action::Reset(row.id), true);
        item(ui, icons::TRASH_2, "deck.delete", Action::Delete(row.id), true);
    });
}

fn play_button(ui: &mut Ui, pal: &super::theme::Palette, row: &Row, slot: &std::cell::Cell<Option<Action>>, p: &Parts, full: bool) {
    let label = if row.resumable { t("deck.continue") } else { t("deck.study") };
    ui.add_enabled_ui(row.cards > 0, |ui| {
        let clicked = if full {
            widgets::primary(ui, pal, icons::PLAY, label).clicked()
        } else {
            widgets::icon_button(ui, pal, icons::PLAY, label).clicked()
        };
        if clicked {
            slot.set(Some(p.main_action));
        }
    });
}

fn deck_title(ui: &mut Ui, row: &Row, p: &Parts, slot: &std::cell::Cell<Option<Action>>, size: f32) {
    let label = egui::Label::new(bold_text(&row.name, size)).truncate().sense(Sense::click());
    let r = ui.add(label).on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        // The title does what the big button does; an empty deck opens instead.
        slot.set(Some(if row.cards > 0 { p.main_action } else { Action::Open(row.id) }));
    }
}

/// What a scheduled method has waiting in the deck.
fn due_chip(ui: &mut Ui, pal: &super::theme::Palette, row: &Row) {
    if !row.scheduled || row.cards == 0 {
        return;
    }
    let waiting = row.due.learning + row.due.review;
    if row.due.total() == 0 {
        widgets::chip_with_icon(ui, icons::CHECK, t("deck.caught_up"), pal.pass, pal.pass_soft);
    } else {
        let text = format!("{} · {}", tf("deck.due", &[&waiting]), tf("deck.new_count", &[&row.due.new]));
        widgets::chip_with_icon(ui, icons::CLOCK, &text, pal.accent_text, pal.accent_soft);
    }
}

fn meta_chips(ui: &mut Ui, pal: &super::theme::Palette, row: &Row) {
    ui.label(RichText::new(tf("deck.meta", &[&row.cards, &row.passed])).color(pal.muted).size(13.5));
    folded_note(ui, pal, row);
    due_chip(ui, pal, row);
    if row.gems > 0 {
        let (jar, _, _) = stats::jar(row.gems);
        widgets::chip_with_icon(ui, icons::GEM, &format!("{} · {}", row.gems, tf("deck.level", &[&(jar + 1)])), pal.accent_text, pal.accent_soft);
    }
    if row.seconds > 0 {
        widgets::chip_with_icon(ui, icons::CLOCK, &widgets::duration(row.seconds), pal.muted, pal.raised);
    }
    if let Some(done) = row.completed {
        widgets::chip_with_icon(ui, icons::TROPHY, &tf("time.completed", &[&widgets::duration(done)]), pal.pass, pal.pass_soft);
    }
}

fn fraction_of(row: &Row) -> f32 {
    if row.cards == 0 { 0.0 } else { row.passed as f32 / row.cards as f32 }
}

/// The roomy card: title, buttons, chips and a progress bar. Returns the action and whether a drag began.
fn deck_row(app: &App, ui: &mut Ui, row: &Row, room: bool, rects: &mut Vec<(u64, Rect)>) -> (Option<Action>, bool) {
    let pal = app.pal;
    let mut action = None;
    let mut drag = false;
    let indent = (row.depth as f32 * 16.0).min(64.0);
    ui.horizontal(|ui| {
        ui.add_space(indent);
        ui.vertical(|ui| {
            let (fill, line) = super::theme::deck_tint(&pal, row.tint);
            let frame = Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0, if app.home.dragging == Some(row.id) { pal.accent } else { line }))
                .corner_radius(14)
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let slot: std::cell::Cell<Option<Action>> = std::cell::Cell::new(None);
                    let p = parts(row);
                    let mut name = |ui: &mut Ui| {
                        App::row(app.rtl, ui, |ui| {
                            fold_arrow(ui, &pal, app.rtl, row, room, &slot);
                            drag |= handle(ui, &pal);
                            deck_title(ui, row, &p, &slot, 17.0);
                        });
                    };
                    let buttons = |ui: &mut Ui| {
                        menu(ui, &pal, row, &p, &slot);
                        play_button(ui, &pal, row, &slot, &p, true);
                    };
                    if app.narrow && row.name.chars().count() > 18 {
                        // Long names get a line of their own so nothing is cut off.
                        name(ui);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| buttons(ui));
                    } else {
                        App::sides(app.rtl, ui, name, buttons);
                    }
                    if let Some(a) = slot.take() {
                        action = Some(a);
                    }
                    ui.horizontal_wrapped(|ui| meta_chips(ui, &pal, row));
                    let fraction = fraction_of(row);
                    widgets::progress_bar(ui, fraction, 7.0, if fraction >= 1.0 { pal.pass } else { pal.accent }, pal.raised);
                });
            rects.push((row.id, frame.response.rect));
        });
    });
    (action, drag)
}

/// One slim line per deck, for long collections.
fn list_row(app: &App, ui: &mut Ui, row: &Row, room: bool, rects: &mut Vec<(u64, Rect)>) -> (Option<Action>, bool) {
    let pal = app.pal;
    let mut action = None;
    let mut drag = false;
    let indent = (row.depth as f32 * 16.0).min(64.0);
    ui.horizontal(|ui| {
        ui.add_space(indent);
        ui.vertical(|ui| {
            let (fill, line) = super::theme::deck_tint(&pal, row.tint);
            let frame = Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0, if app.home.dragging == Some(row.id) { pal.accent } else { line }))
                .corner_radius(12)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let slot: std::cell::Cell<Option<Action>> = std::cell::Cell::new(None);
                    let p = parts(row);
                    let name = |ui: &mut Ui| {
                        App::row(app.rtl, ui, |ui| {
                            fold_arrow(ui, &pal, app.rtl, row, room, &slot);
                            drag |= handle(ui, &pal);
                            deck_title(ui, row, &p, &slot, 15.5);
                        });
                    };
                    let buttons = |ui: &mut Ui| {
                        menu(ui, &pal, row, &p, &slot);
                        play_button(ui, &pal, row, &slot, &p, false);
                        let fraction = fraction_of(row);
                        if !app.compact {
                            folded_note(ui, &pal, row);
                            due_chip(ui, &pal, row);
                            ui.label(RichText::new(format!("{}/{}", row.passed, row.cards)).color(pal.muted).size(13.0));
                        }
                        if !app.narrow {
                            ui.allocate_ui(egui::vec2(90.0, 8.0), |ui| {
                                widgets::progress_bar(ui, fraction, 6.0, if fraction >= 1.0 { pal.pass } else { pal.accent }, pal.raised);
                            });
                        }
                    };
                    App::sides(app.rtl, ui, name, buttons);
                    if let Some(a) = slot.take() {
                        action = Some(a);
                    }
                });
            rects.push((row.id, frame.response.rect));
        });
    });
    ui.add_space(2.0);
    (action, drag)
}

/// A tile for the grid view.
fn tile(app: &App, ui: &mut Ui, row: &Row, width: f32, room: bool, rects: &mut Vec<(u64, Rect)>) -> (Option<Action>, bool) {
    let pal = app.pal;
    let mut action = None;
    let mut drag = false;
    let (fill, line) = super::theme::deck_tint(&pal, row.tint);
    let frame = Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, if app.home.dragging == Some(row.id) { pal.accent } else { line }))
        .corner_radius(16)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(width - 24.0);
            ui.set_min_height(132.0);
            let slot: std::cell::Cell<Option<Action>> = std::cell::Cell::new(None);
            let p = parts(row);
            let name = |ui: &mut Ui| {
                App::row(app.rtl, ui, |ui| {
                    fold_arrow(ui, &pal, app.rtl, row, room, &slot);
                    drag |= handle(ui, &pal);
                    deck_title(ui, row, &p, &slot, 16.0);
                });
            };
            App::sides(app.rtl, ui, name, |ui| menu(ui, &pal, row, &p, &slot));
            if row.depth > 0 {
                let parent = row.full.rsplit_once("::").map_or("", |x| x.0);
                ui.add(egui::Label::new(RichText::new(parent).color(pal.muted).size(12.0)).truncate());
            } else {
                // Keep every tile in a row the same height.
                ui.label(RichText::new(" ").size(12.0));
            }
            ui.add_space(4.0);
            ui.label(RichText::new(tf("deck.meta", &[&row.cards, &row.passed])).color(pal.muted).size(13.5));
            let fraction = fraction_of(row);
            ui.add_space(2.0);
            widgets::progress_bar(ui, fraction, 7.0, if fraction >= 1.0 { pal.pass } else { pal.accent }, pal.raised);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                play_button(ui, &pal, row, &slot, &p, true);
                folded_note(ui, &pal, row);
                due_chip(ui, &pal, row);
                if row.gems > 0 {
                    widgets::chip_with_icon(ui, icons::GEM, &row.gems.to_string(), pal.accent_text, pal.accent_soft);
                }
            });
            if let Some(a) = slot.take() {
                action = Some(a);
            }
        });
    rects.push((row.id, frame.response.rect));
    (action, drag)
}

fn run(app: &mut App, action: Action, ctx: &egui::Context) {
    match action {
        Action::Open(id) => {
            app.browse = super::browse::State::default();
            app.screen = Screen::Deck(id);
        }
        Action::Study(id, scope, resume) => app.start_study(id, scope, resume, ctx),
        Action::AddCard(id) => {
            app.dialog = Some(Dialog::EditCard(Box::new(super::dialogs::CardEditor::new(id))));
        }
        Action::NewSubdeck(id) => {
            // A new sub-deck should not appear hidden.
            app.lib.settings.ui.deck_collapsed.retain(|x| *x != id);
            app.lib.mark_settings();
            let parent = app.lib.deck(id).map(|d| d.name.clone()).unwrap_or_default();
            app.dialog = Some(Dialog::NewDeck(NameEditor::new(format!("{parent}::"), None)));
        }
        Action::Rename(id) => {
            let name = app.lib.deck(id).map(|d| d.name.clone()).unwrap_or_default();
            app.dialog = Some(Dialog::RenameDeck(id, NameEditor::new(name, Some(id))));
        }
        Action::Export(id, kind) => app.pick_export(kind, id, ctx),
        Action::Delete(id) => app.dialog = Some(Dialog::DeleteDeck(id)),
        Action::Test(id) => {
            app.quiz.select(id);
            app.screen = Screen::Retention;
        }
        Action::Clean(id) => {
            let plan = app.lib.clean_plan(Some(id));
            app.dialog = Some(Dialog::Clean { deck: Some(id), plan });
        }
        Action::Reset(id) => app.dialog = Some(Dialog::ResetDeck(super::dialogs::ResetDialog::new(id))),
        Action::Fold(id) => toggle_fold(app, id),
    }
}

impl App {
    pub fn delete_all_decks_now(&mut self, ctx: &egui::Context) {
        let removed = self.lib.delete_all_decks();
        self.home.rows_revision = u64::MAX;
        if matches!(self.screen, Screen::Deck(_)) {
            self.screen = Screen::Decks;
        }
        self.study = None;
        self.say_undo(t("deck.deleted_all"), Undo::Decks(removed), ctx);
    }

    pub fn delete_deck_now(&mut self, id: u64, ctx: &egui::Context) {
        let name = self.lib.deck(id).map(|d| d.name.clone()).unwrap_or_default();
        let removed = self.lib.delete_deck(id);
        self.home.rows_revision = u64::MAX;
        if matches!(self.screen, Screen::Deck(_)) {
            self.screen = Screen::Decks;
        }
        self.say_undo(&tf("deck.deleted", &[&name]), Undo::Decks(removed), ctx);
    }
}
