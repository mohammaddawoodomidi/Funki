// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Free-form note taking. Notes are Markdown; they are separate from flashcards
//! but can be turned into cards.
//!
//! The tab has two pages. The **library** shows every note as a card (or a row)
//! with a rail of sections and folders beside it; opening a note replaces the
//! library with a **full-page editor** and a way back.

use super::dialogs::{Dialog, modal};
use super::i18n::{t, tf};
use super::theme;
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{
    self, Align, Color32, FontId, Id, Layout, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder,
    text::{CCursor, CCursorRange, LayoutJob},
    vec2,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use funki::core::extract::{self, Candidate, Options};
use funki::core::html;
use funki::core::model::{Note, now_ms};
use std::collections::HashSet;

const WEEK_MS: i64 = 7 * 24 * 3600 * 1000;

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Edit,
    Split,
    Preview,
}

#[derive(Clone, PartialEq, Eq, Default)]
enum Section {
    #[default]
    All,
    Pinned,
    Recent,
    Folder(String),
    Trash,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Sort {
    #[default]
    Modified,
    Created,
    Title,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Grid,
    List,
}

#[derive(Default, Clone)]
struct Counts {
    all: usize,
    pinned: usize,
    recent: usize,
    trash: usize,
    folders: Vec<(String, usize)>,
}

#[derive(Default)]
pub struct State {
    /// The note open in the editor page; `None` shows the library.
    selected: Option<u64>,
    query: String,
    section: Section,
    sort: Sort,
    view: View,
    mode: Mode,
    cache: Option<CommonMarkCache>,
    key: Option<(String, Section, Sort, u64)>,
    visible: Vec<u64>,
    counts: Counts,
    new_folder: String,
}

impl State {
    /// Writes the choices worth keeping into `prefs`.
    pub fn save_prefs(&self, prefs: &mut funki::core::model::UiPrefs) {
        prefs.notes_view = if self.view == View::List { "list" } else { "grid" }.into();
        prefs.notes_sort = match self.sort {
            Sort::Modified => "modified",
            Sort::Created => "created",
            Sort::Title => "title",
        }
        .into();
        prefs.notes_mode = match self.mode {
            Mode::Edit => "write",
            Mode::Split => "split",
            Mode::Preview => "preview",
        }
        .into();
        prefs.notes_section = match &self.section {
            Section::Pinned => "pinned".into(),
            Section::Recent => "recent".into(),
            Section::Folder(f) => format!("folder:{f}"),
            // The bin is a place to visit, not one to be dropped back into.
            Section::All | Section::Trash => "all".into(),
        };
    }

    pub fn load_prefs(&mut self, prefs: &funki::core::model::UiPrefs) {
        self.view = if prefs.notes_view == "list" { View::List } else { View::Grid };
        self.sort = match prefs.notes_sort.as_str() {
            "created" => Sort::Created,
            "title" => Sort::Title,
            _ => Sort::Modified,
        };
        self.mode = match prefs.notes_mode.as_str() {
            "split" => Mode::Split,
            "preview" => Mode::Preview,
            _ => Mode::Edit,
        };
        self.section = match prefs.notes_section.as_str() {
            "pinned" => Section::Pinned,
            "recent" => Section::Recent,
            other => other.strip_prefix("folder:").map_or(Section::All, |f| Section::Folder(f.to_owned())),
        };
        self.key = None;
    }
}

fn refresh(app: &mut App) {
    let key = (app.notes.query.clone(), app.notes.section.clone(), app.notes.sort, app.lib.revision);
    if app.notes.key.as_ref() == Some(&key) {
        return;
    }
    let now = now_ms();
    let needle = app.notes.query.trim().to_lowercase();
    let section = app.notes.section.clone();
    let mut counts = Counts::default();
    let mut folders: std::collections::BTreeMap<String, usize> = Default::default();
    let mut notes: Vec<&Note> = Vec::new();
    for n in &app.lib.notes {
        if n.trashed.is_some() {
            counts.trash += 1;
        } else {
            counts.all += 1;
            counts.pinned += usize::from(n.pinned);
            counts.recent += usize::from(n.modified >= now - WEEK_MS);
            if !n.folder.is_empty() {
                *folders.entry(n.folder.clone()).or_default() += 1;
            }
        }
        let in_section = match &section {
            Section::Trash => n.trashed.is_some(),
            _ if n.trashed.is_some() => false,
            Section::All => true,
            Section::Pinned => n.pinned,
            Section::Recent => n.modified >= now - WEEK_MS,
            Section::Folder(f) => &n.folder == f,
        };
        if in_section && (needle.is_empty() || n.title.to_lowercase().contains(&needle) || n.body.to_lowercase().contains(&needle)) {
            notes.push(n);
        }
    }
    let sort = app.notes.sort;
    notes.sort_by(|a, b| {
        b.pinned.cmp(&a.pinned).then_with(|| match sort {
            Sort::Modified => b.modified.cmp(&a.modified),
            Sort::Created => b.created.cmp(&a.created),
            Sort::Title => a.display_title().to_lowercase().cmp(&b.display_title().to_lowercase()),
        })
    });
    app.notes.visible = notes.iter().map(|n| n.id).collect();
    counts.folders = folders.into_iter().collect();
    // A folder that has just emptied is no longer a place to be.
    if let Section::Folder(f) = &app.notes.section
        && !counts.folders.iter().any(|(name, _)| name == f)
    {
        app.notes.section = Section::All;
        app.notes.key = None;
    } else {
        app.notes.key = Some(key);
    }
    app.notes.counts = counts;
}

/// Whether a note is open in the full-page editor.
pub fn is_editing(app: &App) -> bool {
    app.notes.selected.is_some()
}

/// Used by the screenshot hook in `dev.rs`.
#[cfg(feature = "dev")]
pub fn dev_open_first(app: &mut App) {
    app.notes.selected = app.lib.notes.first().map(|n| n.id);
}

/// Used by the screenshot hook in `dev.rs`.
#[cfg(feature = "dev")]
pub fn dev_list_view(app: &mut App) {
    app.notes.view = View::List;
}

impl State {
    /// Backspace on an open note returns to the library.
    pub fn back(&mut self) -> bool {
        self.selected.take().is_some()
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    refresh(app);
    if app.notes.selected.is_some_and(|id| app.lib.note(id).is_none()) {
        app.notes.selected = None;
    }
    if app.notes.selected.is_some() {
        page(app, ui);
        return;
    }
    let avail = ui.available_rect_before_wrap();
    if app.narrow {
        ui.scope_builder(UiBuilder::new().max_rect(avail), |ui| main_pane(app, ui));
        return;
    }
    let rail_w = 214.0;
    let gap = 22.0;
    let (rail_rect, main_rect) = if app.rtl {
        (
            Rect::from_min_size(egui::pos2(avail.right() - rail_w, avail.top()), vec2(rail_w, avail.height())),
            Rect::from_min_max(avail.min, egui::pos2(avail.right() - rail_w - gap, avail.bottom())),
        )
    } else {
        (
            Rect::from_min_size(avail.min, vec2(rail_w, avail.height())),
            Rect::from_min_max(egui::pos2(avail.left() + rail_w + gap, avail.top()), avail.max),
        )
    };
    ui.scope_builder(UiBuilder::new().max_rect(rail_rect), |ui| rail(app, ui));
    ui.scope_builder(UiBuilder::new().max_rect(main_rect), |ui| main_pane(app, ui));
}

fn new_note(app: &mut App) {
    let folder = match &app.notes.section {
        Section::Folder(f) => f.clone(),
        _ => String::new(),
    };
    let id = app.lib.create_note(&folder, "", "");
    if app.notes.section == Section::Trash {
        app.notes.section = Section::All;
    }
    app.notes.selected = Some(id);
    app.notes.mode = Mode::Edit;
}

// ---------------------------------------------------------------- library

fn section_title(app: &App) -> String {
    match &app.notes.section {
        Section::All => t("notes.all_notes").to_owned(),
        Section::Pinned => t("notes.pinned").to_owned(),
        Section::Recent => t("notes.recent").to_owned(),
        Section::Folder(f) => f.clone(),
        Section::Trash => t("notes.trash").to_owned(),
    }
}

/// One selectable line of the side rail: icon, name and a count.
fn rail_item(ui: &mut Ui, app_pal: &theme::Palette, rtl: bool, glyph: &str, label: &str, count: usize, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    if on || response.hovered() {
        ui.painter().rect_filled(rect, 11, if on { app_pal.accent_soft } else { app_pal.raised });
    }
    let fg = if on { app_pal.accent_text } else { app_pal.text };
    let (edge, side) = if rtl { (rect.right() - 12.0, Align2::RIGHT_CENTER) } else { (rect.left() + 12.0, Align2::LEFT_CENTER) };
    ui.painter().text(egui::pos2(edge, rect.center().y), side, glyph, FontId::new(16.0, theme::icons()), fg);
    let count_edge = if rtl { rect.left() + 12.0 } else { rect.right() - 12.0 };
    let count_text = count.to_string();
    let count_galley = ui.painter().layout_no_wrap(count_text, FontId::proportional(12.5), app_pal.muted);
    let count_w = count_galley.size().x;
    let count_pos = if rtl { egui::pos2(count_edge, rect.center().y - count_galley.size().y / 2.0) } else { egui::pos2(count_edge - count_w, rect.center().y - count_galley.size().y / 2.0) };
    ui.painter().galley(count_pos, count_galley, app_pal.muted);
    let font = if on { FontId::new(15.0, theme::bold()) } else { FontId::proportional(15.0) };
    let label_rect = if rtl {
        Rect::from_min_max(egui::pos2(rect.left() + count_w + 22.0, rect.top()), egui::pos2(rect.right() - 38.0, rect.bottom()))
    } else {
        Rect::from_min_max(egui::pos2(rect.left() + 38.0, rect.top()), egui::pos2(rect.right() - count_w - 22.0, rect.bottom()))
    };
    let painter = ui.painter().with_clip_rect(label_rect);
    let (anchor, x) = if rtl { (Align2::RIGHT_CENTER, label_rect.right()) } else { (Align2::LEFT_CENTER, label_rect.left()) };
    painter.text(egui::pos2(x, rect.center().y), anchor, label, font, fg);
    response.clicked()
}

use egui::Align2;

fn rail(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    ScrollArea::vertical().id_salt("notes-rail").auto_shrink([false, false]).show(ui, |ui| {
        App::flow(rtl, ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(bold_text(t("nav.notes"), 28.0));
            ui.add_space(8.0);
            if widgets::primary(ui, &pal, icons::PLUS, t("notes.new")).clicked() {
                new_note(app);
            }
            ui.add_space(14.0);
            let counts = app.notes.counts.clone();
            let mut go = None;
            ui.label(RichText::new(t("notes.library")).color(pal.muted).size(12.0));
            for (section, glyph, label, n) in [
                (Section::All, icons::FILE_TEXT, t("notes.all_notes"), counts.all),
                (Section::Pinned, icons::PIN, t("notes.pinned"), counts.pinned),
                (Section::Recent, icons::HISTORY, t("notes.recent"), counts.recent),
            ] {
                if rail_item(ui, &pal, rtl, glyph, label, n, app.notes.section == section) {
                    go = Some(section);
                }
            }
            if !counts.folders.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new(t("notes.folders")).color(pal.muted).size(12.0));
                for (name, n) in &counts.folders {
                    let section = Section::Folder(name.clone());
                    if rail_item(ui, &pal, rtl, icons::FOLDER, name, *n, app.notes.section == section) {
                        go = Some(section);
                    }
                }
            }
            ui.add_space(12.0);
            if rail_item(ui, &pal, rtl, icons::TRASH_2, t("notes.trash"), counts.trash, app.notes.section == Section::Trash) {
                go = Some(Section::Trash);
            }
            if let Some(section) = go {
                app.notes.section = section;
            }
        });
    });
}

/// Sections as a scrolling row of chips, for windows too narrow for the rail.
fn section_chips(app: &mut App, ui: &mut Ui) {
    let counts = app.notes.counts.clone();
    let mut go = None;
    ScrollArea::horizontal().id_salt("notes-chips").auto_shrink([false, true]).show(ui, |ui| {
        App::row(app.rtl, ui, |ui| {
            let mut chip = |ui: &mut Ui, section: Section, label: String| {
                if widgets::choice(ui, &app.pal, label, app.notes.section == section).clicked() {
                    go = Some(section);
                }
            };
            chip(ui, Section::All, format!("{} ({})", t("notes.all_notes"), counts.all));
            chip(ui, Section::Pinned, format!("{} ({})", t("notes.pinned"), counts.pinned));
            chip(ui, Section::Recent, t("notes.recent").to_owned());
            for (name, n) in &counts.folders {
                chip(ui, Section::Folder(name.clone()), format!("{name} ({n})"));
            }
            chip(ui, Section::Trash, format!("{} ({})", t("notes.trash"), counts.trash));
        });
    });
    if let Some(section) = go {
        app.notes.section = section;
    }
}

fn main_pane(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let narrow = app.narrow;
    App::flow(rtl, ui, |ui| {
        if narrow {
            App::sides(
                rtl,
                ui,
                |ui| {
                    ui.add(egui::Label::new(bold_text(t("nav.notes"), 26.0)).truncate());
                },
                |ui| {
                    if widgets::primary(ui, &pal, icons::PLUS, if app.compact { "" } else { t("notes.new") }).clicked() {
                        new_note(app);
                    }
                },
            );
            section_chips(app, ui);
        }
        // Search, sort and layout: the controls take their room first, the search field the rest.
        let layout = if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
        let size = vec2(ui.available_width(), 38.0);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            for (v, glyph, tip) in [(View::List, icons::ROWS_3, "notes.list"), (View::Grid, icons::LAYOUT_GRID, "notes.grid")] {
                let on = app.notes.view == v;
                let r = ui.add(egui::Button::new(widgets::icon_text(glyph, 16.0).color(if on { pal.accent_text } else { pal.muted })).fill(if on { pal.accent_soft } else { Color32::TRANSPARENT }).min_size(vec2(36.0, 36.0)).corner_radius(10));
                if r.on_hover_text(t(tip)).clicked() {
                    app.notes.view = v;
                }
            }
            let sort_label = match app.notes.sort {
                Sort::Modified => t("notes.sort_modified"),
                Sort::Created => t("notes.sort_created"),
                Sort::Title => t("notes.sort_title"),
            };
            ui.menu_button(widgets::icon_label(icons::ARROW_DOWN_UP, if app.compact { "" } else { sort_label }, 14.0, pal.text), |ui| {
                for (s, key) in [(Sort::Modified, "notes.sort_modified"), (Sort::Created, "notes.sort_created"), (Sort::Title, "notes.sort_title")] {
                    if ui.selectable_label(app.notes.sort == s, t(key)).clicked() {
                        app.notes.sort = s;
                        ui.close();
                    }
                }
            });
            ui.add(
                TextEdit::singleline(&mut app.notes.query)
                    .hint_text(widgets::icon_label(icons::SEARCH, t("notes.search"), 14.0, pal.muted))
                    .desired_width(ui.available_width().max(80.0))
                    .margin(egui::Margin::symmetric(12, 9)),
            );
        });
        // What is being shown.
        let total = app.notes.visible.len();
        ui.horizontal(|ui| {
            ui.label(bold_text(section_title(app), 19.0));
            ui.label(RichText::new(tf("notes.count", &[&total])).color(pal.muted));
        });
    });
    ui.add_space(4.0);
    if app.notes.visible.is_empty() {
        empty_state(app, ui);
        return;
    }
    match app.notes.view {
        View::Grid => grid(app, ui),
        View::List => list(app, ui),
    }
}

fn empty_state(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    ui.add_space(36.0);
    ui.vertical_centered(|ui| {
        let (glyph, key, cta) = if !app.notes.query.trim().is_empty() {
            (icons::SEARCH, "notes.empty_search", false)
        } else {
            match app.notes.section {
                Section::Trash => (icons::TRASH_2, "notes.trash_empty", false),
                Section::Pinned => (icons::PIN, "notes.pinned_empty", false),
                Section::Recent => (icons::HISTORY, "notes.recent_empty", false),
                _ => (icons::STICKY_NOTE, "notes.empty_cta", true),
            }
        };
        ui.label(widgets::icon_text(glyph, 42.0).color(pal.accent));
        ui.add(egui::Label::new(RichText::new(t(key)).color(pal.muted).size(16.0)).wrap());
        if cta {
            ui.add_space(6.0);
            if widgets::primary(ui, &pal, icons::PLUS, t("notes.new")).clicked() {
                new_note(app);
            }
        }
    });
}

enum CardAction {
    Open,
    Pin,
    Trash,
    Restore,
    Forever,
}

/// The first lines of a note's text, without Markdown markers.
fn snippet(body: &str, limit: usize) -> String {
    let mut out = String::new();
    for line in body.chars().take(900).collect::<String>().lines() {
        let line = line.trim().trim_start_matches(['#', '>', '-', '*', ' ']).trim_start_matches("[ ]").trim_start_matches("[x]").trim();
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("  ·  ");
        }
        out.push_str(&line.replace("**", "").replace('`', "").replace("==", ""));
        if out.chars().count() >= limit {
            break;
        }
    }
    out.chars().take(limit).collect()
}

fn date_label(ms: i64) -> String {
    use chrono::TimeZone;
    let Some(d) = chrono::Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let today = chrono::Local::now().date_naive();
    if d.date_naive() == today {
        format!("{} {}", t("notes.today"), d.format("%H:%M"))
    } else if d.date_naive() == today - chrono::Days::new(1) {
        t("notes.yesterday").to_owned()
    } else {
        d.format("%Y-%m-%d").to_string()
    }
}

/// Text laid out for `width`, at most `rows` lines, cut with an ellipsis.
fn clipped(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize, rtl: bool) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    if rtl {
        job.halign = Align::RIGHT;
    }
    ui.painter().layout_job(job)
}

/// Paint text so that it starts on the reading side of `area` (right for RTL).
fn paint_clipped(ui: &Ui, area: Rect, y: f32, galley: std::sync::Arc<egui::Galley>, color: Color32, rtl: bool) {
    let x = if rtl { area.right() } else { area.left() };
    // With right alignment the galley's origin is its right edge.
    ui.painter().galley(egui::pos2(x, y), galley, color);
}

fn note_menu(response: &egui::Response, pinned: bool, trashed: bool) -> Option<CardAction> {
    let mut action = None;
    response.context_menu(|ui| {
        if ui.button(t("notes.open")).clicked() {
            action = Some(CardAction::Open);
            ui.close();
        }
        if trashed {
            if ui.button(t("notes.restore")).clicked() {
                action = Some(CardAction::Restore);
                ui.close();
            }
            if ui.button(t("notes.delete_forever")).clicked() {
                action = Some(CardAction::Forever);
                ui.close();
            }
        } else {
            if ui.button(if pinned { t("notes.unpin") } else { t("notes.pin") }).clicked() {
                action = Some(CardAction::Pin);
                ui.close();
            }
            if ui.button(t("notes.to_trash")).clicked() {
                action = Some(CardAction::Trash);
                ui.close();
            }
        }
    });
    action
}

fn apply_action(app: &mut App, id: u64, action: CardAction, ctx: &egui::Context) {
    match action {
        CardAction::Open => {
            app.notes.selected = Some(id);
            app.notes.mode = Mode::Edit;
        }
        CardAction::Pin => {
            if let Some(n) = app.lib.note_mut(id) {
                n.pinned = !n.pinned;
            }
            app.lib.mark_note(id);
        }
        CardAction::Trash => {
            app.lib.trash_note(id, true);
            app.say(t("notes.trashed"), ctx);
        }
        CardAction::Restore => {
            app.lib.trash_note(id, false);
            app.say(t("notes.restored"), ctx);
        }
        CardAction::Forever => app.lib.delete_note_forever(id),
    }
}

fn grid(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let ctx = ui.ctx().clone();
    let gap = 14.0;
    let width = ui.available_width();
    let min_card = if app.compact { width } else { 232.0 };
    let cols = (((width + gap) / (min_card + gap)).floor() as usize).max(1);
    let card_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let card_h = 150.0;
    let count = app.notes.visible.len();
    let rows = count.div_ceil(cols);
    let mut act: Option<(u64, CardAction)> = None;
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, card_h, rows, |ui, range| {
        for row in range {
            let layout = if rtl { Layout::right_to_left(Align::Min) } else { Layout::left_to_right(Align::Min) };
            ui.allocate_ui_with_layout(vec2(width, card_h), layout, |ui| {
                for i in row * cols..((row + 1) * cols).min(count) {
                    let id = app.notes.visible[i];
                    let Some(note) = app.lib.note(id) else { continue };
                    let (rect, response) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                    let hot = response.hovered();
                    let painter = ui.painter();
                    painter.rect_filled(rect, 16, pal.surface);
                    painter.rect_stroke(rect, 16, Stroke::new(if hot { 1.5 } else { 1.0 }, if hot { pal.accent } else { pal.border }), StrokeKind::Inside);
                    let area = rect.shrink2(vec2(16.0, 14.0));
                    // Folder (or a quiet "no folder") above, pin on the other side.
                    let top = area.top();
                    if note.pinned {
                        let x = if rtl { area.left() + 7.0 } else { area.right() - 7.0 };
                        painter.text(egui::pos2(x, top + 8.0), Align2::CENTER_CENTER, icons::PIN, FontId::new(14.0, theme::icons()), pal.accent_text);
                    }
                    if !note.folder.is_empty() {
                        let g = clipped(ui, &note.folder, FontId::proportional(12.0), pal.accent_text, area.width() - 26.0, 1, rtl);
                        paint_clipped(ui, area, top, g, pal.accent_text, rtl);
                    }
                    let title = clipped(ui, &note.display_title(), FontId::new(16.5, theme::bold()), pal.text, area.width(), 2, rtl);
                    let title_h = title.size().y;
                    paint_clipped(ui, area, top + 20.0, title, pal.text, rtl);
                    let body_top = top + 24.0 + title_h;
                    let lines = if title_h > 28.0 { 2 } else { 3 };
                    let g = clipped(ui, &snippet(&note.body, 200), FontId::proportional(13.5), pal.muted, area.width(), lines, rtl);
                    paint_clipped(ui, area, body_top, g, pal.muted, rtl);
                    let date = clipped(ui, &date_label(note.modified), FontId::proportional(12.0), pal.muted, area.width(), 1, rtl);
                    paint_clipped(ui, area, area.bottom() - 14.0, date, pal.muted, rtl);
                    let trashed = note.trashed.is_some();
                    let pinned = note.pinned;
                    if response.clicked() {
                        act = Some((id, CardAction::Open));
                    }
                    if let Some(a) = note_menu(&response, pinned, trashed) {
                        act = Some((id, a));
                    }
                }
            });
        }
    });
    if let Some((id, a)) = act {
        apply_action(app, id, a, &ctx);
    }
}

fn list(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let rtl = app.rtl;
    let ctx = ui.ctx().clone();
    let row_h = 66.0;
    let gap = 8.0;
    let count = app.notes.visible.len();
    let mut act: Option<(u64, CardAction)> = None;
    ui.spacing_mut().item_spacing.y = gap;
    ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, count, |ui, range| {
        for i in range {
            let id = app.notes.visible[i];
            let Some(note) = app.lib.note(id) else { continue };
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            let hot = response.hovered();
            let painter = ui.painter();
            painter.rect_filled(rect, 14, pal.surface);
            painter.rect_stroke(rect, 14, Stroke::new(if hot { 1.5 } else { 1.0 }, if hot { pal.accent } else { pal.border }), StrokeKind::Inside);
            let area = rect.shrink2(vec2(16.0, 10.0));
            // Date and folder on the far side; the text takes the rest.
            let side_w = if app.compact { 0.0 } else { 110.0 };
            let text_area = if rtl { Rect::from_min_max(egui::pos2(area.left() + side_w + 10.0, area.top()), area.max) } else { Rect::from_min_max(area.min, egui::pos2(area.right() - side_w - 10.0, area.bottom())) };
            let title = clipped(ui, &note.display_title(), FontId::new(15.5, theme::bold()), pal.text, text_area.width() - if note.pinned { 22.0 } else { 0.0 }, 1, rtl);
            let title_x_shift = if note.pinned { 22.0 } else { 0.0 };
            let title_area = if rtl { Rect::from_min_max(text_area.min, egui::pos2(text_area.right() - title_x_shift, text_area.bottom())) } else { Rect::from_min_max(egui::pos2(text_area.left() + title_x_shift, text_area.top()), text_area.max) };
            if note.pinned {
                let x = if rtl { text_area.right() - 7.0 } else { text_area.left() + 7.0 };
                painter.text(egui::pos2(x, text_area.top() + 10.0), Align2::CENTER_CENTER, icons::PIN, FontId::new(14.0, theme::icons()), pal.accent_text);
            }
            paint_clipped(ui, title_area, text_area.top(), title, pal.text, rtl);
            let g = clipped(ui, &snippet(&note.body, 140), FontId::proportional(13.5), pal.muted, text_area.width(), 1, rtl);
            paint_clipped(ui, text_area, text_area.top() + 24.0, g, pal.muted, rtl);
            if side_w > 0.0 {
                let side = if rtl { Rect::from_min_size(area.min, vec2(side_w, area.height())) } else { Rect::from_min_size(egui::pos2(area.right() - side_w, area.top()), vec2(side_w, area.height())) };
                let end_rtl = !rtl;
                let d = clipped(ui, &date_label(note.modified), FontId::proportional(12.0), pal.muted, side_w, 1, end_rtl);
                paint_clipped(ui, side, side.top(), d, pal.muted, end_rtl);
                if !note.folder.is_empty() {
                    let f = clipped(ui, &note.folder, FontId::proportional(12.0), pal.accent_text, side_w, 1, end_rtl);
                    paint_clipped(ui, side, side.top() + 22.0, f, pal.accent_text, end_rtl);
                }
            }
            let (trashed, pinned) = (note.trashed.is_some(), note.pinned);
            if response.clicked() {
                act = Some((id, CardAction::Open));
            }
            if let Some(a) = note_menu(&response, pinned, trashed) {
                act = Some((id, a));
            }
        }
    });
    if let Some((id, a)) = act {
        apply_action(app, id, a, &ctx);
    }
}

enum Format {
    Wrap(&'static str, &'static str),
    Line(&'static str),
    Insert(&'static str),
}

fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(i, _)| i)
}

fn selection(ctx: &egui::Context, id: Id) -> (usize, usize) {
    TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map_or((0, 0), |r| { let (a, b) = (usize::from(r.primary.index), usize::from(r.secondary.index)); (a.min(b), a.max(b)) })
}

fn apply_format(ctx: &egui::Context, id: Id, body: &mut String, format: Format) {
    let (a, b) = selection(ctx, id);
    let total = body.chars().count();
    let (a, b) = (a.min(total), b.min(total));
    let (new_a, new_b) = match format {
        Format::Wrap(left, right) => {
            let (ba, bb) = (byte_at(body, a), byte_at(body, b));
            body.insert_str(bb, right);
            body.insert_str(ba, left);
            let shift = left.chars().count();
            (a + shift, b + shift)
        }
        Format::Line(prefix) => {
            let ba = byte_at(body, a);
            let line_start = body[..ba].rfind('\n').map_or(0, |i| i + 1);
            body.insert_str(line_start, prefix);
            let shift = prefix.chars().count();
            (a + shift, b + shift)
        }
        Format::Insert(text) => {
            body.insert_str(byte_at(body, a), text);
            let at = a + text.chars().count();
            (at, at)
        }
    };
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(new_a), CCursor::new(new_b))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

// ---------------------------------------------------------------- editor page

fn page(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let Some(id) = app.notes.selected else { return };
    let body_id = Id::unique(("note-body", id));
    let trashed = app.lib.note(id).is_some_and(|n| n.trashed.is_some());
    let wide = ui.available_width() >= 700.0;
    let mode = if wide { app.notes.mode } else if app.notes.mode == Mode::Split { Mode::Edit } else { app.notes.mode };
    let folders = app.lib.folders();
    let (rtl, compact) = (app.rtl, app.compact);

    let mut back = false;
    let mut trash_toggle = false;
    let mut pin = false;
    let mut forever = false;
    let mut cards = false;
    let mut from_selection = false;
    let mut format: Option<Format> = None;
    let mut set_mode = None;
    let mut changed = false;

    App::flow(rtl, ui, |ui| {
        let Some(note) = app.lib.notes.iter_mut().find(|n| n.id == id) else { return };
        // ----- top bar: the way back and the actions -----
        App::sides(
            rtl,
            ui,
            |ui| {
                let label = if note.folder.is_empty() { t("nav.notes").to_owned() } else { format!("{}  /  {}", t("nav.notes"), note.folder) };
                let glyph = if rtl { icons::ARROW_RIGHT } else { icons::ARROW_LEFT };
                if widgets::soft(ui, &pal, glyph, if compact { "" } else { &label }).on_hover_text(t("act.back")).clicked() {
                    back = true;
                }
            },
            |ui| {
                if trashed {
                    if widgets::soft(ui, &pal, icons::ARCHIVE_RESTORE, if compact { "" } else { t("notes.restore") }).on_hover_text(t("notes.restore")).clicked() {
                        trash_toggle = true;
                    }
                    if widgets::danger(ui, &pal, icons::TRASH_2, if compact { "" } else { t("notes.delete_forever") }).on_hover_text(t("notes.delete_forever")).clicked() {
                        forever = true;
                    }
                } else {
                    if widgets::primary(ui, &pal, icons::WAND_SPARKLES, if compact { "" } else { t("notes.make_cards") }).on_hover_text(t("notes.make_cards")).clicked() {
                        cards = true;
                    }
                    if widgets::icon_button(ui, &pal, if note.pinned { icons::PIN_OFF } else { icons::PIN }, if note.pinned { t("notes.unpin") } else { t("notes.pin") }).clicked() {
                        pin = true;
                    }
                    if widgets::icon_button(ui, &pal, icons::TRASH_2, t("notes.to_trash")).clicked() {
                        trash_toggle = true;
                    }
                }
            },
        );
        ui.add_space(6.0);

        widgets::centered_column(ui, 860.0, |ui| {
            App::flow(rtl, ui, |ui| {
                ui.add_enabled_ui(!trashed, |ui| {
                    // ----- title and details -----
                    let title_align = if rtl || super::content::is_rtl(&note.title) { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
                    let title = TextEdit::singleline(&mut note.title)
                        .hint_text(t("notes.title_hint"))
                        .font(FontId::new(if compact { 24.0 } else { 30.0 }, theme::bold()))
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .align(title_align);
                    changed |= ui.add(title).changed();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                        let label = if note.folder.is_empty() { t("notes.no_folder").to_owned() } else { note.folder.clone() };
                        ui.menu_button(widgets::icon_label(icons::FOLDER, &label, 14.0, pal.text), |ui| {
                            if ui.selectable_label(note.folder.is_empty(), t("notes.no_folder")).clicked() {
                                note.folder.clear();
                                changed = true;
                                ui.close();
                            }
                            for f in &folders {
                                if ui.selectable_label(&note.folder == f, f).clicked() {
                                    note.folder = f.clone();
                                    changed = true;
                                    ui.close();
                                }
                            }
                            ui.separator();
                            let r = ui.add(TextEdit::singleline(&mut app.notes.new_folder).hint_text(t("notes.new_folder")).desired_width(150.0));
                            let named = app.notes.new_folder.trim().to_owned();
                            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !named.is_empty() {
                                note.folder = named.chars().take(60).collect();
                                app.notes.new_folder.clear();
                                changed = true;
                                ui.close();
                            }
                        });
                        let words = if note.body.len() < 400_000 { note.body.split_whitespace().count() } else { 0 };
                        let mut meta = tf("notes.edited", &[&date_label(note.modified)]);
                        if words > 0 {
                            meta.push_str(&format!("  ·  {}", tf("notes.words", &[&words])));
                        }
                        ui.label(RichText::new(meta).color(pal.muted).size(13.0));
                        if !trashed {
                            ui.label(widgets::icon_label(icons::CHECK, t("notes.saved"), 13.0, pal.pass));
                        }
                    });
                    ui.add_space(4.0);
                    // ----- view mode and formatting -----
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        egui::Frame::new().fill(pal.raised).corner_radius(12).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (m, glyph, key) in [(Mode::Edit, icons::PENCIL, "notes.write"), (Mode::Split, icons::LAYERS, "notes.split"), (Mode::Preview, icons::EYE, "notes.preview")] {
                                    if m == Mode::Split && !wide {
                                        continue;
                                    }
                                    let on = mode == m;
                                    let r = ui.add(
                                        egui::Button::new(widgets::icon_label(glyph, if compact { "" } else { t(key) }, 14.0, if on { pal.accent_text } else { pal.muted }))
                                            .fill(if on { pal.surface } else { Color32::TRANSPARENT })
                                            .corner_radius(9)
                                            .min_size(vec2(34.0, 32.0)),
                                    );
                                    if r.on_hover_text(t(key)).clicked() {
                                        set_mode = Some(m);
                                    }
                                }
                            });
                        });
                        if mode != Mode::Preview {
                            // Tools that do not fit on the line move into a "more" menu, so none is ever cut off.
                            let tools: [(&str, &str, Option<Format>); 10] = [
                                (icons::BOLD, "fmt.bold", Some(Format::Wrap("**", "**"))),
                                (icons::ITALIC, "fmt.italic", Some(Format::Wrap("*", "*"))),
                                (icons::HEADING, "fmt.heading", Some(Format::Line("## "))),
                                (icons::LIST, "fmt.list", Some(Format::Line("- "))),
                                (icons::QUOTE, "fmt.quote", Some(Format::Line("> "))),
                                (icons::CODE, "fmt.code", Some(Format::Wrap("`", "`"))),
                                (icons::HIGHLIGHTER, "fmt.blank", Some(Format::Wrap("==", "=="))),
                                (icons::LIST_CHECKS, "fmt.pair", Some(Format::Insert(" :: "))),
                                (icons::SQUARE_CHECK, "fmt.todo", Some(Format::Line("- [ ] "))),
                                (icons::SPARKLES, "notes.card_from_selection", None),
                            ];
                            const SLOT: f32 = 42.0;
                            // A wrapping row reports the whole row as available; only the rest of this line counts.
                            let mut room = ui.available_rect_before_wrap().width() - 6.0;
                            if room < SLOT * 3.0 {
                                ui.end_row();
                                room = ui.available_rect_before_wrap().width() - 6.0;
                            }
                            let fit = ((room / SLOT).floor() as usize).clamp(2, tools.len());
                            let shown = if fit >= tools.len() { tools.len() } else { fit - 1 };
                            let mut act = |f: &Option<Format>| match f {
                                Some(Format::Wrap(a, b)) => format = Some(Format::Wrap(*a, *b)),
                                Some(Format::Line(a)) => format = Some(Format::Line(*a)),
                                Some(Format::Insert(a)) => format = Some(Format::Insert(*a)),
                                None => from_selection = true,
                            };
                            egui::Frame::new().fill(pal.raised).corner_radius(12).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for (glyph, tip, f) in &tools[..shown] {
                                        if widgets::icon_button(ui, &pal, glyph, t(tip)).clicked() {
                                            act(f);
                                        }
                                    }
                                    if shown < tools.len() {
                                        ui.menu_button(widgets::icon_text(icons::ELLIPSIS, 18.0).color(pal.text), |ui| {
                                            for (glyph, tip, f) in &tools[shown..] {
                                                if ui.button(widgets::icon_label(glyph, t(tip), 14.0, pal.text)).clicked() {
                                                    act(f);
                                                    ui.close();
                                                }
                                            }
                                        })
                                        .response
                                        .on_hover_text(t("notes.more"));
                                    }
                                });
                            });
                        }
                    });
                });
                ui.add_space(4.0);

                // ----- body -----
                let height = (ui.available_height() - 16.0).max(160.0);
                let width = ui.available_width();
                let (edit_w, preview_w) = match mode {
                    Mode::Edit => (width, 0.0),
                    Mode::Preview => (0.0, width),
                    Mode::Split => ((width - 16.0) / 2.0, (width - 16.0) / 2.0),
                };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let paper = |ui: &mut Ui, w: f32, add: &mut dyn FnMut(&mut Ui)| {
                        ui.allocate_ui(vec2(w, height), |ui| {
                            egui::Frame::new()
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0, pal.border))
                                .corner_radius(16)
                                .inner_margin(egui::Margin::same(4))
                                .show(ui, |ui| {
                                    ui.set_width(w - 10.0);
                                    ui.set_height(height - 10.0);
                                    add(ui);
                                });
                        });
                    };
                    if edit_w > 0.0 {
                        paper(ui, edit_w, &mut |ui| {
                            ScrollArea::vertical().id_salt("note-edit").auto_shrink([false, false]).show(ui, |ui| {
                                let body_align = if rtl || super::content::is_rtl(&note.body) { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP };
                                let edit = TextEdit::multiline(&mut note.body)
                                    .id(body_id)
                                    .interactive(!trashed)
                                    .frame(egui::Frame::NONE)
                                    .hint_text(t("notes.body_hint"))
                                    .desired_width(f32::INFINITY)
                                    .min_size(vec2(edit_w - 30.0, height - 40.0))
                                    .align(body_align)
                                    .margin(egui::Margin::symmetric(14, 12));
                                changed |= ui.add(edit).changed();
                            });
                        });
                    }
                    if preview_w > 0.0 {
                        paper(ui, preview_w, &mut |ui| {
                            ScrollArea::vertical().id_salt("note-preview").auto_shrink([false, false]).show(ui, |ui| {
                                ui.add_space(8.0);
                                let cache = app.notes.cache.get_or_insert_with(CommonMarkCache::default);
                                if note.body.trim().is_empty() {
                                    ui.label(RichText::new(t("notes.preview_empty")).color(pal.muted));
                                } else {
                                    CommonMarkViewer::new().show(ui, cache, &note.body);
                                }
                            });
                        });
                    }
                });
            });
        });
        if changed && let Some(note) = app.lib.notes.iter_mut().find(|n| n.id == id) {
            note.modified = now_ms();
        }
    });

    if let Some(m) = set_mode {
        app.notes.mode = m;
    }
    if let Some(f) = format
        && let Some(note) = app.lib.note_mut(id)
    {
        apply_format(&ctx, body_id, &mut note.body, f);
        note.modified = now_ms();
        changed = true;
    }
    if changed {
        app.lib.mark_note(id);
    }
    if pin {
        if let Some(n) = app.lib.note_mut(id) {
            n.pinned = !n.pinned;
        }
        app.lib.mark_note(id);
    }
    if trash_toggle {
        app.lib.trash_note(id, !trashed);
        app.notes.selected = None;
        let msg = if trashed { t("notes.restored") } else { t("notes.trashed") };
        app.say(msg, &ctx);
    }
    if forever {
        app.lib.delete_note_forever(id);
        app.notes.selected = None;
    }
    if back {
        app.notes.selected = None;
        // A note left completely empty is not worth keeping.
        if app.lib.note(id).is_some_and(|n| n.title.trim().is_empty() && n.body.trim().is_empty() && n.trashed.is_none()) {
            app.lib.delete_note_forever(id);
        }
    }
    if cards || from_selection {
        let (a, b) = selection(&ctx, body_id);
        let Some(note) = app.lib.note(id) else { return };
        let chosen: String = if from_selection { note.body.chars().skip(a).take(b - a).collect() } else { String::new() };
        let dialog = ExtractDialog::new(app, id, &chosen);
        app.dialog = Some(Dialog::Extract(Box::new(dialog)));
    }
}

// ----- turning notes into flashcards -----

pub struct ExtractDialog {
    note: u64,
    deck: u64,
    new_deck: String,
    opts: Options,
    found: Vec<(bool, Candidate, bool)>,
    custom_front: String,
    custom_back: String,
    source: String,
    /// What the candidate list was computed for.
    computed: Option<(bool, bool, bool, u64, u64)>,
    existing: HashSet<String>,
}

impl ExtractDialog {
    fn new(app: &App, note: u64, selected: &str) -> Self {
        let source = app.lib.note(note).map(|n| n.body.clone()).unwrap_or_default();
        let deck = match app.screen {
            super::Screen::Deck(id) => id,
            _ => app.lib.decks.first().map_or(0, |d| d.id),
        };
        let folder = app.lib.note(note).map(|n| n.folder.clone()).unwrap_or_default();
        Self {
            note,
            deck: app.lib.deck_by_name(&folder).unwrap_or(deck),
            new_deck: if app.lib.decks.is_empty() { app.lib.note(note).map_or(String::new(), |n| n.display_title()) } else { String::new() },
            opts: Options::default(),
            found: Vec::new(),
            custom_front: selected.trim().to_owned(),
            custom_back: String::new(),
            source,
            computed: None,
            existing: HashSet::new(),
        }
    }
}

fn card_html(markdown: &str) -> String {
    extract::markdown_to_card_html(markdown)
}

pub fn extract_dialog(app: &mut App, ctx: &egui::Context, st: &mut ExtractDialog) -> bool {
    let pal = app.pal;
    let key = (st.opts.structured, st.opts.headings, st.opts.loose, st.deck, app.lib.revision);
    if st.computed != Some(key) {
        st.existing = app
            .lib
            .deck(st.deck)
            .map(|d| d.cards.iter().map(|c| html::plain_text(&c.front).to_lowercase()).collect())
            .unwrap_or_default();
        st.found = extract::extract(&st.source, st.opts)
            .into_iter()
            .map(|c| {
                let dup = st.existing.contains(&html::plain_text(&card_html(&c.front)).to_lowercase());
                (!dup, c, dup)
            })
            .collect();
        st.computed = Some(key);
    }
    let decks: Vec<(u64, String)> = app.lib.decks.iter().map(|d| (d.id, d.name.clone())).collect();
    let chosen = st.found.iter().filter(|f| f.0).count() + usize::from(!st.custom_front.trim().is_empty() && !st.custom_back.trim().is_empty());
    let mut create = false;
    let mut cancel = false;
    let (_, close) = modal(ctx, "extract", 640.0, |ui| {
        ui.label(bold_text(t("extract.title"), 20.0));
        ui.add(egui::Label::new(RichText::new(t("extract.intro")).color(pal.muted).size(13.5)).wrap());
        ui.horizontal_wrapped(|ui| {
            super::widgets::check(ui, &mut st.opts.structured, t("extract.patterns")).on_hover_text(t("extract.patterns_tip"));
            super::widgets::check(ui, &mut st.opts.headings, t("extract.headings")).on_hover_text(t("extract.headings_tip"));
            super::widgets::check(ui, &mut st.opts.loose, t("extract.loose")).on_hover_text(t("extract.loose_tip"));
        });
        ui.label(RichText::new(t("extract.into")).color(pal.muted).size(13.0));
        if !decks.is_empty() {
            let shown = decks.iter().find(|d| d.0 == st.deck).map(|d| d.1.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("extract-deck").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
                for (id, name) in &decks {
                    ui.selectable_value(&mut st.deck, *id, name);
                }
            });
        }
        ui.add(TextEdit::singleline(&mut st.new_deck).hint_text(t("extract.new_deck")).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 8)));
        egui::CollapsingHeader::new(RichText::new(t("extract.custom")).color(pal.accent_text)).default_open(!st.custom_front.is_empty()).show(ui, |ui| {
            ui.add(TextEdit::multiline(&mut st.custom_front).hint_text(t("card.term")).desired_rows(2).desired_width(f32::INFINITY));
            ui.add(TextEdit::multiline(&mut st.custom_back).hint_text(t("card.meaning")).desired_rows(2).desired_width(f32::INFINITY));
        });
        ui.label(bold_text(tf("extract.found", &[&st.found.len()]), 15.0));
        if st.found.is_empty() {
            ui.add(egui::Label::new(RichText::new(t("extract.none")).color(pal.muted)).wrap());
        }
        ScrollArea::vertical().id_salt("extract-list").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            for (on, cand, dup) in &mut st.found {
                egui::Frame::new().fill(pal.raised).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        super::widgets::check(ui, on, "");
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal_wrapped(|ui| {
                                widgets::chip(ui, cand.kind, pal.accent_text, pal.accent_soft);
                                if *dup {
                                    widgets::chip(ui, t("extract.exists"), pal.repeat, pal.repeat_soft);
                                }
                            });
                            ui.add(egui::Label::new(bold_text(html::plain_text(&card_html(&cand.front)), 14.5)).truncate());
                            ui.add(egui::Label::new(RichText::new(html::plain_text(&card_html(&cand.back))).color(pal.muted).size(13.5)).truncate());
                        });
                    });
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            let layout = Layout::left_to_right(Align::Center);
            ui.with_layout(layout, |ui| {
                ui.add_enabled_ui(chosen > 0, |ui| {
                    if widgets::primary(ui, &pal, icons::CHECK, &tf("extract.create", &[&chosen])).clicked() {
                        create = true;
                    }
                });
                if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                    cancel = true;
                }
            });
        });
    });
    if create {
        let target = if st.new_deck.trim().is_empty() { st.deck } else { app.lib.ensure_deck(&st.new_deck) };
        let Some(name) = app.lib.deck(target).map(|d| d.short_name().to_owned()) else {
            app.say_error(t("err.no_deck"), ctx);
            return true;
        };
        let mut made = 0;
        for (on, cand, _) in &st.found {
            if *on && app.lib.add_card(target, card_html(&cand.front), card_html(&cand.back), vec![], Some(st.note)).is_ok() {
                made += 1;
            }
        }
        if !st.custom_front.trim().is_empty()
            && !st.custom_back.trim().is_empty()
            && app.lib.add_card(target, html::from_editor(st.custom_front.trim()), html::from_editor(st.custom_back.trim()), vec![], Some(st.note)).is_ok()
        {
            made += 1;
        }
        app.home.rows_revision = u64::MAX;
        app.say(&tf("extract.done", &[&made, &name]), ctx);
        return false;
    }
    !(cancel || close)
}
