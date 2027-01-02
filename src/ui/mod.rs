// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The Funki window.

pub mod audio;
pub mod content;
#[cfg(feature = "dev")]
pub mod dev;
/// The screenshot and demo-data hooks are for development builds only (`--features dev`).
#[cfg(not(feature = "dev"))]
pub mod dev {
    use super::App;
    use funki::core::library::Library;
    pub fn simulate_failure(_renderer: &str) {}
    pub fn window_size() -> Option<[f32; 2]> {
        None
    }
    pub fn seed_if_requested(_lib: &mut Library) {}
    pub fn note_frame_time(_what: &str, _took: std::time::Duration) {}
    pub fn note_interval() {}
    pub fn scroll_input(_raw: &mut eframe::egui::RawInput) {}
    pub fn frame(_app: &mut App, _ctx: &eframe::egui::Context) {}
}
pub mod fonts;
pub mod i18n;
pub mod icons;
pub mod theme;
pub mod widgets;

#[cfg(test)]
mod glyphs;
mod browse;
mod create;
mod daily;
mod dialogs;
mod exam;
mod retention;
mod face;
mod home;
mod data;
mod milestones;
mod tree;
mod tree_care;
mod notes;
mod settings;
mod statsview;
mod study;
mod svg;

use eframe::egui::{self, Align, CentralPanel, Color32, Frame, Layout, Margin, Panel, RichText, Ui};
use funki::anki::import::Package;
use funki::core::interchange::{self, CsvImport};
use funki::core::library::Library;
use funki::core::model::{Language, ThemeChoice};
use funki::core::store::InstanceLock;
use i18n::{t, tf};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use theme::Palette;

pub use dialogs::Dialog;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Decks,
    Deck(u64),
    Notes,
    Retention,
    Stats,
    Tree,
    Settings,
}

/// Navigation keys read once per frame, for screens that want them.
#[derive(Clone, Copy, Default)]
pub struct Nav {
    /// Backspace outside a text field.
    pub back: bool,
    /// Tab outside a text field; `true` when Shift was held.
    pub tab: Option<bool>,
}

/// Results coming back from background threads.
pub enum Msg {
    ImportPicked(Option<PathBuf>),
    Parsed(Result<Parsed, String>),
    ExportPicked(ExportKind, u64, Option<PathBuf>),
    Exported(Result<String, String>),
    MediaPicked { sound: bool, front: bool, path: Option<PathBuf> },
    BackupPicked(Option<PathBuf>),
    /// The backup file chosen for restoring, and whether this is the first-run question.
    RestorePicked(Option<PathBuf>, bool),
    FolderPicked(Option<PathBuf>),
    Restored(Result<funki::core::backup::Summary, String>),
    Erased(Result<(), String>),
    /// A daily copy failed (only the first failure of a session is shown).
    AutoCopy(Result<(), String>),
}

pub enum Parsed {
    Anki(Package),
    Csv(CsvImport),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ExportKind {
    Apkg,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: f64,
    /// Offer to undo the last deletion.
    pub undo: Option<Undo>,
}

pub enum Undo {
    Cards(Vec<(u64, funki::core::model::Card)>),
    Decks(funki::core::library::DeletedDecks),
    Reset(funki::core::library::ResetBackup),
    Clean(funki::core::library::CleanBackup),
    Tests(Vec<funki::core::quiz::TestResult>),
    Milestones(funki::core::milestones::Backup, Box<funki::core::garden::Garden>),
}

/// Width of the side bar when it shows names, and when it shows only icons.
const SIDEBAR_OPEN: f32 = 232.0;
const SIDEBAR_CLOSED: f32 = 68.0;
/// Space kept free below the credit at the bottom of the side bar.
const FOOTER_BOTTOM: f32 = 22.0;
/// Where support and donations are arranged: through the project page on GitHub.
pub const REPO_URL: &str = "https://github.com/mohammaddawoodomidi/Funki";

pub struct App {
    pub lib: Library,
    _lock: Option<InstanceLock>,
    pub pal: Palette,
    pub screen: Screen,
    pub study: Option<study::Study>,
    /// The round whose quick test is being taken or reviewed.
    pub round: Option<study::Round>,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub media: content::MediaCache,
    pub audio: audio::Audio,
    pub nav: Nav,
    /// Set by `raw_input_hook` when Tab was pressed and taken away from egui's focus movement.
    tab_event: Option<bool>,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub busy: Option<String>,
    pub browse: browse::State,
    pub notes: notes::State,
    pub create: create::State,
    pub quiz: exam::State,
    pub retention: retention::Cache,
    pub tree: tree::State,
    pub home: home::State,
    pub narrow: bool,
    pub compact: bool,
    pub rtl: bool,
    applied: Option<(ThemeChoice, funki::core::model::Accent, bool, u32, Language)>,
    last_flush: Instant,
    /// Window size last seen and when it last changed (see `choose_frame_queue`).
    window_size: egui::Vec2,
    resized_at: f64,
    pub save_error: Option<String>,
    closing: bool,
    /// Set while a window saved as maximised has not yet been seen maximised.
    restore_max: Option<RestoreMax>,
    was_maximized: bool,
    /// Set while data on disk is being swapped; the library in memory must not write meanwhile.
    pub frozen: bool,
    /// What the installer left to say which installation this is (see `data::install_marker`).
    pub marker: Option<String>,
    pub copy_running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub last_copy: Instant,
    pub last_copy_revision: u64,
    copy_error_shown: bool,
}

#[derive(Debug, Default)]
struct RestoreMax {
    started: Option<f64>,
    tries: u8,
}

/// Seconds without a size change after which a window resize counts as finished.
const RESIZE_SETTLE: f64 = 0.4;

impl App {
    /// Plays a sound effect if the learner has them switched on. With effects off this never
    /// touches the sound device.
    pub fn effect(&mut self, sfx: funki::core::sfx::Sfx) {
        if self.lib.settings.sound_effects {
            let volume = f32::from(self.lib.settings.sound_volume.min(100)) / 100.0;
            self.audio.play_effect(sfx, volume);
        }
    }

    /// Remembers where the window is, how big it is and whether it is maximised.
    ///
    /// Sizes and positions are kept in the same unit the window is created with: points at the
    /// operating system's own scale, without Funki's zoom. Egui reports its points with the zoom
    /// applied, so they are multiplied back; saving them as they come made the window a little
    /// larger at every start whenever the zoom was not 100%.
    fn remember(&mut self, ctx: &egui::Context) {
        use funki::core::model::WindowState;
        let now = ctx.input(|i| i.time);
        let (inner, outer, maximized, minimized, fullscreen) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false), v.fullscreen.unwrap_or(false))
        });
        let mut record = !minimized && !fullscreen;
        // Some window managers ignore a window that asks to open maximised; ask again once it
        // is up, and keep what was saved until it has happened (or has clearly been refused).
        if let Some(wait) = self.restore_max.as_mut() {
            if maximized {
                self.restore_max = None;
                self.was_maximized = true;
            } else {
                let since = *wait.started.get_or_insert(now);
                if now - since > 2.5 || wait.tries >= 3 {
                    self.restore_max = None;
                } else {
                    if now - since > 0.3 * f64::from(wait.tries + 1) {
                        wait.tries += 1;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                    }
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
                record = false;
            }
        }
        // The frame in which a window leaves the maximised state can still report the size it
        // had; wait for the next one.
        if self.was_maximized && !maximized {
            self.was_maximized = false;
            record = false;
            ctx.request_repaint();
        }
        if maximized {
            self.was_maximized = true;
        }
        if record && let Some(inner) = inner {
            let zoom = ctx.zoom_factor();
            let mut state = self.lib.settings.window.unwrap_or_default();
            if maximized {
                // Keep the normal size to come back to when un-maximising.
                state.maximized = true;
            } else {
                state = WindowState {
                    maximized: false,
                    ..WindowState::from_zoomed_points(
                        zoom,
                        outer.map(|r| [r.min.x, r.min.y]),
                        [inner.width(), inner.height()],
                        ctx.native_pixels_per_point(),
                    )
                };
            }
            let state = state.sanitized();
            if self.lib.settings.window != Some(state) {
                self.lib.settings.window = Some(state);
                self.lib.mark_settings();
            }
        }
        self.sync_prefs();
        let (name, deck) = match self.screen {
            Screen::Decks => ("decks", None),
            Screen::Deck(id) => ("deck", Some(id)),
            Screen::Notes => ("create", None),
            Screen::Retention => ("retention", None),
            Screen::Stats => ("stats", None),
            Screen::Tree => ("tree", None),
            Screen::Settings => ("settings", None),
        };
        if self.lib.settings.last_screen != name || (deck.is_some() && self.lib.settings.last_deck != deck) {
            self.lib.settings.last_screen = name.to_owned();
            if deck.is_some() {
                self.lib.settings.last_deck = deck;
            }
            self.lib.mark_settings();
        }
    }

    /// Puts the screen choices saved last time back where they belong.
    fn restore_prefs(&mut self) {
        let prefs = self.lib.settings.ui.clone();
        self.notes.load_prefs(&prefs);
        self.create.load_prefs(&prefs);
        self.quiz.load_prefs(&prefs);
    }

    /// Keeps the saved screen choices in step with the screens; saved on the usual short delay.
    fn sync_prefs(&mut self) {
        let mut prefs = self.lib.settings.ui.clone();
        self.notes.save_prefs(&mut prefs);
        self.create.save_prefs(&mut prefs);
        self.quiz.save_prefs(&mut prefs);
        if prefs != self.lib.settings.ui {
            self.lib.settings.ui = prefs;
            self.lib.mark_settings();
        }
    }

    /// Opens on the screen the person left (dialogs and study sessions are not reopened).
    fn restore_screen(&mut self) {
        self.screen = match self.lib.settings.last_screen.as_str() {
            "create" | "notes" => Screen::Notes,
            "retention" => Screen::Retention,
            "stats" => Screen::Stats,
            "tree" => Screen::Tree,
            "settings" => Screen::Settings,
            "deck" => match self.lib.settings.last_deck.filter(|id| self.lib.deck(*id).is_some()) {
                Some(id) => Screen::Deck(id),
                None => Screen::Decks,
            },
            _ => Screen::Decks,
        };
    }

    pub fn new(cc: &eframe::CreationContext<'_>, lib: Library, lock: Option<InstanceLock>) -> Self {
        theme::install_fonts(&cc.egui_ctx, &[]);
        let (tx, rx) = channel();
        let media = content::MediaCache::new(lib.media_dir());
        let lib_settings = lib.settings.clone();
        let mut app = App {
            pal: theme::palette(lib.settings.accent, false),
            lib,
            _lock: lock,
            screen: Screen::Decks,
            study: None,
            round: None,
            dialog: None,
            toast: None,
            media,
            audio: audio::Audio::default(),
            nav: Nav::default(),
            tab_event: None,
            tx,
            rx,
            busy: None,
            browse: browse::State::default(),
            notes: notes::State::default(),
            create: create::State::default(),
            quiz: exam::State::from_settings(&lib_settings),
            retention: retention::Cache::default(),
            tree: tree::State::default(),
            home: home::State { rows_revision: u64::MAX, ..Default::default() },
            narrow: false,
            compact: false,
            rtl: false,
            applied: None,
            last_flush: Instant::now(),
            window_size: egui::Vec2::ZERO,
            resized_at: f64::NEG_INFINITY,
            save_error: None,
            closing: false,
            restore_max: lib_settings.window.filter(|w| w.maximized).map(|_| RestoreMax::default()),
            was_maximized: false,
            frozen: false,
            marker: data::install_marker(),
            copy_running: std::sync::Arc::default(),
            last_copy: Instant::now(),
            last_copy_revision: 0,
            copy_error_shown: false,
        };
        i18n::set_language(app.lib.settings.language);
        app.restore_prefs();
        app.restore_screen();
        for w in std::mem::take(&mut app.lib.warnings) {
            app.say_error(&w, &cc.egui_ctx);
        }
        app.check_first_run();
        app.start_copies(false);
        app
    }

    /// Puts every screen back to its starting state, for after the data was replaced.
    fn reset_state(&mut self) {
        self.study = None;
        self.round = None;
        self.dialog = None;
        self.toast = None;
        self.media = content::MediaCache::new(self.lib.media_dir());
        self.browse = browse::State::default();
        self.notes = notes::State::default();
        self.create = create::State::default();
        self.quiz = exam::State::from_settings(&self.lib.settings);
        self.tree = tree::State::default();
        self.home = home::State { rows_revision: u64::MAX, ..Default::default() };
        self.applied = None;
        i18n::set_language(self.lib.settings.language);
        self.restore_prefs();
        self.restore_screen();
    }

    // ----- small helpers used by every screen -----

    pub fn say(&mut self, text: &str, ctx: &egui::Context) {
        self.toast = Some(Toast {
            text: text.to_owned(),
            error: false,
            until: ctx.input(|i| i.time) + 3.5,
            undo: None,
        });
    }

    pub fn say_error(&mut self, text: &str, ctx: &egui::Context) {
        self.toast = Some(Toast {
            text: text.to_owned(),
            error: true,
            until: ctx.input(|i| i.time) + 7.0,
            undo: None,
        });
    }

    pub fn say_undo(&mut self, text: &str, undo: Undo, ctx: &egui::Context) {
        self.toast = Some(Toast {
            text: text.to_owned(),
            error: false,
            until: ctx.input(|i| i.time) + 8.0,
            undo: Some(undo),
        });
    }

    /// A horizontal row that starts on the reading side of the current language.
    pub fn row<R>(rtl: bool, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let layout = if rtl {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        // `allocate_ui_with_layout` grows to fit, unlike `with_layout`, which would
        // claim all the remaining height of a vertical parent.
        let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, layout, add).inner
    }

    /// Two groups pushed to opposite edges; `start` sits on the reading side.
    pub fn sides(rtl: bool, ui: &mut Ui, start: impl FnOnce(&mut Ui), end: impl FnOnce(&mut Ui)) {
        Self::sides_of_height(rtl, ui, None, start, end);
    }

    /// Like `sides`, in a row of the given height (for groups taller than a button).
    pub fn sides_of_height(rtl: bool, ui: &mut Ui, height: Option<f32>, start: impl FnOnce(&mut Ui), end: impl FnOnce(&mut Ui)) {
        let mut sides = egui::containers::Sides::new().truncate();
        if let Some(height) = height {
            sides = sides.height(height);
        }
        if rtl {
            // The start group sits on the right and is the one that gives way.
            sides.shrink_right().show(ui, end, start);
        } else {
            sides.shrink_left().show(ui, start, end);
        }
    }

    /// Wrap page content so that the text edge follows the language.
    /// Keeps the tree's care record in line with the cards learned: plants the seed the first
    /// time (the fruit is chosen at random then) and never lets the tree be fed ahead of the learner.
    pub fn sync_garden(&mut self) {
        let learned = self.lib.milestones.count();
        let garden = &self.lib.progress.garden;
        let entropy = if garden.planted { 0 } else { tree::new_seed() };
        if self.lib.progress.garden.sync(learned, entropy) {
            self.lib.mark_progress();
        }
    }

    pub fn flow<R>(rtl: bool, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let align = if rtl { Align::Max } else { Align::Min };
        ui.with_layout(Layout::top_down(align), add).inner
    }

    pub fn play_sound(&mut self, name: &str, ctx: &egui::Context) {
        self.play_sounds(&[name.to_owned()], ctx);
    }

    /// Play recordings one after another.
    pub fn play_sounds(&mut self, names: &[String], ctx: &egui::Context) {
        let paths: Vec<PathBuf> = names.iter().filter_map(|n| self.media.path(n)).collect();
        if paths.is_empty() {
            self.say_error(t("err.sound_missing"), ctx);
            return;
        }
        // A frame shortly after the idle limit lets the audio device go again.
        ctx.request_repaint_after(Duration::from_secs(305));
        if let Err(e) = self.audio.play_all(&paths) {
            let key = match e {
                audio::AudioError::NoDevice => "err.sound_device",
                audio::AudioError::Missing => "err.sound_missing",
                audio::AudioError::Format => "err.sound_format",
            };
            self.say_error(t(key), ctx);
        }
    }

    // ----- background work -----

    pub fn pick_import(&mut self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .add_filter("Decks (.apkg, .csv)", &["apkg", "colpkg", "csv", "tsv", "txt"])
                .add_filter("Decks (.apkg)", &["apkg", "colpkg"])
                .add_filter("CSV / TSV", &["csv", "tsv", "txt"])
                .pick_file();
            let _ = tx.send(Msg::ImportPicked(path));
            ctx.request_repaint();
        });
    }

    pub fn start_import(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(t("import.working").to_owned());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        let staging = self.lib.root().join(format!("import-{}", funki::core::model::now_ms()));
        let deck_name = path.file_stem().map_or_else(|| "Imported".to_owned(), |s| s.to_string_lossy().into_owned());
        std::thread::spawn(move || {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let result = if matches!(ext.as_str(), "csv" | "tsv" | "txt") {
                std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| interchange::parse_csv(&interchange::decode_text(&bytes), &deck_name))
                    .map(Parsed::Csv)
            } else {
                funki::anki::import::read_package(&path, &staging).map(Parsed::Anki)
            };
            let _ = tx.send(Msg::Parsed(result));
            ctx.request_repaint();
        });
    }

    pub fn pick_export(&mut self, kind: ExportKind, deck: u64, ctx: &egui::Context) {
        let Some(d) = self.lib.deck(deck) else { return };
        let stem: String = d
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' })
            .collect();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (ext, label) = match kind {
                ExportKind::Apkg => ("apkg", "Flashcard deck"),
            };
            let path = rfd::FileDialog::new()
                .add_filter(label, &[ext])
                .set_file_name(format!("{stem}.{ext}"))
                .save_file();
            let _ = tx.send(Msg::ExportPicked(kind, deck, path));
            ctx.request_repaint();
        });
    }

    fn run_export(&mut self, kind: ExportKind, deck: u64, mut path: PathBuf, ctx: &egui::Context) {
        let wanted = match kind {
            ExportKind::Apkg => "apkg",
        };
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case(wanted)) {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(format!(".{wanted}"));
            path.set_file_name(name);
        }
        // Copy what the thread needs, so the window stays responsive.
        let tree = self.lib.tree_ids(deck);
        let decks: Vec<_> = tree.iter().filter_map(|&i| self.lib.deck(i).cloned()).collect();
        let media_dir = self.lib.media_dir();
        let (tx, ctx2) = (self.tx.clone(), ctx.clone());
        self.busy = Some(t("export.working").to_owned());
        std::thread::spawn(move || {
            let result = match kind {
                ExportKind::Apkg => {
                    let refs: Vec<&_> = decks.iter().collect();
                    funki::anki::export::export_apkg(&refs, &media_dir, &path).map(|s| {
                        let mut text = tf("export.done_apkg", &[&s.cards, &s.media]);
                        if !s.missing_media.is_empty() {
                            text.push(' ');
                            text.push_str(&tf("export.missing_media", &[&s.missing_media.len()]));
                        }
                        text
                    })
                }
            };
            let _ = tx.send(Msg::Exported(result));
            ctx2.request_repaint();
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::ImportPicked(Some(path)) => self.start_import(path, ctx),
                Msg::ImportPicked(None) => {}
                Msg::Parsed(result) => {
                    self.busy = None;
                    match result {
                        Err(e) => self.dialog = Some(Dialog::Message { title: t("import.failed").to_owned(), text: e, warnings: vec![] }),
                        Ok(Parsed::Anki(package)) => {
                            let warnings = package.warnings.clone();
                            let result = interchange::apply_package(&mut self.lib, package);
                            self.finish_import(result, warnings, ctx);
                        }
                        Ok(Parsed::Csv(csv)) => {
                            let mut warnings = Vec::new();
                            if csv.skipped > 0 {
                                warnings.push(tf("import.skipped_rows", &[&csv.skipped]));
                            }
                            let summary = self.lib.merge_cards(csv.cards);
                            self.finish_import(Ok(summary), warnings, ctx);
                        }
                    }
                }
                Msg::ExportPicked(kind, deck, Some(path)) => self.run_export(kind, deck, path, ctx),
                Msg::ExportPicked(..) => {}
                Msg::Exported(result) => {
                    self.busy = None;
                    match result {
                        Ok(text) => self.say(&text, ctx),
                        Err(e) => self.say_error(&e, ctx),
                    }
                }
                Msg::BackupPicked(Some(path)) => self.run_backup(path, ctx),
                Msg::RestorePicked(Some(path), first_run) => self.prepare_restore(path, first_run, ctx),
                Msg::FolderPicked(Some(path)) => self.folder_picked(path, ctx),
                Msg::BackupPicked(None) | Msg::RestorePicked(None, _) | Msg::FolderPicked(None) => {}
                Msg::Restored(result) => self.finish_restore(result, ctx),
                Msg::Erased(result) => self.finish_erase(result, ctx),
                Msg::AutoCopy(result) => {
                    if let Err(e) = result
                        && !self.copy_error_shown
                    {
                        self.copy_error_shown = true;
                        let text = tf("data.copy_failed", &[&e]);
                        self.say_error(&text, ctx);
                    }
                }
                Msg::MediaPicked { sound, front, path: Some(path) } => self.attach_media(sound, front, &path, ctx),
                Msg::MediaPicked { .. } => {}
            }
        }
    }

    fn finish_import(
        &mut self,
        result: Result<funki::core::library::MergeSummary, String>,
        warnings: Vec<String>,
        ctx: &egui::Context,
    ) {
        self.media.clear();
        match result {
            Err(e) => self.say_error(&e, ctx),
            Ok(summary) => {
                self.save_now();
                self.home.rows_revision = u64::MAX;
                let text = tf(
                    "import.summary",
                    &[&summary.added, &summary.updated, &(summary.unchanged + summary.kept)],
                );
                self.dialog = Some(Dialog::Message { title: t("import.done").to_owned(), text, warnings });
            }
        }
    }

    fn attach_media(&mut self, sound: bool, front: bool, path: &std::path::Path, ctx: &egui::Context) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stored = std::fs::metadata(path)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > funki::core::media::MAX_MEDIA_BYTES {
                    Err(t("err.file_too_big").to_owned())
                } else {
                    std::fs::read(path).map_err(|e| e.to_string())
                }
            })
            .and_then(|bytes| funki::core::media::store(&self.lib.media_dir(), &name, &bytes).map_err(|e| e.to_string()));
        match stored {
            Ok(stored) => {
                if let Some(Dialog::EditCard(editor)) = &mut self.dialog {
                    let side = if front { &mut editor.front } else { &mut editor.back };
                    side.attach(funki::core::html::Attachment { name: stored, sound });
                }
                self.media.clear();
            }
            Err(e) => self.say_error(&e, ctx),
        }
    }

    // ----- persistence -----

    pub fn save_now(&mut self) {
        if self.frozen {
            return;
        }
        // On the way out everything is written, including what is normally held back for a while.
        let result = if self.closing { self.lib.flush_now() } else { self.lib.flush() };
        match result {
            Ok(()) => self.save_error = None,
            Err(e) => self.save_error = Some(e.to_string()),
        }
        self.last_flush = Instant::now();
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        if self.lib.is_dirty() {
            // Writing is done on this thread and ends in a disk sync, which can take tens of
            // milliseconds (more with a virus scanner). While a watering, feeding or picking
            // animation plays, the write waits until it ends so the picture does not stutter;
            // care itself is saved within a couple of seconds, so a crash or a power cut loses
            // nothing that matters.
            let calm = if self.tree.act.is_some() { Duration::from_secs(8) } else { Duration::from_millis(1500) };
            if self.last_flush.elapsed() > calm {
                self.save_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(1600));
            }
        }
    }

    // ----- frame -----

    /// How the window hands frames to the screen.
    ///
    /// Normally two frames may be in flight and the screen's refresh paces the drawing. While the
    /// window is being resized, one frame at most is queued and frames are shown without waiting
    /// for the refresh (see below), then the normal setting returns.
    fn choose_frame_queue(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        use eframe::egui_wgpu::SurfaceConfig;
        let now = ctx.input(|i| i.time);
        let size = ctx.input(|i| i.viewport().inner_rect.map_or(egui::Vec2::ZERO, |r| r.size()));
        if size != self.window_size {
            // The first size seen is the window opening, not a resize.
            if self.window_size != egui::Vec2::ZERO {
                self.resized_at = now;
            }
            self.window_size = size;
        }
        let since_resize = now - self.resized_at;
        let resizing = since_resize < RESIZE_SETTLE;
        let config = if resizing {
            // While an edge is being dragged, every new size is drawn at once and shown at once.
            // With vsync on, each of those frames waits for the screen's refresh before it is
            // shown, and the window border (drawn by the system) runs ahead of the content: the
            // exposed strip stays black until the frame arrives. Not waiting keeps that gap short.
            SurfaceConfig { present_mode: eframe::wgpu::PresentMode::AutoNoVsync, desired_maximum_frame_latency: Some(1) }
        } else {
            // Two frames in flight: the processor prepares the next frame while the last is being
            // drawn, so one slow frame does not stall the next (which is what shows as a stutter
            // while scrolling). egui recommends this when smoothness matters more than the last
            // few milliseconds of latency.
            SurfaceConfig::HIGH_THROUGHPUT
        };
        frame.set_wgpu_surface_config(config);
        if resizing {
            // Come back once the resize has settled, even if nothing else wakes the window, so the
            // normal (vsynced) settings return.
            ctx.request_repaint_after(Duration::from_secs_f64(RESIZE_SETTLE - since_resize + 0.05));
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let s = &self.lib.settings;
        let dark = match s.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => ctx.input(|i| i.raw.system_theme).is_some_and(|t| t == egui::Theme::Dark),
        };
        let accent = s.accent_for(dark);
        let key = (s.theme, accent, dark, (s.zoom * 100.0) as u32, s.language);
        if self.applied != Some(key) {
            self.pal = theme::palette(accent, dark);
            // The window's own title bar and borders follow the chosen theme, not just Windows' setting.
            // (Set before the visuals: they are stored for the theme that is active.)
            ctx.set_theme(match s.theme {
                ThemeChoice::Dark => egui::ThemePreference::Dark,
                ThemeChoice::Light => egui::ThemePreference::Light,
                ThemeChoice::System => egui::ThemePreference::System,
            });
            theme::apply(ctx, &self.pal, s.zoom);
            i18n::set_language(s.language);
            self.applied = Some(key);
        }
    }

    fn nav_items() -> [(Screen, &'static str, &'static str); 6] {
        [
            (Screen::Decks, icons::LAYERS, "nav.learn"),
            (Screen::Notes, icons::NOTEBOOK_PEN, "nav.create"),
            (Screen::Retention, icons::BRAIN, "nav.retention"),
            (Screen::Stats, icons::CHART_COLUMN, "nav.stats"),
            (Screen::Tree, icons::SPROUT, "nav.tree"),
            (Screen::Settings, icons::SETTINGS, "nav.settings"),
        ]
    }

    fn is_current(&self, target: Screen) -> bool {
        match (self.screen, target) {
            (Screen::Deck(_), Screen::Decks) => true,
            (a, b) => a == b,
        }
    }

    /// The side bar. Every item keeps its icon in the same column whether the bar is open or
    /// closed, so opening or closing only slides the names in and out. `width` is the current
    /// (animated) width of the panel.
    fn sidebar(&mut self, ui: &mut Ui, width: f32) {
        // Scrollable, so that however short the window or large the zoom, every tab can be
        // reached and the credit never lies on top of them.
        let view_h = ui.available_height();
        egui::ScrollArea::vertical().id_salt("side-scroll").auto_shrink([false, false]).show(ui, |ui| self.sidebar_body(ui, width, view_h));
    }

    fn sidebar_body(&mut self, ui: &mut Ui, width: f32, view_h: f32) {
        let pal = self.pal;
        let rtl = self.rtl;
        let open = self.lib.settings.ui.sidebar_open;
        // 0 when closed, 1 when open: names fade in over the last part of the opening.
        let reveal = ((width - SIDEBAR_CLOSED) / (SIDEBAR_OPEN - SIDEBAR_CLOSED)).clamp(0.0, 1.0);
        let label_alpha = ((reveal - 0.45) / 0.55).clamp(0.0, 1.0);
        let item = |ui: &mut Ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), egui::Sense::click());
            let icon_x = if rtl { rect.right() - 22.0 } else { rect.left() + 22.0 };
            let text_x = if rtl { rect.right() - 48.0 } else { rect.left() + 48.0 };
            (rect, response, icon_x, text_x)
        };
        ui.add_space(6.0);

        // Header: the toggle sits in the icon column, the name of the app follows it.
        let (rect, toggle, icon_x, text_x) = item(ui);
        let hover = if toggle.hovered() { pal.raised } else { Color32::TRANSPARENT };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 12, hover);
        let glyph = if open { icons::PANEL_LEFT_CLOSE } else { icons::PANEL_LEFT_OPEN };
        painter.text(egui::pos2(icon_x, rect.center().y), egui::Align2::CENTER_CENTER, glyph, egui::FontId::new(19.0, theme::icons()), pal.text);
        if label_alpha > 0.0 {
            let align = if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER };
            painter.text(egui::pos2(text_x, rect.center().y), align, "Funki", egui::FontId::new(22.0, theme::bold()), pal.text.gamma_multiply(label_alpha));
        }
        let tip = if open { t("side.collapse") } else { t("side.expand") };
        toggle.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
        if toggle.on_hover_text(tip).clicked() {
            self.lib.settings.ui.sidebar_open = !open;
            self.lib.mark_settings();
        }
        // Room below the toggle, with a thin line, so it does not read as one more tab.
        ui.add_space(10.0);
        let line_y = ui.cursor().top();
        let (left, right) = (ui.max_rect().left() + 14.0, ui.max_rect().right() - 14.0);
        ui.painter().hline(left..=right, line_y, egui::Stroke::new(1.0, pal.border));
        ui.add_space(14.0);

        for (target, glyph, key) in Self::nav_items() {
            let selected = self.is_current(target);
            let (fg, fill) = if selected { (pal.accent_text, pal.accent_soft) } else { (pal.text, Color32::TRANSPARENT) };
            let (rect, response, icon_x, text_x) = item(ui);
            let fill = if response.hovered() && !selected { pal.raised } else { fill };
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 12, fill);
            painter.text(egui::pos2(icon_x, rect.center().y), egui::Align2::CENTER_CENTER, glyph, egui::FontId::new(19.0, theme::icons()), fg);
            if label_alpha > 0.0 {
                // One line, ending in an ellipsis if the translated name does not fit.
                let room = (rect.width() - 48.0 - 8.0).max(10.0);
                let mut job = egui::text::LayoutJob::single_section(
                    t(key).to_owned(),
                    egui::text::TextFormat { font_id: egui::FontId::new(15.5, theme::bold()), color: fg.gamma_multiply(label_alpha), ..Default::default() },
                );
                job.wrap = egui::text::TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let x = if rtl { text_x - galley.size().x } else { text_x };
                painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t(key)));
            // Closed, the name is only available as a tip.
            let response = if open { response } else { response.on_hover_text(t(key)) };
            if response.clicked() {
                self.screen = target;
            }
        }

        // The credit at the bottom: a small card when the bar is open, a heart with a tip when
        // closed. It keeps clear of the window's left and bottom edges.
        //
        // The card is always laid out at the width it has when the bar is fully open and sits at a
        // fixed place; opening or closing only slides the bar's edge over it and fades it. Laying
        // it out at the width of the moment made its text re-wrap on every frame of the slide,
        // so the card jumped and flickered. The heart fades in where the bar's icons are.
        let margin = (width - ui.available_width()).max(0.0);
        let card_w = (SIDEBAR_OPEN - margin).max(120.0);
        let height_id = egui::Id::unique(("side-footer-height", 0));
        let known: f32 = ui.ctx().data(|d| d.get_temp(height_id)).unwrap_or(150.0);
        let compact_id = egui::Id::unique(("side-footer-compact", 0));
        let compact_known: f32 = ui.ctx().data(|d| d.get_temp(compact_id)).unwrap_or(42.0);
        // What is left under the tabs. A full card needs `known`; failing that a one-line credit
        // takes its place; and if even that does not fit the sidebar simply scrolls.
        const GAP: f32 = 12.0;
        // No extra spacing under the card, or the column would overflow by a few points and show a
        // scroll bar even though everything fits; one point of slack for rounding.
        ui.spacing_mut().item_spacing.y = 0.0;
        let used = ui.cursor().top() - ui.max_rect().top();
        let room = view_h - used - FOOTER_BOTTOM - GAP - 1.0;
        let compact = room < known;
        let footer_h = if compact { compact_known } else { known };
        ui.add_space(GAP.max(room - footer_h + GAP));
        let panel = ui.max_rect();
        let left = if rtl { panel.right() - card_w } else { panel.left() };
        let card_rect = egui::Rect::from_min_size(egui::pos2(left, ui.cursor().top()), egui::vec2(card_w, footer_h + 200.0));
        let card_layout = Layout::top_down(if rtl { Align::Max } else { Align::Min });
        let measured = ui
            .scope_builder(egui::UiBuilder::new().max_rect(card_rect).layout(card_layout), |ui| {
                if label_alpha <= 0.0 {
                    ui.set_invisible();
                } else {
                    ui.set_opacity(label_alpha);
                }
                let face = |size: f32| egui::FontId::new(size, theme::footer());
                let frame = egui::Frame::new()
                    .fill(theme::mix(pal.accent_soft, pal.surface, 0.45))
                    .stroke(egui::Stroke::new(1.0, theme::mix(pal.border, pal.accent, 0.25)))
                    .corner_radius(16)
                    .inner_margin(if compact { egui::Margin::symmetric(13, 10) } else { egui::Margin::symmetric(13, 12) })
                    .outer_margin(egui::Margin::symmetric(14, 0));
                if compact {
                    // One line: the heart and the name, the rest as a tip; a click opens the page.
                    let response = frame
                        .show(ui, |ui| {
                            let inner = ui.available_width();
                            ui.set_width(inner);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(widgets::icon_text(icons::HEART, 15.0).color(pal.accent));
                                ui.add(egui::Label::new(RichText::new(tf("side.credit", &[&"MDO"])).font(face(13.5)).color(pal.text)).truncate());
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    let tip = format!("{}. {} {}", tf("side.credit", &[&"MDO"]), t("side.support"), t("side.github"));
                    if response.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(REPO_URL));
                    }
                    return;
                }
                frame.show(ui, |ui| {
                    let inner = ui.available_width();
                    ui.set_width(inner);
                    ui.scope_builder(egui::UiBuilder::new().layout(card_layout), |ui| {
                        ui.set_width(inner);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(widgets::icon_text(icons::HEART, 15.0).color(pal.accent));
                            ui.add(egui::Label::new(RichText::new(tf("side.credit", &[&"MDO"])).font(face(13.5)).color(pal.text)).wrap());
                        });
                        ui.add(egui::Label::new(RichText::new(t("side.support")).font(face(12.5)).color(pal.muted)).wrap());
                        let link = egui::Button::new(RichText::new(t("side.github")).font(face(12.5)).color(pal.accent_text)).fill(pal.accent_soft).stroke(egui::Stroke::new(1.0, theme::mix(pal.accent, pal.accent_soft, 0.6))).corner_radius(255).min_size(egui::vec2(0.0, 24.0));
                        if ui.add(link).on_hover_text(REPO_URL).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(REPO_URL));
                        }
                    });
                });
            })
            .response
            .rect;
        // The heights of both forms are remembered, so the next frame leaves exactly that much room.
        let (slot, was) = if compact { (compact_id, compact_known) } else { (height_id, known) };
        if (measured.height() - was).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(slot, measured.height()));
            ui.ctx().request_repaint();
        }
        // Closed: a heart where the icons are, on the last row of the footer.
        let heart_alpha = ((0.45 - reveal) / 0.45).clamp(0.0, 1.0);
        if heart_alpha > 0.0 {
            let bottom = measured.top() + footer_h;
            let rect = egui::Rect::from_min_size(egui::pos2(panel.left(), bottom - 42.0), egui::vec2(ui.available_width().max(SIDEBAR_CLOSED - margin), 42.0));
            let response = ui.interact(rect, egui::Id::unique(("side-heart", 0)), if heart_alpha >= 1.0 { egui::Sense::click() } else { egui::Sense::hover() });
            let icon_x = if rtl { rect.right() - 22.0 } else { rect.left() + 22.0 };
            if response.hovered() && heart_alpha >= 1.0 {
                ui.painter().rect_filled(rect, 12, pal.raised);
            }
            ui.painter().text(egui::pos2(icon_x, rect.center().y), egui::Align2::CENTER_CENTER, icons::HEART, egui::FontId::new(18.0, theme::icons()), pal.muted.gamma_multiply(heart_alpha));
            let tip = format!("{}. {} {}", tf("side.credit", &[&"MDO"]), t("side.support"), t("side.github"));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &tip));
            if heart_alpha >= 1.0 && response.on_hover_text(&tip).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(REPO_URL));
            }
        }
        ui.add_space(FOOTER_BOTTOM);
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        ui.add_space(4.0);
        ui.columns(Self::nav_items().len(), |cols| {
            for (col, (target, glyph, key)) in cols.iter_mut().zip(Self::nav_items()) {
                let selected = self.is_current(target);
                let (fg, fill) = if selected { (pal.accent_text, pal.accent_soft) } else { (pal.muted, Color32::TRANSPARENT) };
                let (rect, response) = col.allocate_exact_size(egui::vec2(col.available_width(), 52.0), egui::Sense::click());
                // The bottom bar has little room, so these tabs go by their short names there.
                let key = match key {
                    "nav.tree" => "nav.tree_short",
                    "nav.settings" => "nav.settings_short",
                    other => other,
                };
                let fill = if response.hovered() && !selected { pal.raised } else { fill };
                col.painter().rect_filled(rect, 12, fill);
                col.painter().text(
                    rect.center_top() + egui::vec2(0.0, 6.0),
                    egui::Align2::CENTER_TOP,
                    glyph,
                    egui::FontId::new(20.0, theme::icons()),
                    fg,
                );
                // One line: the name shrinks a little before it is cut, and ends in an ellipsis only
                // if even the smallest size does not fit.
                let name = t(key).to_owned();
                let layout = |col: &Ui, size: f32, max_width: f32| {
                    let mut job = egui::text::LayoutJob::single_section(
                        name.clone(),
                        egui::text::TextFormat { font_id: egui::FontId::new(size, theme::bold()), color: fg, ..Default::default() },
                    );
                    job.wrap = egui::text::TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                    col.fonts_mut(|f| f.layout_job(job))
                };
                let first = if rect.width() < 66.0 { 10.0 } else { 11.5 };
                let room = rect.width() - 2.0;
                let size = [first, first - 1.0, first - 2.0]
                    .into_iter()
                    .find(|&size| layout(col, size, f32::INFINITY).size().x <= room)
                    .unwrap_or(first - 2.0);
                let galley = layout(col, size, room);
                let pos = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 7.0 - galley.size().y);
                col.painter().galley(pos, galley, fg);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t(key)));
                if response.clicked() {
                    self.screen = target;
                }
            }
        });
        ui.add_space(2.0);
    }

    /// Decides the layout class from the window width. Going back to the roomier layout needs a
    /// little extra width, so a width hovering at a limit while the window is dragged can't make
    /// the whole layout flip back and forth on every frame.
    pub fn measure(&mut self, width: f32) {
        const SLACK: f32 = 16.0;
        self.narrow = if self.narrow { width < 760.0 + SLACK } else { width < 760.0 };
        self.compact = if self.compact { width < 480.0 + SLACK } else { width < 480.0 };
    }

    fn shell(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let width = ui.available_width();
        self.measure(width);
        let nav_frame = Frame::new().fill(pal.surface).inner_margin(Margin::symmetric(if self.compact { 4 } else if self.narrow { 8 } else { 12 }, 10));
        if self.narrow {
            Panel::bottom("nav").frame(nav_frame).show(ui, |ui| self.tab_bar(ui));
        } else {
            let target = if self.lib.settings.ui.sidebar_open { SIDEBAR_OPEN } else { SIDEBAR_CLOSED };
            let ctx = ui.ctx().clone();
            let width = if self.lib.settings.reduce_motion { target } else { ctx.animate_value_with_time(egui::Id::unique("sidebar-width"), target, 0.18) };
            let panel = if self.rtl { Panel::right("nav") } else { Panel::left("nav") };
            panel.frame(nav_frame).resizable(false).exact_size(width).show(ui, |ui| self.sidebar(ui, width));
        }
        let margin = if self.compact { 12 } else { 24 };
        let page = Frame::new().fill(pal.bg).inner_margin(Margin { left: margin, right: margin, top: 14, bottom: 0 });
        CentralPanel::default().frame(page).show(ui, |ui| {
            if let Some(error) = self.save_error.clone() {
                Frame::new().fill(pal.repeat_soft).corner_radius(12).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(RichText::new(format!("{}  {error}", t("err.save"))).color(pal.repeat));
                });
            }
            self.shortcuts(ui);
            let started = std::time::Instant::now();
            Self::flow(self.rtl, ui, |ui| match self.screen {
                Screen::Decks => home::show(self, ui),
                Screen::Deck(id) => browse::show(self, ui, id),
                Screen::Notes => create::show(self, ui),
                Screen::Retention => exam::show(self, ui),
                Screen::Stats => statsview::show(self, ui),
                Screen::Tree => tree::show(self, ui),
                Screen::Settings => settings::show(self, ui),
            });
            let label = match self.screen {
                Screen::Decks => "flashcards",
                Screen::Deck(_) => "deck",
                Screen::Notes => "create",
                Screen::Retention => "retention",
                Screen::Stats => "statistics",
                Screen::Tree => "tree",
                Screen::Settings => "settings",
            };
            dev::note_frame_time(label, started.elapsed());
        });
    }

    /// Keys that work on every ordinary screen: Backspace goes back, Tab and Shift+Tab move
    /// between the main tabs, and Page Up/Down/Home/End scroll the page.
    fn shortcuts(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.dialog.is_some() || ctx.text_edit_focused() {
            return;
        }
        if self.nav.back {
            let moved = match self.screen {
                Screen::Deck(_) => {
                    self.screen = Screen::Decks;
                    true
                }
                Screen::Notes => self.notes.back(),
                Screen::Retention => self.quiz.back(self.round.is_some()),
                Screen::Stats | Screen::Tree | Screen::Settings => {
                    self.screen = Screen::Decks;
                    true
                }
                Screen::Decks => false,
            };
            if moved {
                ctx.request_repaint();
            }
        }
        if let Some(backwards) = self.nav.tab {
            let tabs = Self::nav_items();
            let here = tabs.iter().position(|(target, ..)| self.is_current(*target)).unwrap_or(0);
            let next = if backwards { (here + tabs.len() - 1) % tabs.len() } else { (here + 1) % tabs.len() };
            self.screen = tabs[next].0;
            ctx.request_repaint();
        }
        // Page keys scroll the first scroll area the screen opens (its main page).
        let page = (ctx.content_rect().height() * 0.85).max(120.0);
        let delta = ctx.input(|i| {
            if i.modifiers.any() {
                0.0
            } else if i.key_pressed(egui::Key::PageDown) {
                -page
            } else if i.key_pressed(egui::Key::PageUp) {
                page
            } else if i.key_pressed(egui::Key::End) {
                -1.0e6
            } else if i.key_pressed(egui::Key::Home) {
                1.0e6
            } else {
                0.0
            }
        });
        if delta != 0.0 {
            ui.scroll_with_delta(egui::vec2(0.0, delta));
        }
    }

    fn toasts(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else { return };
        let now = ctx.input(|i| i.time);
        if now > toast.until {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let pal = self.pal;
        let (text, error, has_undo) = (toast.text.clone(), toast.error, toast.undo.is_some());
        let (fg, bg) = if error { (pal.repeat, pal.repeat_soft) } else { (pal.on_accent, pal.accent) };
        let mut undo = false;
        let mut dismiss = false;
        // Over the tab bar when there is one; above the Back/Next row when a test or round fills the window.
        let focused = self.study.is_some() || (self.screen == Screen::Retention && self.quiz.focused());
        let lift = if focused { 84.0 } else if self.narrow { 76.0 } else { 24.0 };
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -lift))
            .show(ctx, |ui| {
                let margin = 16.0;
                let widest = (ctx.content_rect().width() - 32.0).clamp(200.0, 560.0) - 2.0 * margin;
                // The text takes the width it needs; the buttons sit in the same row at the end, so a
                // long message wraps without pushing them onto a line of their own.
                let buttons = 30.0 + if has_undo { 64.0 } else { 0.0 };
                let font = egui::TextStyle::Body.resolve(ui.style());
                let galley = ui.painter().layout(text.clone(), font, fg, (widest - buttons).max(60.0));
                let inner = (galley.size().x + buttons + 4.0).min(widest);
                Frame::new()
                    .fill(bg)
                    .corner_radius(14)
                    .inner_margin(Margin::symmetric(16, 10))
                    .shadow(egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: pal.shadow })
                    .show(ui, |ui| {
                        ui.set_width(inner);
                        egui::Sides::new().spacing(8.0).shrink_left().show(
                            ui,
                            |ui| {
                                ui.add(egui::Label::new(RichText::new(&text).color(fg)).wrap());
                            },
                            |ui| {
                                if ui.add(egui::Button::new(RichText::new(icons::X).font(egui::FontId::new(14.0, theme::icons())).color(fg)).frame(false)).clicked() {
                                    dismiss = true;
                                }
                                if has_undo && ui.add(egui::Button::new(RichText::new(t("act.undo")).color(fg).underline()).frame(false)).clicked() {
                                    undo = true;
                                }
                            },
                        );
                    });
            });
        if undo && let Some(Toast { undo: Some(action), .. }) = self.toast.take() {
            match action {
                Undo::Cards(cards) => self.lib.restore_cards(cards),
                Undo::Decks(decks) => self.lib.restore_decks(decks),
                Undo::Reset(backup) => self.lib.restore_reset(backup),
                Undo::Clean(backup) => self.lib.restore_clean(backup),
                Undo::Tests(tests) => self.lib.restore_tests(tests),
                Undo::Milestones(backup, garden) => {
                    self.lib.milestones.restore(backup);
                    self.lib.progress.garden = *garden;
                    self.lib.mark_progress();
                }
            }
            self.home.rows_revision = u64::MAX;
        } else if dismiss {
            self.toast = None;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        crate::frame_painted();
        dev::note_interval();
        let ctx = ui.ctx().clone();
        // Keys that mean "go back" or "next" everywhere, unless someone is typing.
        let typing = ctx.text_edit_focused();
        self.nav = Nav {
            back: !typing && self.dialog.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Backspace) && !i.modifiers.any()),
            tab: self.tab_event.take().filter(|_| !typing),
        };
        self.apply_theme(&ctx);
        self.receive(&ctx);
        self.media.poll(&ctx);
        self.audio.release_if_idle();
        if self.audio.is_open() {
            // One more frame after the idle limit, so the device is let go even if nothing else happens.
            ctx.request_repaint_after(Duration::from_secs(305));
        }
        if self.media.fonts.scan_library(&ctx, &self.lib) {
            ctx.request_repaint();
        }

        if ctx.input(|i| i.viewport().close_requested()) && self.frozen {
            // Data is being replaced on disk; closing now could leave it half done.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            self.closing = true;
            study::leave(self, &ctx);
            self.save_now();
        }

        // Files dropped onto the window (not delivered by every Linux compositor).
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        // Ignored while a dialog is open or a session is running, so nothing is replaced under the user.
        if self.dialog.is_none() && self.study.is_none() && let Some(path) = dropped.into_iter().next() {
            self.start_import(path, &ctx);
        }

        dev::frame(self, &ctx);
        if self.study.is_some() {
            study::show(self, ui);
        } else if self.screen == Screen::Retention && self.quiz.focused() {
            exam::show_focused(self, ui);
        } else {
            self.shell(ui);
        }
        dialogs::show(self, &ctx);
        self.toasts(&ctx);
        self.remember(&ctx);
        self.autosave(&ctx);
        self.tick_copies();
        self.choose_frame_queue(&ctx, frame);
    }

    /// Takes Tab away from egui's widget-to-widget focus movement when no text is being edited and
    /// no dialog is open, so the app can use it as a shortcut (flip, next question, next tab).
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        dev::scroll_input(raw_input);
        if self.dialog.is_some() || ctx.text_edit_focused() {
            return;
        }
        let mut seen = None;
        raw_input.events.retain(|event| match event {
            egui::Event::Key { key: egui::Key::Tab, pressed, modifiers, .. } if !modifiers.command && !modifiers.alt => {
                if *pressed {
                    seen = Some(modifiers.shift);
                }
                false
            }
            _ => true,
        });
        if seen.is_some() {
            self.tab_event = seen;
        }
    }

    /// Paint the window background in the theme colour, so no frame is ever black.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.pal.bg.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.closing = true;
        self.save_now();
    }
}
