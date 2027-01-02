// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Modal dialogs.

use super::i18n::{t, tf};
use super::notes::{self, ExtractDialog};
use super::widgets::{self, bold_text};
use super::{App, Msg, icons};
use eframe::egui::{self, Align, Id, Key, Layout, Modal, RichText, ScrollArea, Ui};
use funki::core::html;
use funki::core::library::ResetOptions;
use funki::core::library;
use funki::core::model::Card;

pub struct NameEditor {
    pub name: String,
    pub error: Option<String>,
    focus: bool,
}

impl NameEditor {
    pub fn new(name: String, _exclude: Option<u64>) -> Self {
        Self { name, error: None, focus: true }
    }
}

/// One side of a card in the editor: clean text plus attachments, never markup.
pub struct Side {
    pub text: String,
    pub attachments: Vec<html::Attachment>,
    /// The stored HTML; kept untouched unless the person changes this side.
    original: Option<String>,
    initial: html::Plain,
    locked: bool,
    /// Saving would simplify the original formatting (bold, colours, tables).
    lossy: bool,
}

impl Side {
    fn empty() -> Self {
        Self { text: String::new(), attachments: Vec::new(), original: None, initial: html::Plain::default(), locked: false, lossy: false }
    }

    fn from_html(source: &str) -> Self {
        let plain = html::to_plain(source);
        let rebuilt = html::from_plain(&plain.text, &plain.attachments);
        let lossy = html::to_blocks(&rebuilt) != html::to_blocks(source);
        Self {
            text: plain.text.clone(),
            attachments: plain.attachments.clone(),
            original: Some(source.to_owned()),
            locked: plain.locked,
            initial: plain,
            lossy,
        }
    }

    fn changed(&self) -> bool {
        self.text != self.initial.text || self.attachments != self.initial.attachments
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }

    fn html(&self) -> String {
        match &self.original {
            Some(original) if self.locked || !self.changed() => original.clone(),
            _ => html::from_plain(&self.text, &self.attachments),
        }
    }

    pub fn attach(&mut self, attachment: html::Attachment) {
        if !self.attachments.contains(&attachment) {
            self.attachments.push(attachment);
        }
    }
}

pub struct CardEditor {
    pub deck: u64,
    pub card: Option<u64>,
    pub front: Side,
    pub back: Side,
    pub tags: String,
    error: Option<String>,
    focus: bool,
    original_deck: u64,
    /// (term HTML, deck, is duplicate), recomputed only when the term changes.
    duplicate: Option<(String, u64, bool)>,
}

impl CardEditor {
    pub fn new(deck: u64) -> Self {
        Self { deck, card: None, front: Side::empty(), back: Side::empty(), tags: String::new(), error: None, focus: true, original_deck: deck, duplicate: None }
    }

    pub fn edit(deck: u64, card: &Card) -> Self {
        Self {
            deck,
            card: Some(card.id),
            front: Side::from_html(&card.front),
            back: Side::from_html(&card.back),
            tags: card.tags.join(" "),
            error: None,
            focus: true,
            original_deck: deck,
            duplicate: None,
        }
    }

    fn dirty(&self) -> bool {
        match self.card {
            None => !self.front.is_empty() || !self.back.is_empty(),
            Some(_) => self.front.changed() || self.back.changed(),
        }
    }
}

pub struct ResetDialog {
    pub deck: u64,
    pub options: ResetOptions,
}

impl ResetDialog {
    pub fn new(deck: u64) -> Self {
        // Test results are kept unless asked for: they are history, not progress.
        Self { deck, options: ResetOptions { progress: true, gems: true, tests: false, edits: false } }
    }
}

/// The card viewer: click the card as often as you like; it alternates between
/// the term and the meaning, one at a time.
pub struct Viewer {
    pub order: Vec<u64>,
    pub index: usize,
    pub flipped: bool,
    blocks: super::face::Blocks,
    /// Card height that fits both faces: (card, library revision, height).
    fit: Option<(u64, u64, f32)>,
}

impl Viewer {
    pub fn new(order: Vec<u64>, index: usize) -> Self {
        Self { order, index, flipped: false, blocks: super::face::Blocks::default(), fit: None }
    }
}

pub enum Dialog {
    NewDeck(NameEditor),
    RenameDeck(u64, NameEditor),
    DeleteDeck(u64),
    /// Every deck at once.
    DeleteAllDecks,
    /// The whole test history.
    ResetTests,
    /// The learner has just earned a milestone label (index 0 to 4).
    LabelEarned(usize),
    ResetMilestones,
    /// Asked once after a fresh installation that found data from before.
    FirstRun,
    ConfirmRestore { path: std::path::PathBuf, summary: funki::core::backup::Summary, first_run: bool },
    EraseAll { first_run: bool },
    /// Files in the media folder that nothing uses, offered for removal.
    UnusedMedia(Vec<(String, u64)>),
    /// The automatic copies to go back to.
    Snapshots(Vec<std::path::PathBuf>),
    ResetDeck(ResetDialog),
    /// Remove reversed twins and duplicates and repair damaged text. `None` is every deck.
    Clean { deck: Option<u64>, plan: funki::core::library::CleanPlan },
    /// Ask how many cards to practise per round, the first time.
    StudyGoal { deck: u64, scope: funki::core::library::StudyScope },
    EditCard(Box<CardEditor>),
    ViewCard(Box<Viewer>),
    DeleteCards(Vec<u64>),
    MoveCards(Vec<u64>, u64),
    Message { title: String, text: String, warnings: Vec<String> },
    Extract(Box<ExtractDialog>),
    /// The learner's own messages of the day.
    Messages(Box<super::daily::Editor>),
}

/// A centred dialog no wider than the window and scrollable if tall.
///
/// (egui lays a new dialog out in a 400 px tall box first; the theme raises
/// `default_area_size`, or tall dialogs would lose their buttons.)
pub fn modal<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let screen = ctx.content_rect();
    // The frame adds 26 px of margin on each side, and we keep 12 px of air at the screen edges.
    // Dialogs are a little roomier than their content needs, and only scroll when the
    // window itself is too short for them.
    let w = (width * 1.08).min(screen.width() - 24.0 - 52.0).max(240.0);
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(26));
    let response = Modal::new(Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(w);
        ScrollArea::vertical()
            .max_height((screen.height() - 24.0 - 52.0).max(200.0))
            .auto_shrink([false, true])
            .show(ui, add)
            .inner
    });
    let close = response.should_close();
    (response.inner, close)
}

pub(super) fn buttons<R>(ui: &mut Ui, rtl: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = if rtl { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
    ui.with_layout(layout, add).inner
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if let Some(text) = &app.busy {
        let text = text.clone();
        Modal::new(Id::unique("busy")).show(ctx, |ui| {
            ui.set_width(260.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text);
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let Some(taken) = app.dialog.take() else { return };
    let mut dialog = match taken {
        Dialog::NewDeck(e) => return name_dialog(app, ctx, None, e),
        Dialog::RenameDeck(id, e) => return name_dialog(app, ctx, Some(id), e),
        other => other,
    };
    let pal = app.pal;
    let rtl = app.rtl;
    let keep;
    match &mut dialog {
        Dialog::NewDeck(_) | Dialog::RenameDeck(..) => unreachable!("handled before the match"),
        Dialog::DeleteDeck(id) => {
            let id = *id;
            let name = app.lib.deck(id).map(|d| d.name.clone()).unwrap_or_default();
            let cards = app.lib.tree_cards(id).count();
            let mut choice = None;
            let (_, close) = modal(ctx, "delete-deck", 420.0, |ui| {
                ui.label(bold_text(tf("deck.delete_title", &[&name]), 20.0));
                ui.add(egui::Label::new(RichText::new(tf("deck.delete_body", &[&cards])).color(pal.muted)).wrap());
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                app.delete_deck_now(id, ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::DeleteAllDecks => {
            let decks = app.lib.decks.len();
            let cards: usize = app.lib.decks.iter().map(|d| d.cards.len()).sum();
            let mut choice = None;
            let (_, close) = modal(ctx, "delete-all-decks", 440.0, |ui| {
                ui.label(bold_text(tf("deck.delete_all_title", &[&decks]), 20.0));
                ui.add(egui::Label::new(RichText::new(tf("deck.delete_all_body", &[&cards, &decks])).color(pal.muted)).wrap());
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("deck.delete_all_go")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                app.delete_all_decks_now(ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::ResetTests => {
            let count = app.lib.tests.len();
            let mut choice = None;
            let (_, close) = modal(ctx, "reset-tests", 440.0, |ui| {
                ui.label(bold_text(t("test.reset_title"), 20.0));
                ui.add(egui::Label::new(RichText::new(tf("test.reset_body", &[&count])).color(pal.muted)).wrap());
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("test.reset_history")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let gone = app.lib.clear_tests();
                app.say_undo(t("test.reset_done"), super::Undo::Tests(gone), ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::LabelEarned(label) => {
            let label = *label;
            let mut done = false;
            let (_, close) = modal(ctx, "label-earned", 420.0, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(widgets::icon_text(icons::AWARD, 54.0).color(pal.accent));
                    ui.label(bold_text(t("milestone.earned_title"), 22.0));
                    ui.add(egui::Label::new(RichText::new(tf("milestone.earned_body", &[&super::milestones::name(label)])).color(pal.muted)).wrap());
                    ui.add_space(6.0);
                    if widgets::primary(ui, &pal, icons::CHECK, t("milestone.great")).clicked() {
                        done = true;
                    }
                });
            });
            keep = !done && !close;
        }
        Dialog::FirstRun | Dialog::ConfirmRestore { .. } | Dialog::EraseAll { .. } | Dialog::Snapshots(_) | Dialog::UnusedMedia(_) => {
            keep = super::data::show_dialog(app, ctx, &mut dialog);
        }
        Dialog::ResetMilestones => {
            let mut choice = None;
            let (_, close) = modal(ctx, "reset-milestones", 440.0, |ui| {
                ui.label(bold_text(t("milestone.reset_title"), 20.0));
                ui.add(egui::Label::new(RichText::new(t("milestone.reset_body")).color(pal.muted)).wrap());
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::ROTATE_CCW, t("milestone.reset")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let backup = app.lib.milestones.reset();
                // Starting the count again means a new seed (and so a new fruit); undo brings the old tree back.
                let garden = Box::new(app.lib.progress.garden.clone());
                app.lib.progress.garden.replant(super::tree::new_seed());
                app.lib.mark_progress();
                app.say_undo(t("milestone.reset_done"), super::Undo::Milestones(backup, garden), ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::StudyGoal { deck, scope } => {
            let (deck, scope) = (*deck, *scope);
            let mut choice: Option<u32> = None;
            let (_, close) = modal(ctx, "study-goal", 440.0, |ui| {
                ui.label(bold_text(t("goal.title"), 20.0));
                ui.add(egui::Label::new(RichText::new(t("goal.intro")).color(pal.muted)).wrap());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for n in [10u32, 20, 30, 50] {
                        if ui.add(egui::Button::new(bold_text(tf("goal.cards", &[&n]), 16.0)).min_size(egui::vec2(92.0, 48.0)).corner_radius(14)).clicked() {
                            choice = Some(n);
                        }
                    }
                });
                if widgets::ghost(ui, &pal, "", t("goal.none")).clicked() {
                    choice = Some(0);
                }
                ui.label(RichText::new(t("goal.change")).color(pal.muted).size(12.5));
            });
            if let Some(n) = choice {
                app.lib.settings.study_goal = Some(n);
                app.lib.mark_settings();
                app.start_study(deck, scope, false, ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::ResetDeck(r) => {
            let name = app.lib.deck(r.deck).map(|d| d.name.clone()).unwrap_or_default();
            let counts = app.lib.reset_preview(r.deck, r.options);
            let mut choice = None;
            let (_, close) = modal(ctx, "reset-deck", 460.0, |ui| {
                ui.label(bold_text(tf("reset.title", &[&name]), 20.0));
                ui.add(egui::Label::new(RichText::new(t("reset.intro")).color(pal.muted)).wrap());
                ui.add_space(4.0);
                super::widgets::check(ui, &mut r.options.progress, t("reset.progress"));
                super::widgets::check(ui, &mut r.options.gems, t("reset.gems"));
                super::widgets::check(ui, &mut r.options.tests, t("reset.tests"));
                let edited = app.lib.reset_preview(r.deck, ResetOptions { progress: false, gems: false, tests: false, edits: true }).edits;
                ui.add_enabled(edited > 0, egui::Checkbox::new(&mut r.options.edits, tf("reset.edits", &[&edited])));
                if edited == 0 {
                    r.options.edits = false;
                }
                ui.add_space(4.0);
                let mut parts = Vec::new();
                if counts.cards > 0 {
                    parts.push(tf("reset.part_cards", &[&counts.cards]));
                }
                if counts.session {
                    parts.push(t("reset.part_session").to_owned());
                }
                if counts.gems > 0 {
                    parts.push(tf("reset.part_gems", &[&counts.gems]));
                }
                if counts.seconds > 0 {
                    parts.push(tf("reset.part_time", &[&super::widgets::duration(counts.seconds)]));
                }
                if counts.edits > 0 {
                    parts.push(tf("reset.part_edits", &[&counts.edits]));
                }
                if counts.tests > 0 {
                    parts.push(tf("reset.part_tests", &[&counts.tests]));
                }
                let summary = if parts.is_empty() { t("reset.nothing").to_owned() } else { tf("reset.summary", &[&parts.join(", ")]) };
                ui.add(egui::Label::new(RichText::new(summary).color(if parts.is_empty() { pal.muted } else { pal.text })).wrap());
                buttons(ui, rtl, |ui| {
                    ui.add_enabled_ui(!counts.is_empty(), |ui| {
                        if widgets::danger(ui, &pal, icons::ROTATE_CCW, t("reset.confirm")).clicked() {
                            choice = Some(true);
                        }
                    });
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let backup = app.lib.reset_deck(r.deck, r.options);
                app.home.rows_revision = u64::MAX;
                app.say_undo(&tf("reset.done", &[&name]), super::Undo::Reset(backup), ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::Clean { deck, plan } => {
            let name = match deck {
                Some(id) => app.lib.deck(*id).map(|d| d.name.clone()).unwrap_or_default(),
                None => t("clean.all_decks").to_owned(),
            };
            let mut choice = None;
            let (_, close) = modal(ctx, "clean-deck", 460.0, |ui| {
                ui.label(bold_text(tf("clean.title", &[&name]), 20.0));
                ui.add(egui::Label::new(RichText::new(t("clean.intro")).color(pal.muted)).wrap());
                ui.add_space(4.0);
                let line = |ui: &mut Ui, n: usize, key: &'static str| {
                    if n > 0 {
                        ui.add(egui::Label::new(tf(key, &[&n])).wrap());
                    }
                };
                line(ui, plan.twins.len(), "clean.twins");
                line(ui, plan.duplicates.len(), "clean.duplicates");
                line(ui, plan.repairs.len(), "clean.repairs");
                if plan.is_empty() {
                    ui.add(egui::Label::new(RichText::new(t("clean.nothing")).color(pal.muted)).wrap());
                }
                buttons(ui, rtl, |ui| {
                    ui.add_enabled_ui(!plan.is_empty(), |ui| {
                        if widgets::primary(ui, &pal, icons::WAND_SPARKLES, t("clean.confirm")).clicked() {
                            choice = Some(true);
                        }
                    });
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let backup = app.lib.apply_clean(plan);
                let n = plan.twins.len() + plan.duplicates.len() + plan.repairs.len();
                app.home.rows_revision = u64::MAX;
                app.say_undo(&tf("clean.done", &[&n]), super::Undo::Clean(backup), ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::DeleteCards(ids) => {
            let n = ids.len();
            let mut choice = None;
            let (_, close) = modal(ctx, "delete-cards", 400.0, |ui| {
                ui.label(bold_text(tf("browse.delete_title", &[&n]), 20.0));
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let ids = ids.clone();
                app.delete_cards_now(&ids, ctx);
            }
            keep = choice.is_none() && !close;
        }
        Dialog::MoveCards(ids, target) => {
            let decks: Vec<(u64, String)> = app.lib.decks.iter().map(|d| (d.id, d.name.clone())).collect();
            let mut choice = None;
            let (_, close) = modal(ctx, "move-cards", 420.0, |ui| {
                ui.label(bold_text(tf("browse.move_title", &[&ids.len()]), 20.0));
                let shown = decks.iter().find(|d| d.0 == *target).map(|d| d.1.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("move-target").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
                    for (id, name) in &decks {
                        ui.selectable_value(target, *id, name);
                    }
                });
                buttons(ui, rtl, |ui| {
                    if widgets::primary(ui, &pal, icons::CHECK, t("browse.move")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let set = ids.iter().copied().collect();
                app.lib.move_cards(&set, *target);
                app.browse.selected.clear();
                app.home.rows_revision = u64::MAX;
            }
            keep = choice.is_none() && !close;
        }
        Dialog::Message { title, text, warnings } => {
            let mut done = false;
            let (_, close) = modal(ctx, "message", 460.0, |ui| {
                ui.label(bold_text(&*title, 20.0));
                ui.add(egui::Label::new(text.as_str()).wrap());
                for w in warnings.iter() {
                    ui.add(egui::Label::new(widgets::note(icons::TRIANGLE_ALERT, w, 14.0, pal.repeat)).wrap());
                }
                ui.add_space(4.0);
                buttons(ui, rtl, |ui| {
                    if widgets::primary(ui, &pal, icons::CHECK, t("act.ok")).clicked() {
                        done = true;
                    }
                });
            });
            keep = !done && !close;
        }
        Dialog::Extract(state) => {
            keep = notes::extract_dialog(app, ctx, state);
        }
        Dialog::Messages(editor) => {
            keep = super::daily::dialog(app, ctx, editor);
        }
        Dialog::EditCard(editor) => {
            keep = card_editor(app, ctx, editor);
        }
        Dialog::ViewCard(viewer) => {
            keep = card_viewer(app, ctx, viewer);
        }
    }
    if keep && app.dialog.is_none() {
        app.dialog = Some(dialog);
    }
}

fn name_dialog(app: &mut App, ctx: &egui::Context, id: Option<u64>, mut e: NameEditor) {
    let pal = app.pal;
    let rtl = app.rtl;
    let (action, close) = modal(ctx, "name", 420.0, |ui| {
        ui.label(bold_text(if id.is_some() { t("deck.rename") } else { t("home.new_deck") }, 20.0));
        ui.add(egui::Label::new(RichText::new(t("deck.name_hint")).color(pal.muted).size(13.5)).wrap());
        let align = if rtl || super::content::is_rtl(&e.name) { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
        let response = ui.add(
            egui::TextEdit::singleline(&mut e.name)
                .hint_text(t("deck.name"))
                .desired_width(f32::INFINITY)
                .align(align)
                .margin(egui::Margin::symmetric(12, 9)),
        );
        if e.focus {
            response.request_focus();
            e.focus = false;
        }
        if let Some(err) = &e.error {
            ui.label(RichText::new(err).color(pal.danger));
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut act = None;
        buttons(ui, rtl, |ui| {
            let label = if id.is_some() { t("act.save") } else { t("act.create") };
            if widgets::primary(ui, &pal, icons::CHECK, label).clicked() || enter {
                act = Some(true);
            }
            if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                act = Some(false);
            }
        });
        act
    });
    let keep = match action {
        Some(true) => {
            let result = match id {
                Some(id) => app.lib.rename_deck(id, &e.name),
                None => app.lib.create_deck(&e.name).map(|_| ()),
            };
            match result {
                Ok(()) => {
                    app.home.rows_revision = u64::MAX;
                    if id.is_none() {
                        let created = library::clean_deck_name(&e.name);
                        app.say(&tf("deck.created", &[&created]), ctx);
                    }
                    false
                }
                Err(msg) => {
                    e.error = Some(msg);
                    true
                }
            }
        }
        Some(false) => false,
        None => !close,
    };
    if keep && app.dialog.is_none() {
        app.dialog = Some(match id {
            Some(id) => Dialog::RenameDeck(id, e),
            None => Dialog::NewDeck(e),
        });
    }
}


fn short_name(name: &str) -> String {
    const MAX: usize = 24;
    if name.chars().count() <= MAX {
        return name.to_owned();
    }
    let head: String = name.chars().take(MAX - 1).collect();
    format!("{head}…")
}

/// One side of the editor: a tinted text box, attachment chips and attach buttons.
/// Returns what the person asked to attach: `Some(sound)`.
fn side_editor(ui: &mut Ui, pal: &super::theme::Palette, rtl: bool, side: &mut Side, is_front: bool, focus: &mut bool) -> Option<bool> {
    let (fill, edge, label_color) =
        if is_front { (pal.front, pal.front_edge, pal.front_label) } else { (pal.back, pal.back_edge, pal.back_label) };
    let label = if is_front { t("card.term") } else { t("card.meaning") };
    ui.add_space(2.0);
    ui.label(bold_text(label, 14.0).color(label_color));
    let mut pick = None;
    if side.locked {
        egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, edge)).corner_radius(12).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(widgets::note(icons::INFO, &t("card.locked"), 14.0, pal.text)).wrap());
        });
        return None;
    }
    let align = if super::content::is_rtl(&side.text) || (side.text.is_empty() && rtl) { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP };
    let response = egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, edge))
        .corner_radius(10)
        // The space between the border and the words belongs to the frame: a text box without
        // its own frame ignores its margin.
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut side.text)
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .desired_rows(if is_front { 2 } else { 4 })
                    .align(align)
                    .text_color(pal.text),
            )
        })
        .inner;
    if is_front && *focus {
        response.request_focus();
        *focus = false;
    }
    if side.lossy && side.changed() {
        ui.add(egui::Label::new(widgets::note(icons::INFO, &t("card.lossy"), 12.5, pal.muted)).wrap());
    }
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (i, a) in side.attachments.iter().enumerate() {
            egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, edge)).corner_radius(255).inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let glyph = if a.sound { icons::MUSIC } else { icons::IMAGE };
                    ui.add(egui::Label::new(widgets::icon_label(glyph, &short_name(&a.name), 13.0, label_color)).wrap_mode(egui::TextWrapMode::Extend));
                    let x = ui.add(egui::Button::new(widgets::icon_label(icons::X, "", 12.0, pal.text)).frame(false).min_size(egui::vec2(22.0, 22.0)));
                    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("card.remove_file")));
                    if x.on_hover_text(t("card.remove_file")).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
    });
    if let Some(i) = remove {
        side.attachments.remove(i);
    }
    ui.horizontal_wrapped(|ui| {
        if widgets::ghost(ui, pal, icons::IMAGE, t("card.attach_image")).clicked() {
            pick = Some(false);
        }
        if widgets::ghost(ui, pal, icons::MUSIC, t("card.attach_sound")).clicked() {
            pick = Some(true);
        }
    });
    pick
}

fn card_editor(app: &mut App, ctx: &egui::Context, e: &mut CardEditor) -> bool {
    let pal = app.pal;
    let rtl = app.rtl;
    let adding = e.card.is_none();
    let decks: Vec<(u64, String)> = app.lib.decks.iter().map(|d| (d.id, d.name.clone())).collect();
    let front_html = e.front.html();
    if adding {
        let stale = e.duplicate.as_ref().is_none_or(|(h, d, _)| *h != front_html || *d != e.deck);
        if stale {
            let hit = app.lib.has_duplicate(e.deck, &front_html, None);
            e.duplicate = Some((front_html.clone(), e.deck, hit));
        }
    }
    let duplicate = adding && e.duplicate.as_ref().is_some_and(|d| d.2);
    #[derive(PartialEq)]
    enum Act {
        Save(bool),
        Cancel,
        Delete,
    }
    let mut act = None;
    let mut pick: Option<(bool, bool)> = None;
    let (_, close) = modal(ctx, "card-editor", 580.0, |ui| {
        ui.label(bold_text(if adding { t("card.add") } else { t("card.edit") }, 20.0));
        ui.label(RichText::new(t("card.deck")).color(pal.muted).size(13.0));
        let shown = decks.iter().find(|d| d.0 == e.deck).map(|d| d.1.clone()).unwrap_or_default();
        egui::ComboBox::from_id_salt("card-deck").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
            for (id, name) in &decks {
                ui.selectable_value(&mut e.deck, *id, name);
            }
        });
        let mut focus = e.focus;
        if let Some(sound) = side_editor(ui, &pal, rtl, &mut e.front, true, &mut focus) {
            pick = Some((sound, true));
        }
        e.focus = focus;
        if let Some(sound) = side_editor(ui, &pal, rtl, &mut e.back, false, &mut false) {
            pick = Some((sound, false));
        }
        ui.add_space(2.0);
        ui.label(RichText::new(t("card.tags")).color(pal.muted).size(13.0));
        ui.add(egui::TextEdit::singleline(&mut e.tags).hint_text(t("card.tags_hint")).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9)));
        if duplicate {
            ui.label(widgets::note(icons::TRIANGLE_ALERT, &t("card.duplicate"), 14.0, pal.repeat));
        }
        if let Some(err) = &e.error {
            ui.label(RichText::new(err).color(pal.danger));
        }
        ui.add_space(4.0);
        let submit = ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
        ui.horizontal_wrapped(|ui| {
            if widgets::primary(ui, &pal, icons::CHECK, t("act.save")).clicked() || submit {
                act = Some(Act::Save(false));
            }
            if adding && widgets::soft(ui, &pal, icons::PLUS, t("card.save_another")).clicked() {
                act = Some(Act::Save(true));
            }
            if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                act = Some(Act::Cancel);
            }
            if !adding && widgets::danger(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                act = Some(Act::Delete);
            }
        });
    });

    if let Some((sound, front)) = pick {
        let (tx, ctx2) = (app.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let dialog = if sound {
                rfd::FileDialog::new().add_filter("Audio", &["mp3", "ogg", "wav", "flac", "m4a", "aac", "opus"])
            } else {
                rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
            };
            let _ = tx.send(Msg::MediaPicked { sound, front, path: dialog.pick_file() });
            ctx2.request_repaint();
        });
    }
    match act {
        Some(Act::Save(another)) => {
            if e.front.is_empty() {
                e.error = Some(t("card.err_term").to_owned());
                return true;
            }
            if e.back.is_empty() {
                e.error = Some(t("card.err_meaning").to_owned());
                return true;
            }
            let (front, back) = (e.front.html(), e.back.html());
            let tags: Vec<String> = e.tags.split_whitespace().map(str::to_owned).collect();
            let result = match e.card {
                None => app.lib.add_card(e.deck, front, back, tags, None).map(|_| ()),
                Some(id) => app.lib.update_card(id, front, back, tags).map(|()| {
                    if e.deck != e.original_deck {
                        app.lib.move_cards(&std::iter::once(id).collect(), e.deck);
                    }
                }),
            };
            match result {
                Ok(()) => {
                    app.home.rows_revision = u64::MAX;
                    app.media.clear();
                    if another {
                        let deck = e.deck;
                        *e = CardEditor::new(deck);
                        app.say(&t("card.saved").to_owned(), ctx);
                        return true;
                    }
                    false
                }
                Err(msg) => {
                    e.error = Some(msg);
                    true
                }
            }
        }
        Some(Act::Delete) => {
            if let Some(id) = e.card {
                app.delete_cards_now(&[id], ctx);
            }
            false
        }
        Some(Act::Cancel) => false,
        // Esc or a click outside must not throw away a half-written card.
        None => !close || e.dirty(),
    }
}

fn card_viewer(app: &mut App, ctx: &egui::Context, v: &mut Viewer) -> bool {
    use egui::{Key, Sense, vec2};
    let pal = app.pal;
    let rtl = app.rtl;
    let compact = app.compact;
    let hide_echo = app.lib.settings.hide_front_echo;
    let revision = app.lib.content_revision;
    let Some(&id) = v.order.get(v.index) else { return false };
    let Some((deck_id, card)) = app.lib.find_card(id).map(|(d, c)| (d.id, c.clone())) else { return false };
    #[derive(PartialEq)]
    enum Act {
        Flip,
        Step(isize),
        Edit,
        Delete,
        Close,
    }
    let mut act = None;
    let mut play = None;
    let total = v.order.len();
    // Keys are read before the dialog so a text field can never lose them.
    ctx.input(|i| {
        let (prev, next) = if rtl { (Key::ArrowRight, Key::ArrowLeft) } else { (Key::ArrowLeft, Key::ArrowRight) };
        if i.key_pressed(Key::Space) || i.key_pressed(Key::Enter) || i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown) {
            act = Some(Act::Flip);
        } else if i.key_pressed(prev) {
            act = Some(Act::Step(-1));
        } else if i.key_pressed(next) {
            act = Some(Act::Step(1));
        }
    });
    let scale = app.lib.settings.card_text.scale();
    let (_, close) = modal(ctx, "card-viewer", 680.0, |ui| {
        let title = tf("view.title", &[&(v.index + 1), &total]);
        ui.label(RichText::new(title).color(pal.muted).size(13.5));
        let source = if v.flipped { card.shown_back(hide_echo) } else { card.front.as_str() };
        let width = ui.available_width();
        let height = match v.fit {
            Some((c, r, h)) if (c, r) == (id, revision) => h,
            _ => {
                let (front, back) = (html::to_blocks(&card.front), html::to_blocks(card.shown_back(hide_echo)));
                let h = super::face::fit_height(&[&front, &back], width, compact, scale, if compact { 170.0 } else { 200.0 }, if compact { 380.0 } else { 440.0 });
                v.fit = Some((id, revision, h));
                h
            }
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let blocks = v.blocks.get(source).to_vec();
        let face = super::face::Face {
            pal: &pal,
            rtl,
            front: !v.flipped,
            compact,
            scale,
            label: if v.flipped { t("study.meaning") } else { t("study.term") },
            tone: None,
        };
        if super::face::draw(ui, &mut app.media, &face, &blocks, rect, Id::unique("viewer-face"), &mut play) {
            act = Some(Act::Flip);
        }
        ui.horizontal_wrapped(|ui| {
            let (prev_icon, next_icon) = if rtl { (icons::CHEVRON_RIGHT, icons::CHEVRON_LEFT) } else { (icons::CHEVRON_LEFT, icons::CHEVRON_RIGHT) };
            ui.add_enabled_ui(v.index > 0, |ui| {
                if widgets::icon_button(ui, &pal, prev_icon, t("view.prev")).clicked() {
                    act = Some(Act::Step(-1));
                }
            });
            ui.add_enabled_ui(v.index + 1 < total, |ui| {
                if widgets::icon_button(ui, &pal, next_icon, t("view.next")).clicked() {
                    act = Some(Act::Step(1));
                }
            });
            if widgets::soft(ui, &pal, icons::ROTATE_CCW, t("view.flip")).clicked() {
                act = Some(Act::Flip);
            }
            if widgets::ghost(ui, &pal, icons::PENCIL, t("act.edit")).clicked() {
                act = Some(Act::Edit);
            }
            if widgets::danger(ui, &pal, icons::TRASH_2, t("act.delete")).clicked() {
                act = Some(Act::Delete);
            }
            if widgets::ghost(ui, &pal, icons::X, t("act.close")).clicked() {
                act = Some(Act::Close);
            }
        });
    });
    if let Some(name) = play {
        app.play_sound(&name, ctx);
    }
    match act {
        Some(Act::Flip) => {
            v.flipped = !v.flipped;
            true
        }
        Some(Act::Step(d)) => {
            let next = v.index.saturating_add_signed(d).min(total.saturating_sub(1));
            v.index = next;
            v.flipped = false;
            true
        }
        Some(Act::Edit) => {
            app.dialog = Some(Dialog::EditCard(Box::new(CardEditor::edit(deck_id, &card))));
            false
        }
        Some(Act::Delete) => {
            app.dialog = Some(Dialog::DeleteCards(vec![id]));
            false
        }
        Some(Act::Close) => false,
        None => !close,
    }
}
