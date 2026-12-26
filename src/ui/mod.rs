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
    pub fn frame(_app: &mut App, _ctx: &eframe::egui::Context) {}
}
pub mod fonts;
pub mod i18n;
pub mod icons;
pub mod theme;
pub mod widgets;

mod browse;
mod create;
mod daily;
mod dialogs;
mod exam;
mod face;
mod home;
mod data;
mod milestones;
mod tree;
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
use funki::core::stats;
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
    Tests,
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
    Milestones(funki::core::milestones::Backup),
}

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
    pub tree: tree::State,
    pub home: home::State,
    pub logo: egui::TextureHandle,
    pub narrow: bool,
    pub compact: bool,
    pub rtl: bool,
    applied: Option<(ThemeChoice, funki::core::model::Accent, bool, u32, Language)>,
    last_flush: Instant,
    pub save_error: Option<String>,
    closing: bool,
    /// Set while data on disk is being swapped; the library in memory must not write meanwhile.
    pub frozen: bool,
    /// What the installer left to say which installation this is (see `data::install_marker`).
    pub marker: Option<String>,
    pub copy_running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub last_copy: Instant,
    pub last_copy_revision: u64,
    copy_error_shown: bool,
}

impl App {
    /// Remembers the window size, position and state, and the screen in use.
    /// Plays a sound effect if the learner has them switched on. With effects off this never
    /// touches the sound device.
    pub fn effect(&mut self, sfx: funki::core::sfx::Sfx) {
        if self.lib.settings.sound_effects {
            let volume = f32::from(self.lib.settings.sound_volume.min(100)) / 100.0;
            self.audio.play_effect(sfx, volume);
        }
    }

    fn remember(&mut self, ctx: &egui::Context) {
        use funki::core::model::WindowState;
        let (inner, outer, maximized, minimized, fullscreen) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false), v.fullscreen.unwrap_or(false))
        });
        if !minimized && !fullscreen && let Some(inner) = inner {
            let mut state = self.lib.settings.window.unwrap_or_default();
            if maximized {
                // Keep the normal size to come back to when un-maximising.
                state.maximized = true;
            } else {
                state = WindowState {
                    x: outer.map(|r| r.min.x),
                    y: outer.map(|r| r.min.y),
                    width: inner.width().round(),
                    height: inner.height().round(),
                    maximized: false,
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
            Screen::Tests => ("tests", None),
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
            "tests" => Screen::Tests,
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
        let logo = {
            let image = image::load_from_memory(include_bytes!("../../assets/icons/128.png"))
                .map(|i| i.to_rgba8())
                .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
            let size = [image.width() as usize, image.height() as usize];
            cc.egui_ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        };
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
            tree: tree::State::default(),
            home: home::State { rows_revision: u64::MAX, ..Default::default() },
            logo,
            narrow: false,
            compact: false,
            rtl: false,
            applied: None,
            last_flush: Instant::now(),
            save_error: None,
            closing: false,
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
        let sides = egui::containers::Sides::new().truncate();
        if rtl {
            // The start group sits on the right and is the one that gives way.
            sides.shrink_right().show(ui, end, start);
        } else {
            sides.shrink_left().show(ui, start, end);
        }
    }

    /// Wrap page content so that the text edge follows the language.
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
                .add_filter("Anki / CSV", &["apkg", "colpkg", "csv", "tsv", "txt"])
                .add_filter("Anki", &["apkg", "colpkg"])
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
                ExportKind::Apkg => ("apkg", "Anki deck"),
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
            if self.last_flush.elapsed() > Duration::from_millis(1500) {
                self.save_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(1600));
            }
        }
    }

    // ----- frame -----

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let s = &self.lib.settings;
        let dark = match s.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => ctx.input(|i| i.raw.system_theme).is_some_and(|t| t == egui::Theme::Dark),
        };
        let key = (s.theme, s.accent, dark, (s.zoom * 100.0) as u32, s.language);
        if self.applied != Some(key) {
            self.pal = theme::palette(s.accent, dark);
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
            (Screen::Decks, icons::LAYERS, "nav.cards"),
            (Screen::Notes, icons::NOTEBOOK_PEN, "nav.create"),
            (Screen::Tests, icons::LIST_CHECKS, "nav.tests"),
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

    fn sidebar(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        ui.add_space(6.0);
        Self::row(self.rtl, ui, |ui| {
            ui.add(egui::Image::new((self.logo.id(), egui::vec2(36.0, 36.0))));
            ui.label(widgets::bold_text("Funki", 22.0));
        });
        ui.add_space(14.0);
        for (target, glyph, key) in Self::nav_items() {
            let selected = self.is_current(target);
            let (fg, fill) = if selected { (pal.accent_text, pal.accent_soft) } else { (pal.text, Color32::TRANSPARENT) };
            let response = ui.add(
                egui::Button::new(widgets::icon_label(glyph, t(key), 15.5, fg))
                    .fill(fill)
                    .stroke(egui::Stroke::NONE)
                    .min_size(egui::vec2(ui.available_width(), 42.0))
                    .corner_radius(12),
            );
            if response.clicked() {
                self.screen = target;
            }
        }
        let rest = egui::vec2(ui.available_width(), (ui.ctx().content_rect().bottom() - ui.cursor().top() - 10.0).max(60.0));
        ui.allocate_ui_with_layout(rest, Layout::bottom_up(if self.rtl { Align::Max } else { Align::Min }), |ui| {
            ui.add_space(8.0);
            let (streak, _) = stats::streaks(&self.lib.progress.activity, stats::today());
            // Bottom-up: the first widget added sits lowest.
            widgets::chip_with_icon(ui, icons::GEM, &tf("side.gems", &[&self.lib.total_gems()]), pal.accent_text, pal.accent_soft);
            widgets::chip_with_icon(ui, icons::FLAME, &tf("side.streak", &[&streak]), pal.repeat, pal.repeat_soft);
        });
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        ui.add_space(4.0);
        ui.columns(Self::nav_items().len(), |cols| {
            for (col, (target, glyph, key)) in cols.iter_mut().zip(Self::nav_items()) {
                let selected = self.is_current(target);
                let (fg, fill) = if selected { (pal.accent_text, pal.accent_soft) } else { (pal.muted, Color32::TRANSPARENT) };
                let (rect, response) = col.allocate_exact_size(egui::vec2(col.available_width(), 52.0), egui::Sense::click());
                // The bottom bar has little room, so the tree tab goes by its short name there.
                let key = if key == "nav.tree" { "nav.tree_short" } else { key };
                let fill = if response.hovered() && !selected { pal.raised } else { fill };
                col.painter().rect_filled(rect, 12, fill);
                col.painter().text(
                    rect.center_top() + egui::vec2(0.0, 6.0),
                    egui::Align2::CENTER_TOP,
                    glyph,
                    egui::FontId::new(20.0, theme::icons()),
                    fg,
                );
                // One line, ending in an ellipsis if the translated name is too long.
                let mut job = egui::text::LayoutJob::single_section(
                    t(key).to_owned(),
                    egui::text::TextFormat { font_id: egui::FontId::new(if rect.width() < 66.0 { 10.0 } else { 11.5 }, theme::bold()), color: fg, ..Default::default() },
                );
                job.wrap = egui::text::TextWrapping { max_width: rect.width() - 2.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                let galley = col.fonts_mut(|f| f.layout_job(job));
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
        let nav_frame = Frame::new().fill(pal.surface).inner_margin(Margin::symmetric(if self.compact { 4 } else if self.narrow { 8 } else { 14 }, 10));
        if self.narrow {
            Panel::bottom("nav").frame(nav_frame).show(ui, |ui| self.tab_bar(ui));
        } else {
            let panel = if self.rtl { Panel::right("nav") } else { Panel::left("nav") };
            panel.frame(nav_frame).resizable(false).exact_size(232.0).show(ui, |ui| self.sidebar(ui));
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
                Screen::Tests => exam::show(self, ui),
                Screen::Stats => statsview::show(self, ui),
                Screen::Tree => tree::show(self, ui),
                Screen::Settings => settings::show(self, ui),
            });
            let label = match self.screen {
                Screen::Decks => "flashcards",
                Screen::Deck(_) => "deck",
                Screen::Notes => "create",
                Screen::Tests => "tests",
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
                Screen::Tests => self.quiz.back(self.round.is_some()),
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
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, if self.narrow { -76.0 } else { -24.0 }))
            .show(ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 32.0).clamp(200.0, 560.0));
                Frame::new()
                    .fill(bg)
                    .corner_radius(14)
                    .inner_margin(Margin::symmetric(16, 10))
                    .shadow(egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: pal.shadow })
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&text).color(fg));
                            if has_undo && ui.add(egui::Button::new(RichText::new(t("act.undo")).color(fg).underline()).frame(false)).clicked() {
                                undo = true;
                            }
                            if ui.add(egui::Button::new(RichText::new(icons::X).font(egui::FontId::new(14.0, theme::icons())).color(fg)).frame(false)).clicked() {
                                dismiss = true;
                            }
                        });
                    });
            });
        if undo && let Some(Toast { undo: Some(action), .. }) = self.toast.take() {
            match action {
                Undo::Cards(cards) => self.lib.restore_cards(cards),
                Undo::Decks(decks) => self.lib.restore_decks(decks),
                Undo::Reset(backup) => self.lib.restore_reset(backup),
                Undo::Clean(backup) => self.lib.restore_clean(backup),
                Undo::Tests(tests) => self.lib.restore_tests(tests),
                Undo::Milestones(backup) => self.lib.milestones.restore(backup),
            }
            self.home.rows_revision = u64::MAX;
        } else if dismiss {
            self.toast = None;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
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
        } else if self.screen == Screen::Tests && self.quiz.focused() {
            exam::show_focused(self, ui);
        } else {
            self.shell(ui);
        }
        dialogs::show(self, &ctx);
        self.toasts(&ctx);
        self.remember(&ctx);
        self.autosave(&ctx);
        self.tick_copies();
    }

    /// Takes Tab away from egui's widget-to-widget focus movement when no text is being edited and
    /// no dialog is open, so the app can use it as a shortcut (flip, next question, next tab).
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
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
