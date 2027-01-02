// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The message of the day on the Flashcards tab, and the window where the learner writes their own.

use super::dialogs::{buttons, modal};
use super::i18n::{t, tf};
use super::theme;
use super::widgets::{self, bold_text};
use super::{App, icons};
use eframe::egui::{self, Align, Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use funki::core::daily::{self, Problem};
use funki::core::stats;

const KEYS: [&str; daily::BUILT_IN] = ["daily.0", "daily.1", "daily.2", "daily.3", "daily.4", "daily.5", "daily.6", "daily.7", "daily.8", "daily.9"];

/// In the list, a built-in message is edited under this number plus its own (the learner's own
/// messages count up from 1 and never get this high).
const BUILT_IN_BASE: u64 = 1 << 40;

/// What the window for the learner's own messages remembers while it is open.
#[derive(Default)]
pub struct Editor {
    input: String,
    /// The message being changed, with its new text.
    editing: Option<(u64, String)>,
    error: Option<String>,
    focus: bool,
}

impl Editor {
    pub fn new() -> Self {
        Self { focus: true, ..Self::default() }
    }
}

fn problem(p: &Problem) -> String {
    match p {
        Problem::Empty | Problem::Missing => t("daily.err_empty").to_owned(),
        Problem::TooLong => tf("daily.err_long", &[&daily::MAX_LEN]),
        Problem::Duplicate => t("daily.err_dup").to_owned(),
        Problem::Full => tf("daily.err_full", &[&daily::MAX_CUSTOM]),
    }
}

/// Today's message as text, choosing it first if the day has none yet.
fn todays_text(app: &mut App) -> Option<String> {
    let seed = app.lib.settings.tree_seed;
    let (key, changed) = app.lib.settings.daily.today(stats::today(), seed);
    if changed {
        app.lib.mark_settings();
    }
    let key = key?;
    let (kind, n) = key.split_once(':')?;
    let n: u64 = n.parse().ok()?;
    match kind {
        "b" => KEYS.get(n as usize).map(|k| t(k).to_owned()),
        _ => app.lib.settings.daily.text_of(n).map(str::to_owned),
    }
}

/// Seconds until the local clock passes midnight (at least 1).
fn until_midnight() -> u64 {
    use chrono::Timelike;
    let now = chrono::Local::now();
    let passed = u64::from(now.num_seconds_from_midnight());
    (86_400u64.saturating_sub(passed)).clamp(1, 86_400)
}

/// The message of the day, as a small card. `width` is the most it may take; `None` fills the
/// row. Nothing is drawn when the learner turned it off.
pub fn card(app: &mut App, ui: &mut Ui, width: Option<f32>) {
    if !app.lib.settings.daily.show {
        return;
    }
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    // A new day starts at midnight even if the window stays open.
    ctx.request_repaint_after(std::time::Duration::from_secs(until_midnight().min(3600) + 1));
    let text = todays_text(app);
    let mut open = false;
    let margin = 12.0;
    let outer = width.unwrap_or_else(|| ui.available_width());
    // The ordinary interface font: plain, upright and easy to read at a glance.
    let font = egui::FontId::new(15.5, egui::FontFamily::Proportional);
    // What is left for the words after the margins, the quote mark and the pencil.
    let chrome = 2.0 * margin + 2.0 + 16.0 + 24.0 + 16.0;
    let words = (outer - chrome).max(80.0);
    // A card that is only as wide as its words (never wider than allowed), unless it fills the row.
    let body = text.as_deref().map(|t| ui.painter().layout(t.to_owned(), font.clone(), pal.text, words).size().x.ceil() + 2.0);
    let card_w = if width.is_some() { body.map_or(outer, |w| (w + chrome).min(outer)) } else { outer };
    ui.allocate_ui(egui::vec2(card_w, 10.0), |ui| {
        Frame::new().fill(pal.accent_soft).stroke(Stroke::new(1.0, pal.accent.gamma_multiply(0.45))).corner_radius(14).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(card_w - 2.0 * margin - 2.0);
            // Written out so the order does not flip when the row sits in a right-to-left layout.
            ui.with_layout(egui::Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // Icons are drawn at a fixed size: the icon font's line height would make the card taller than its text.
                let (quote_rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 20.0), egui::Sense::hover());
                ui.painter().text(quote_rect.center_top() + egui::vec2(0.0, 2.0), egui::Align2::CENTER_TOP, icons::QUOTE, egui::FontId::new(16.0, theme::icons()), pal.accent_text);
                let room = ui.available_width() - 24.0 - 8.0;
                ui.allocate_ui_with_layout(egui::vec2(room.max(40.0), 10.0), egui::Layout::top_down(Align::Min), |ui| match &text {
                    Some(text) => {
                        let side = if super::content::is_rtl(text) { Align::RIGHT } else { Align::LEFT };
                        ui.add(egui::Label::new(RichText::new(text).font(font.clone()).color(pal.text)).wrap().halign(side).selectable(false));
                    }
                    None => {
                        ui.add(egui::Label::new(RichText::new(t("daily.write_first")).color(pal.muted).size(14.0)).wrap());
                    }
                });
                let (pencil_rect, pencil) = ui.allocate_exact_size(egui::vec2(24.0, 20.0), egui::Sense::click());
                let shade = if pencil.hovered() { pal.text } else { pal.accent_text };
                ui.painter().text(pencil_rect.center_top() + egui::vec2(0.0, 2.0), egui::Align2::CENTER_TOP, icons::PENCIL, egui::FontId::new(15.0, theme::icons()), shade);
                pencil.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("daily.manage")));
                if pencil.on_hover_text(t("daily.manage")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    open = true;
                }
            });
        });
    });
    if open {
        app.dialog = Some(super::dialogs::Dialog::Messages(Box::new(Editor::new())));
    }
}

/// The window for writing messages. Returns whether it stays open.
pub fn dialog(app: &mut App, ctx: &egui::Context, e: &mut Editor) -> bool {
    let pal = app.pal;
    let rtl = app.rtl;
    let mut done = false;
    let mut changed = false;
    let (_, close) = modal(ctx, "daily-messages", 520.0, |ui| {
        ui.label(bold_text(t("daily.manage"), 20.0));
        ui.add_space(4.0);
        let d = &mut app.lib.settings.daily;
        changed |= widgets::check(ui, &mut d.show, t("daily.show")).changed();
        changed |= widgets::check(ui, &mut d.built_in, t("daily.built_in")).changed();
        ui.add_space(6.0);

        // Write a new message.
        let before = e.input.clone();
        let mut add = false;
        ui.horizontal(|ui| {
            let button_w = 96.0;
            let align = if super::content::is_rtl(&e.input) || (e.input.is_empty() && rtl) { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
            let response = ui.add(
                egui::TextEdit::singleline(&mut e.input)
                    .hint_text(t("daily.placeholder"))
                    .desired_width((ui.available_width() - button_w - 10.0).max(80.0))
                    .align(align),
            );
            if e.focus {
                response.request_focus();
                e.focus = false;
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                add = true;
                response.request_focus();
            }
            if widgets::primary(ui, &pal, icons::PLUS, t("daily.add")).clicked() {
                add = true;
            }
        });
        if e.input != before {
            e.error = None;
        }
        let used = e.input.chars().count();
        let over = used > daily::MAX_LEN;
        ui.label(RichText::new(format!("{used} / {}", daily::MAX_LEN)).size(12.5).color(if over { pal.danger } else { pal.muted }));
        if add {
            match d.add(&e.input) {
                Ok(_) => {
                    e.input.clear();
                    e.error = None;
                    changed = true;
                }
                Err(p) => e.error = Some(problem(&p)),
            }
        }
        if let Some(error) = &e.error {
            ui.add(egui::Label::new(RichText::new(error).color(pal.danger).size(13.5)).wrap());
        }
        ui.add_space(6.0);

        // The list: the built-in messages still in use, then the learner's own.
        let built: Vec<usize> = if d.built_in { d.visible_built_in() } else { Vec::new() };
        let total = built.len() + d.custom.len();
        ui.label(RichText::new(tf("daily.count", &[&d.custom.len(), &daily::MAX_CUSTOM])).color(pal.muted).size(13.5));
        if total == 0 {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(t("daily.none_mine")).color(pal.muted)).wrap());
        }
        let row_h = 46.0;
        let mut remove = None;
        let mut save: Option<(u64, String)> = None;
        let mut cancel = false;
        let mut start: Option<(u64, String)> = None;
        ScrollArea::vertical().id_salt("daily-list").max_height(row_h * 5.5).auto_shrink([false, true]).show_rows(ui, row_h, total, |ui, range| {
            let row_w = ui.available_width();
            for i in range {
                let (id, text) = if let Some(&n) = built.get(i) {
                    (BUILT_IN_BASE + n as u64, t(KEYS[n]).to_owned())
                } else if let Some(m) = d.custom.get(i - built.len()) {
                    (m.id, m.text.clone())
                } else {
                    continue;
                };
                ui.allocate_ui(egui::vec2(row_w, row_h - 6.0), |ui| {
                    ui.horizontal_centered(|ui| {
                        if let Some((eid, draft)) = e.editing.as_mut().filter(|(eid, _)| *eid == id) {
                            let eid = *eid;
                            let r = ui.add(egui::TextEdit::singleline(draft).desired_width((ui.available_width() - 100.0).max(60.0)));
                            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                save = Some((eid, draft.clone()));
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                cancel = true;
                            }
                            if widgets::icon_button(ui, &pal, icons::CHECK, t("act.save")).clicked() {
                                save = Some((eid, draft.clone()));
                            }
                            if widgets::icon_button(ui, &pal, icons::X, t("act.cancel")).clicked() {
                                cancel = true;
                            }
                        } else {
                            let layout = if rtl { egui::Layout::right_to_left(Align::Center) } else { egui::Layout::left_to_right(Align::Center) };
                            let room = egui::vec2((row_w - 100.0).max(40.0), 34.0);
                            ui.allocate_ui_with_layout(room, layout, |ui| {
                                ui.set_min_size(room);
                                ui.add(egui::Label::new(RichText::new(&text).size(15.0)).truncate()).on_hover_text(&text);
                            });
                            if widgets::icon_button(ui, &pal, icons::PENCIL, t("act.edit")).clicked() {
                                start = Some((id, text.clone()));
                            }
                            if widgets::icon_button(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                                remove = Some(id);
                            }
                        }
                    });
                });
            }
        });
        if let Some(s) = start {
            e.editing = Some(s);
            e.error = None;
        }
        if cancel {
            e.editing = None;
            e.error = None;
        }
        if let Some((id, text)) = save {
            let result = if id >= BUILT_IN_BASE { d.edit_built_in((id - BUILT_IN_BASE) as usize, &text).map(|_| ()) } else { d.edit(id, &text) };
            match result {
                Ok(()) => {
                    e.editing = None;
                    e.error = None;
                    changed = true;
                }
                Err(p) => e.error = Some(problem(&p)),
            }
        }
        if let Some(id) = remove {
            let gone = if id >= BUILT_IN_BASE { d.hide_built_in((id - BUILT_IN_BASE) as usize) } else { d.remove(id) };
            changed |= gone;
            if e.editing.as_ref().is_some_and(|(eid, _)| *eid == id) {
                e.editing = None;
            }
        }
        if !d.hidden.is_empty() {
            ui.add_space(4.0);
            if widgets::ghost(ui, &pal, icons::ROTATE_CCW, t("daily.restore")).clicked() {
                d.restore_built_in();
                changed = true;
            }
        }
        ui.add_space(8.0);
        buttons(ui, rtl, |ui| {
            if widgets::primary(ui, &pal, icons::CHECK, t("act.done")).clicked() {
                done = true;
            }
        });
    });
    if changed {
        app.lib.mark_settings();
    }
    !done && !close
}
