//! Background jobs (file dialogs, imports, exports). The UI thread never blocks: workers send
//! `Msg` values over a channel and wake the UI with `request_repaint`.

use crate::anki_export::{export_apkg, ExportOptions};
use crate::anki_import::{import_apkg, ImportOptions};
use crate::csv_io::{export_deck_text, import_delimited, CsvImportOptions, ExportFormat};
use crate::error::{FunkiError, Result};
use crate::htmltext::safe_media_name;
use crate::model::Deck;
use crate::storage::Store;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use uuid::Uuid;

pub enum Msg {
    Status(String),
    Progress(f32),
    Imported { decks: Vec<Deck>, unsaved: Vec<Uuid>, warnings: Vec<String>, source: String, media_files: usize },
    Exported { path: PathBuf, cards: usize, warnings: Vec<String> },
    Failed(String),
    /// A worker finished (successfully, cancelled or crashed): clear the busy indicator.
    Idle,
    FontsLoaded(Vec<String>),
}

pub struct Tasks {
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
}

impl Tasks {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Tasks { tx, rx }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Apkg,
    Csv,
    AnkiText,
}

impl ExportKind {
    pub fn extension(self) -> &'static str {
        match self {
            ExportKind::Apkg => "apkg",
            ExportKind::Csv => "csv",
            ExportKind::AnkiText => "txt",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ExportKind::Apkg => "Anki package (.apkg)",
            ExportKind::Csv => "Spreadsheet (.csv)",
            ExportKind::AnkiText => "Anki text file (.txt)",
        }
    }
}

/// Sends `Idle` when dropped, so the busy indicator clears even if the worker panics.
struct IdleGuard {
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Drop for IdleGuard {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Idle);
        self.ctx.request_repaint();
    }
}

fn spawn_worker(name: &str, ctx: &egui::Context, tx: &Sender<Msg>, work: impl FnOnce() + Send + 'static) {
    let (guard_tx, guard_ctx) = (tx.clone(), ctx.clone());
    let spawned = std::thread::Builder::new().name(name.to_string()).spawn(move || {
        let _guard = IdleGuard { tx: guard_tx, ctx: guard_ctx };
        work();
    });
    if let Err(e) = spawned {
        let _ = tx.send(Msg::Failed(format!("Could not start a background task: {e}")));
        let _ = tx.send(Msg::Idle);
        ctx.request_repaint();
    }
}

/// `paths = None` opens the native file picker first.
pub fn spawn_import(store: Store, ctx: egui::Context, tx: Sender<Msg>, paths: Option<Vec<PathBuf>>, keep_progress: bool) {
    let (w_ctx, w_tx) = (ctx.clone(), tx.clone());
    spawn_worker("funki-import", &ctx, &tx, move || run_import(&store, &w_ctx, &w_tx, paths, keep_progress));
}

pub fn spawn_export(store: Store, ctx: egui::Context, tx: Sender<Msg>, deck: Deck, kind: ExportKind, include_progress: bool) {
    let (w_ctx, w_tx) = (ctx.clone(), tx.clone());
    spawn_worker("funki-export", &ctx, &tx, move || run_export(&store, &w_ctx, &w_tx, deck, kind, include_progress));
}

fn run_import(store: &Store, ctx: &egui::Context, tx: &Sender<Msg>, paths: Option<Vec<PathBuf>>, keep_progress: bool) {
    let paths = match paths {
        Some(p) => p,
        None => match rfd::FileDialog::new()
            .set_title("Import decks")
            .add_filter("Anki packages and text decks", &["apkg", "colpkg", "csv", "tsv", "txt"])
            .pick_files()
        {
            Some(p) => p,
            None => return, // cancelled
        },
    };
    let n = paths.len().max(1);
    for (i, path) in paths.iter().enumerate() {
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let _ = tx.send(Msg::Status(format!("Importing {name}…")));
        ctx.request_repaint();
        let (base, span) = (i as f32 / n as f32, 1.0 / n as f32);
        let progress = |f: f32| {
            let _ = tx.send(Msg::Progress(base + span * f));
            ctx.request_repaint();
        };

        let outcome: Result<(Vec<Deck>, Vec<String>, usize)> = match ext.as_str() {
            "apkg" | "colpkg" => import_apkg(path, &store.media_dir(), &ImportOptions { keep_scheduling: keep_progress }, &progress)
                .map(|r| (r.decks, r.warnings, r.media_files)),
            "csv" | "tsv" | "txt" => import_delimited(path, &CsvImportOptions::default()).map(|r| (vec![r.deck], r.warnings, 0)),
            other => Err(FunkiError::msg(format!("Unsupported file type \".{other}\". Use .apkg, .colpkg, .csv, .tsv or .txt."))),
        };
        match outcome {
            Ok((decks, warnings, media_files)) => {
                let mut unsaved = Vec::new();
                for d in &decks {
                    if let Err(e) = store.save_deck(d) {
                        log::error!("could not save imported deck {}: {e}", d.name);
                        unsaved.push(d.id);
                    }
                }
                let _ = tx.send(Msg::Imported { decks, unsaved, warnings, source: name, media_files });
            }
            Err(e) => {
                let _ = tx.send(Msg::Failed(format!("{name}: {e}")));
            }
        }
        ctx.request_repaint();
    }
}

fn run_export(store: &Store, ctx: &egui::Context, tx: &Sender<Msg>, deck: Deck, kind: ExportKind, include_progress: bool) {
    let ext = kind.extension();
    let stem = safe_media_name(&deck.name);
    let Some(mut path) = rfd::FileDialog::new()
        .set_title("Export deck")
        .set_file_name(format!("{stem}.{ext}"))
        .add_filter(kind.label(), &[ext])
        .save_file()
    else {
        return; // cancelled
    };
    if path.extension().is_none() {
        path.set_extension(ext);
    }
    let _ = tx.send(Msg::Status("Exporting…".to_string()));
    ctx.request_repaint();

    let result: Result<(usize, Vec<String>)> = match kind {
        ExportKind::Apkg => export_apkg(&[&deck], &store.media_dir(), &ExportOptions { include_progress }, &path)
            .map(|r| (r.cards, r.warnings)),
        ExportKind::Csv => export_deck_text(&deck, &path, ExportFormat::Csv).map(|n| (n, Vec::new())),
        ExportKind::AnkiText => export_deck_text(&deck, &path, ExportFormat::AnkiTsv).map(|n| (n, Vec::new())),
    };
    let _ = match result {
        Ok((cards, warnings)) => tx.send(Msg::Exported { path, cards, warnings }),
        Err(e) => tx.send(Msg::Failed(format!("Export failed: {e}"))),
    };
    ctx.request_repaint();
}
