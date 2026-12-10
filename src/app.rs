//! Application shell: state, navigation, responsive sidebar, background-task plumbing, autosave,
//! toasts. Screens live in `app/`: library, deck_editor, study, stats_view, notes_view,
//! settings_view, dialogs, widgets.

mod deck_editor;
mod dialogs;
mod face;
mod library;
mod notes_view;
mod quiz_view;
mod settings_view;
mod stats_view;
mod study;
mod widgets;

use crate::audio::Audio;
use crate::fonts;
use crate::i18n::{self, tr, trfl, trl};
use crate::media::MediaCache;
use crate::model::{self, Deck, Note, Schedule};
use crate::quiz::TestLog;
use crate::settings::{Settings, View};
use crate::stats::StatsData;
use crate::storage::Store;
use crate::tasks::{self, ExportKind, Msg, Tasks};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, RichText, Stroke};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use uuid::Uuid;
use widgets::{button, Icon, Kind};

const AUTOSAVE_DELAY: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Library,
    Deck,
    Study,
    Quiz,
    Notes,
    Stats,
    Settings,
}

enum Dialog {
    NewDeck { name: String, desc: String, focus: bool },
    RenameDeck { id: Uuid, name: String, focus: bool },
    DeleteDeck(Uuid),
    Export { id: Uuid, kind: ExportKind, progress: bool },
    DeleteNote(Uuid),
    CardFromSelection { note: Uuid, front: String, back: String, deck: Option<Uuid>, new_deck: String, focus: bool },
    ExtractCards {
        note: Uuid,
        items: Vec<notes_view::ExtractItem>,
        deck: Option<Uuid>,
        new_deck: String,
        existing: HashSet<String>,
        existing_for: Option<Option<Uuid>>,
    },
    ResetDeck { id: Uuid, gems: bool, tests: bool },
    ResetSettings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Info,
    Success,
    Error,
}

struct Toast {
    /// Logical (not yet reordered) text; drawn with `widgets::block`.
    text: String,
    kind: ToastKind,
    born: Instant,
}

struct Busy {
    label: String,
    progress: Option<f32>,
}

pub struct FunkiApp {
    store: Store,
    settings: Settings,
    saved_settings: Settings,
    decks: Vec<Deck>,
    notes: Vec<Note>,
    stats: StatsData,
    stats_dirty: bool,
    tests: TestLog,
    tests_dirty: bool,
    quiz: quiz_view::QuizUi,
    dirty_decks: HashSet<Uuid>,
    dirty_notes: HashSet<Uuid>,
    notes_ui: notes_view::NotesState,
    last_change: Option<Instant>,
    screen: Screen,
    editor: deck_editor::EditorState,
    study: Option<study::StudyState>,
    media: MediaCache,
    audio: Audio,
    library_search: String,
    dialog: Option<Dialog>,
    toasts: Vec<Toast>,
    warnings: Vec<String>,
    busy: Option<Busy>,
    tasks: Tasks,
    logo: Option<egui::TextureHandle>,
    fonts_loaded: Option<Vec<String>>,
    applied_zoom: f32,
    fullscreen: bool,
    want_fullscreen: Option<bool>,
    /// Held for the life of the process; releasing it (on exit) frees the single-instance lock.
    _instance_lock: Option<std::fs::File>,
}

/// Two Funki windows writing the same files would overwrite each other's changes, so take an
/// exclusive lock and warn if another instance already holds it. (The lock is advisory and is
/// released automatically by the OS when the process ends, even after a crash.)
fn acquire_instance_lock(store: &Store, warnings: &mut Vec<String>) -> Option<std::fs::File> {
    let path = store.root().join("funki.lock");
    let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(path).ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            warnings.push(trl("Funki appears to be open in another window. Changes made in both windows can overwrite each other - please close one of them."));
            None
        }
        Err(_) => None,
    }
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    const PNG: &[u8] = include_bytes!("../assets/icons/funki-256.png");
    let img = image::load_from_memory_with_format(PNG, image::ImageFormat::Png).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ctx.load_texture("funki-logo", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR))
}

impl FunkiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let mut warnings = Vec::new();

        // If the normal data directory is not writable, fall back to a temp folder and say so.
        let store = match Store::open_default() {
            Ok(s) => s,
            Err(e) => {
                warnings.push(trfl("Could not open your data folder ({error}). Using a temporary folder; changes may be lost.", &[("error", e.to_string())]));
                Store::open_at(std::env::temp_dir().join("funki-fallback")).expect("temporary directory must be writable")
            }
        };
        let settings = store.load_settings();
        i18n::set_lang(settings.language.unwrap_or_else(i18n::detect_system));
        let decks = store.load_decks();
        let notes = store.load_notes();
        warnings.extend(decks.warnings);
        warnings.extend(notes.warnings);

        theme::install(ctx, settings.theme, settings.palette);
        ctx.set_zoom_factor(settings.ui_scale);
        let tasks = Tasks::new();
        fonts::spawn_loader(ctx.clone(), tasks.tx.clone());

        let mut app = FunkiApp {
            stats: store.load_stats(),
            tests: store.load_tests(),
            tests_dirty: false,
            quiz: Default::default(),
            store,
            saved_settings: settings.clone(),
            applied_zoom: settings.ui_scale,
            settings,
            decks: decks.items,
            notes: notes.items,
            stats_dirty: false,
            dirty_decks: HashSet::new(),
            dirty_notes: HashSet::new(),
            notes_ui: Default::default(),
            last_change: None,
            screen: Screen::Library,
            editor: deck_editor::EditorState::new(Uuid::nil()),
            study: None,
            media: MediaCache::default(),
            audio: Audio::default(),
            library_search: String::new(),
            dialog: None,
            toasts: Vec::new(),
            warnings,
            busy: None,
            tasks,
            logo: load_logo(ctx),
            fonts_loaded: None,
            fullscreen: false,
            want_fullscreen: None,
            _instance_lock: None,
        };
        app.editor.deck = None;
        app._instance_lock = acquire_instance_lock(&app.store, &mut app.warnings);

        // Restore where the user left off.
        match app.settings.last_view {
            View::Notes => {
                app.screen = Screen::Notes;
                app.notes_ui.selected = app.settings.last_note.filter(|id| app.notes.iter().any(|n| n.id == *id));
            }
            View::Stats => app.screen = Screen::Stats,
            View::Settings => app.screen = Screen::Settings,
            _ => {
                if app.settings.editor_open {
                    if let Some(id) = app.settings.last_deck.filter(|id| app.decks.iter().any(|d| d.id == *id)) {
                        let card = app.settings.last_card;
                        app.open_deck(id);
                        let has = |c: Uuid| app.decks.iter().any(|d| d.id == id && d.card(c).is_some());
                        app.editor.selected = card.filter(|c| has(*c));
                    }
                }
            }
        }

        // Files passed on the command line ("Open with Funki", double-click, `funki deck.apkg`).
        let cli: Vec<PathBuf> = std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .map(|e| matches!(e.to_string_lossy().to_lowercase().as_str(), "apkg" | "colpkg" | "csv" | "tsv" | "txt"))
                        .unwrap_or(false)
            })
            .collect();
        if !cli.is_empty() {
            app.start_import(ctx, Some(cli));
        }
        app
    }

    // ---- navigation & small helpers -----------------------------------------------------------

    fn go(&mut self, screen: Screen) {
        if self.screen == Screen::Notes && screen != Screen::Notes {
            self.prune_empty_notes();
        }
        if screen != Screen::Study {
            self.study = None; // leaving a session abandons it; answered cards are already saved
            self.media.clear();
            self.audio.stop();
            if self.fullscreen {
                self.fullscreen = false;
                self.want_fullscreen = Some(false);
            }
        }
        self.screen = screen;
        self.settings.last_view = match screen {
            Screen::Library | Screen::Deck | Screen::Study | Screen::Quiz => View::Decks,
            Screen::Notes => View::Notes,
            Screen::Stats => View::Stats,
            Screen::Settings => View::Settings,
        };
        self.settings.editor_open = screen == Screen::Deck;
    }

    fn open_deck(&mut self, id: Uuid) {
        self.editor = deck_editor::EditorState::new(id);
        self.settings.last_deck = Some(id);
        self.go(Screen::Deck);
    }

    /// `text` is logical text (use `trl` / `trfl`).
    fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        if self.toasts.iter().any(|t| t.text == text) {
            return;
        }
        if self.toasts.len() >= 4 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast { text, kind, born: Instant::now() });
    }

    fn mark_dirty(&mut self, id: Uuid) {
        self.dirty_decks.insert(id);
        self.last_change = Some(Instant::now());
    }

    fn mark_stats_dirty(&mut self) {
        self.stats_dirty = true;
        self.last_change = Some(Instant::now());
    }

    fn sort_decks(&mut self) {
        self.decks.sort_by_key(|d| crate::note_cards::fold(&d.name));
    }

    // ---- persistence --------------------------------------------------------------------------

    fn flush(&mut self) {
        let ids: Vec<Uuid> = self.dirty_decks.drain().collect();
        let mut first_error: Option<String> = None;
        for id in ids {
            if let Some(deck) = self.decks.iter().find(|d| d.id == id) {
                if let Err(e) = self.store.save_deck(deck) {
                    log::error!("saving deck {} failed: {e}", deck.name);
                    first_error.get_or_insert(e.to_string());
                    self.dirty_decks.insert(id); // keep it dirty so we retry
                }
            }
        }
        let note_ids: Vec<Uuid> = self.dirty_notes.drain().collect();
        for id in note_ids {
            if let Some(note) = self.notes.iter().find(|n| n.id == id) {
                if let Err(e) = self.store.save_note(note) {
                    log::error!("saving note failed: {e}");
                    first_error.get_or_insert(e.to_string());
                    self.dirty_notes.insert(id);
                }
            }
        }
        if self.stats_dirty {
            match self.store.save_stats(&self.stats) {
                Ok(()) => self.stats_dirty = false,
                Err(e) => {
                    log::error!("saving statistics failed: {e}");
                    first_error.get_or_insert(e.to_string());
                }
            }
        }
        if self.tests_dirty {
            match self.store.save_tests(&self.tests) {
                Ok(()) => self.tests_dirty = false,
                Err(e) => {
                    log::error!("saving test history failed: {e}");
                    first_error.get_or_insert(e.to_string());
                }
            }
        }
        if let Some(msg) = first_error {
            self.last_change = Some(Instant::now());
            self.toast(ToastKind::Error, trfl("Could not save your changes: {error}", &[("error", msg)]));
        }
    }

    fn persist_settings(&mut self) {
        if self.settings != self.saved_settings {
            if let Err(e) = self.store.save_settings(&self.settings) {
                log::error!("saving settings failed: {e}");
            }
            self.saved_settings = self.settings.clone(); // don't retry every frame
        }
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        self.persist_settings();
        if self.dirty_decks.is_empty() && self.dirty_notes.is_empty() && !self.stats_dirty && !self.tests_dirty {
            return;
        }
        let idle = self.last_change.map_or(true, |t| t.elapsed() >= AUTOSAVE_DELAY);
        if idle {
            self.flush();
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    // ---- deck operations ----------------------------------------------------------------------

    fn create_deck(&mut self, name: &str, desc: &str) -> Uuid {
        let mut deck = Deck::new(name);
        deck.description = desc.trim().to_string();
        let id = deck.id;
        if let Err(e) = self.store.save_deck(&deck) {
            self.toast(ToastKind::Error, trfl("Could not save the new deck: {error}", &[("error", e.to_string())]));
            self.dirty_decks.insert(id);
        }
        self.decks.push(deck);
        self.sort_decks();
        id
    }

    fn rename_deck(&mut self, id: Uuid, name: &str) {
        if let Some(d) = self.decks.iter_mut().find(|d| d.id == id) {
            d.name = model::normalize_name(name, "Untitled deck");
            d.touch();
            self.mark_dirty(id);
            self.sort_decks();
        }
    }

    /// Make every card of the deck new again; optionally also clear its gems/statistics and test history.
    fn reset_deck(&mut self, id: Uuid, gems: bool, tests: bool) {
        let Some(deck) = self.decks.iter_mut().find(|d| d.id == id) else { return };
        for c in deck.cards.iter_mut() {
            c.schedule = Schedule::default();
            c.touch();
        }
        deck.touch();
        self.mark_dirty(id);
        if gems {
            self.stats.decks.remove(&id);
            self.mark_stats_dirty();
        }
        if tests {
            self.tests.remove_deck(id);
            self.mark_tests_dirty();
        }
        self.toast(ToastKind::Success, trl("Deck progress was reset."));
    }

    fn delete_deck(&mut self, id: Uuid) {
        match self.store.delete_deck(id) {
            Ok(()) => {
                self.decks.retain(|d| d.id != id);
                self.dirty_decks.remove(&id);
                if self.editor.deck == Some(id) {
                    self.editor.deck = None;
                    self.go(Screen::Library);
                }
                if self.settings.last_deck == Some(id) {
                    self.settings.last_deck = None;
                    self.settings.last_card = None;
                }
                self.toast(ToastKind::Success, trl("Deck deleted. Its file was moved to the trash folder."));
            }
            Err(e) => self.toast(ToastKind::Error, trfl("Could not delete the deck: {error}", &[("error", e.to_string())])),
        }
    }

    fn start_import(&mut self, ctx: &egui::Context, paths: Option<Vec<PathBuf>>) {
        if self.busy.is_some() {
            self.toast(ToastKind::Info, trl("Please wait for the current task to finish."));
            return;
        }
        self.busy = Some(Busy { label: trl("Importing…"), progress: None });
        tasks::spawn_import(self.store.clone(), ctx.clone(), self.tasks.tx.clone(), paths, self.settings.import_keep_progress);
    }

    fn start_export(&mut self, ctx: &egui::Context, id: Uuid, kind: ExportKind, include_progress: bool) {
        if self.busy.is_some() {
            self.toast(ToastKind::Info, trl("Please wait for the current task to finish."));
            return;
        }
        let Some(deck) = self.decks.iter().find(|d| d.id == id).cloned() else { return };
        self.busy = Some(Busy { label: trl("Exporting…"), progress: None });
        tasks::spawn_export(self.store.clone(), ctx.clone(), self.tasks.tx.clone(), deck, kind, include_progress);
    }

    fn poll_tasks(&mut self) {
        while let Ok(msg) = self.tasks.rx.try_recv() {
            match msg {
                Msg::Status(s) => {
                    if let Some(b) = &mut self.busy {
                        b.label = s;
                    }
                }
                Msg::Progress(f) => {
                    if let Some(b) = &mut self.busy {
                        b.progress = Some(f.clamp(0.0, 1.0));
                    }
                }
                Msg::Imported { decks, unsaved, warnings, source, media_files } => {
                    let n = decks.len();
                    let cards: usize = decks.iter().map(|d| d.cards.len()).sum();
                    self.decks.extend(decks);
                    self.sort_decks();
                    for id in unsaved {
                        self.mark_dirty(id);
                    }
                    let text = trfl("Imported {n} deck(s) with {cards} cards and {media} media file(s) from {source}.", &[("n", n.to_string()), ("cards", cards.to_string()), ("media", media_files.to_string()), ("source", source.clone())]);
                    self.toast(ToastKind::Success, text);
                    for w in warnings.into_iter().take(10) {
                        self.warnings.push(format!("{source}: {w}"));
                    }
                }
                Msg::Exported { path, cards, warnings } => {
                    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                    self.toast(ToastKind::Success, trfl("Exported {cards} cards to {file}.", &[("cards", cards.to_string()), ("file", file)]));
                    for w in warnings.into_iter().take(10) {
                        self.warnings.push(format!("Export: {w}"));
                    }
                }
                Msg::Failed(e) => self.toast(ToastKind::Error, e),
                Msg::Idle => self.busy = None,
                Msg::FontsLoaded(list) => self.fonts_loaded = Some(list),
            }
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.start_import(ctx, Some(dropped));
        }
    }

    fn sync_zoom(&mut self, ctx: &egui::Context) {
        if (self.settings.ui_scale - self.applied_zoom).abs() > 0.001 {
            ctx.set_zoom_factor(self.settings.ui_scale);
            self.applied_zoom = self.settings.ui_scale;
        }
        if let Some(on) = self.want_fullscreen.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            ctx.request_repaint();
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) {
            match self.screen {
                Screen::Deck => self.editor.want_new_card = true,
                Screen::Notes => self.notes_ui.want_new = true,
                Screen::Study => {}
                _ => self.dialog = Some(Dialog::NewDeck { name: String::new(), desc: String::new(), focus: true }),
            }
        }
        if self.screen != Screen::Study && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.start_import(ctx, None);
        }
    }

    // ---- chrome -------------------------------------------------------------------------------

    fn sidebar(&mut self, ctx: &egui::Context, p: &Palette) {
        let compact = widgets::screen_width(ctx) < widgets::COMPACT_WIDTH;
        let today = model::today();
        let due: usize = self.decks.iter().map(|d| d.stats(today).due).sum();
        let panel = if i18n::lang().is_rtl() { egui::SidePanel::right("sidebar") } else { egui::SidePanel::left("sidebar") };
        panel
            .exact_width(if compact { 72.0 } else { 214.0 })
            .resizable(false)
            .frame(Frame::new().fill(p.sidebar).stroke(Stroke::new(1.0_f32, p.border)).inner_margin(Margin::same(if compact { 10 } else { 16 })))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(logo) = &self.logo {
                        ui.add(egui::Image::new(logo).fit_to_exact_size(vec2(34.0, 34.0)));
                    }
                    if !compact {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Funki").size(22.0).strong().color(p.text));
                    }
                });
                ui.add_space(20.0);

                let mut target = None;
                let in_decks = matches!(self.screen, Screen::Library | Screen::Deck | Screen::Study);
                if widgets::nav_item(ui, p, Icon::Decks, &tr("Decks"), in_decks, (due > 0).then_some(due), compact).clicked() {
                    target = Some(Screen::Library);
                }
                if widgets::nav_item(ui, p, Icon::Test, &tr("Tests"), self.screen == Screen::Quiz, None, compact).clicked() {
                    target = Some(Screen::Quiz);
                }
                if widgets::nav_item(ui, p, Icon::Stats, &tr("Statistics"), self.screen == Screen::Stats, None, compact).clicked() {
                    target = Some(Screen::Stats);
                }
                if widgets::nav_item(ui, p, Icon::Notes, &tr("Notes"), self.screen == Screen::Notes, None, compact).clicked() {
                    target = Some(Screen::Notes);
                }
                if widgets::nav_item(ui, p, Icon::Settings, &tr("Settings"), self.screen == Screen::Settings, None, compact).clicked() {
                    target = Some(Screen::Settings);
                }
                if let Some(t) = target {
                    self.go(t);
                }

                egui::TopBottomPanel::bottom("sidebar_bottom").frame(Frame::NONE).show_inside(ui, |ui| {
                    if self.busy.is_some() {
                        ui.add(egui::Spinner::new());
                    }
                    if !compact {
                        ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).size(12.0).color(p.text_dim.gamma_multiply(0.7)));
                    }
                });
            });
    }

    fn busy_bar(&self, ui: &mut egui::Ui, p: &Palette) {
        let Some(b) = &self.busy else { return };
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new());
            ui.label(RichText::new(&b.label).size(13.5).color(p.text_dim));
            if let Some(f) = b.progress {
                ui.add(egui::ProgressBar::new(f).desired_height(6.0).desired_width(ui.available_width().min(240.0)));
            }
        });
        ui.add_space(8.0);
    }

    fn banner(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.warnings.is_empty() {
            return;
        }
        let mut dismiss = false;
        Frame::new()
            .fill(p.warn.gamma_multiply(0.14))
            .stroke(Stroke::new(1.0_f32, p.warn.gamma_multiply(0.5)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for w in self.warnings.iter().take(4) {
                    widgets::block(ui, w, 13.5, p.warn, false);
                }
                if self.warnings.len() > 4 {
                    let more = trfl("…and {n} more", &[("n", (self.warnings.len() - 4).to_string())]);
                    widgets::block(ui, &more, 13.0, p.text_dim, false);
                }
                ui.add_space(4.0);
                if button(ui, p, Kind::Ghost, &tr("Dismiss")).clicked() {
                    dismiss = true;
                }
            });
        ui.add_space(12.0);
        if dismiss {
            self.warnings.clear();
        }
    }

    fn drop_overlay(&self, ctx: &egui::Context, p: &Palette) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop_overlay")));
        let r = ctx.screen_rect();
        painter.rect_filled(r, CornerRadius::ZERO, p.bg.gamma_multiply(0.9));
        let inner = r.shrink(24.0);
        painter.rect_filled(inner, CornerRadius::same(20), p.accent_soft);
        painter.text(r.center(), Align2::CENTER_CENTER, tr("Drop .apkg, .csv or .txt files to import"), FontId::proportional(24.0), p.text);
    }

    fn toasts_ui(&mut self, ctx: &egui::Context, p: &Palette) {
        self.toasts.retain(|t| t.born.elapsed() < if t.kind == ToastKind::Error { Duration::from_secs(9) } else { Duration::from_secs(5) });
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let width = (widgets::screen_width(ctx) - 40.0).clamp(160.0, 400.0);
        let (anchor, offset) = if i18n::lang().is_rtl() { (Align2::LEFT_BOTTOM, vec2(20.0, -20.0)) } else { (Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0)) };
        egui::Area::new(egui::Id::new("toasts"))
            .order(egui::Order::Foreground)
            .anchor(anchor, offset)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width(width);
                for t in &self.toasts {
                    let color = match t.kind {
                        ToastKind::Info => p.accent,
                        ToastKind::Success => p.success,
                        ToastKind::Error => p.danger,
                    };
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.7)))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(width - 30.0);
                            widgets::block(ui, &t.text, 14.0, p.text, false);
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

impl eframe::App for FunkiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_tasks();
        self.handle_drops(ctx);
        self.sync_zoom(ctx);
        self.shortcuts(ctx);

        let p = theme::pal(ctx);
        let focus_mode = self.screen == Screen::Study;
        if !focus_mode {
            self.sidebar(ctx, &p);
        }
        let narrow = widgets::screen_width(ctx) < widgets::NARROW_WIDTH;
        let margin = if focus_mode {
            Margin::symmetric(18, 12)
        } else if narrow {
            Margin::symmetric(14, 12)
        } else {
            Margin::symmetric(28, 22)
        };
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(margin)).show(ctx, |ui| {
            if !focus_mode {
                self.busy_bar(ui, &p);
                self.banner(ui, &p);
            }
            match self.screen {
                Screen::Library => self.library_ui(ui),
                Screen::Deck => self.deck_editor_ui(ui),
                Screen::Study => self.study_ui(ui),
                Screen::Quiz => self.quiz_screen(ui),
                Screen::Notes => self.notes_screen(ui),
                Screen::Stats => self.stats_screen(ui),
                Screen::Settings => self.settings_ui(ui),
            }
        });
        self.show_dialogs(ctx);
        self.drop_overlay(ctx, &p);
        self.toasts_ui(ctx, &p);
        self.autosave(ctx);
    }

    /// The colour shown behind everything while the window is being resized or switches to/from
    /// fullscreen. eframe's default is a dark translucent grey, which flashes visibly on light themes.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    /// Called periodically and on exit by eframe: flush everything.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.flush();
        self.persist_settings();
    }
}
