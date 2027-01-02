// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Backups, restoring, erasing, the daily copies and the first-run choice.
//!
//! The work itself is `funki::core::backup`. This file wires it to the window: file pickers,
//! background threads (so the window never freezes), and the dialogs that ask first.

use super::dialogs::{Dialog, buttons, modal};
use super::i18n::{t, tf};
use super::widgets::{self, bold_text};
use super::{App, Msg, icons};
use eframe::egui::{self, RichText};
use funki::core::backup::{self, Summary};
use funki::core::library::Library;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// How often a changed library is copied to the learner's backup folder.
const COPY_EVERY: Duration = Duration::from_secs(30 * 60);

fn today_label() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// The code the installer left next to the program. It changes with every fresh installation, which
/// is how Funki notices "this is a new install, and there is old data here". Portable copies and
/// builds from source have no such file, and then Funki never asks.
pub fn install_marker() -> Option<String> {
    #[cfg(feature = "dev")]
    if let Ok(v) = std::env::var("FUNKI_DEV_MARKER") {
        return Some(v);
    }
    let path = if cfg!(windows) {
        std::env::current_exe().ok()?.parent()?.join("install.id")
    } else {
        PathBuf::from("/usr/share/funki/install.id")
    };
    let text = std::fs::read_to_string(path).ok()?;
    let id = text.trim();
    (id.len() >= 8 && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| id.to_owned())
}

impl App {
    fn has_user_data(&self) -> bool {
        !self.lib.decks.is_empty() || !self.lib.notes.is_empty() || !self.lib.tests.is_empty() || self.lib.milestones.count() > 0 || !self.lib.progress.activity.is_empty()
    }

    /// Asks what to do with old data after a fresh installation.
    pub fn check_first_run(&mut self) {
        let Some(marker) = self.marker.clone() else { return };
        if self.lib.settings.install_id == marker {
            return;
        }
        if self.has_user_data() {
            self.dialog = Some(Dialog::FirstRun);
        } else {
            self.accept_install();
        }
    }

    /// Remembers that this installation has looked at the data.
    fn accept_install(&mut self) {
        if let Some(marker) = self.marker.clone() {
            self.lib.settings.install_id = marker;
            self.lib.mark_settings();
            self.save_now();
        }
    }

    // ----- picking files -----

    pub fn begin_backup(&mut self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .add_filter("Funki backup", &[backup::EXTENSION])
                .set_file_name(format!("Funki-backup-{}.{}", today_label(), backup::EXTENSION))
                .save_file();
            let _ = tx.send(Msg::BackupPicked(path));
            ctx.request_repaint();
        });
    }

    pub fn run_backup(&mut self, mut path: PathBuf, ctx: &egui::Context) {
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case(backup::EXTENSION)) {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(format!(".{}", backup::EXTENSION));
            path.set_file_name(name);
        }
        if let Err(e) = self.lib.flush_now() {
            self.say_error(&e.to_string(), ctx);
            return;
        }
        self.busy = Some(t("data.backing_up").to_owned());
        let (tx, ctx, root) = (self.tx.clone(), ctx.clone(), self.lib.root().to_owned());
        std::thread::spawn(move || {
            let result = backup::export(&root, &path, true).map(|_| t("data.backup_done").to_owned());
            let _ = tx.send(Msg::Exported(result));
            ctx.request_repaint();
        });
    }

    pub fn begin_restore(&mut self, first_run: bool, start_in: Option<PathBuf>, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().add_filter("Funki backup", &[backup::EXTENSION]);
            if let Some(dir) = start_in {
                dialog = dialog.set_directory(dir);
            }
            let _ = tx.send(Msg::RestorePicked(dialog.pick_file(), first_run));
            ctx.request_repaint();
        });
    }

    pub fn begin_folder(&mut self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::FolderPicked(rfd::FileDialog::new().pick_folder()));
            ctx.request_repaint();
        });
    }

    pub fn folder_picked(&mut self, folder: PathBuf, ctx: &egui::Context) {
        if folder.canonicalize().is_ok_and(|f| self.lib.root().canonicalize().is_ok_and(|r| f.starts_with(r))) {
            self.say_error(&t("data.copy_failed").replace("{}", "Funki's own data folder"), ctx);
            return;
        }
        self.lib.settings.backup_dir = folder.to_string_lossy().into_owned();
        self.lib.mark_settings();
        self.save_now();
        self.start_copies(true);
    }

    pub fn stop_folder(&mut self) {
        self.lib.settings.backup_dir.clear();
        self.lib.mark_settings();
        self.save_now();
    }

    /// Looks at a backup file and asks before replacing anything.
    pub fn prepare_restore(&mut self, path: PathBuf, first_run: bool, ctx: &egui::Context) {
        match backup::describe(&path) {
            Ok(summary) => self.dialog = Some(Dialog::ConfirmRestore { path, summary, first_run }),
            Err(e) => {
                self.say_error(&e, ctx);
                if first_run {
                    self.dialog = Some(Dialog::FirstRun);
                }
            }
        }
    }

    // ----- doing it -----

    pub fn run_restore(&mut self, path: PathBuf, ctx: &egui::Context) {
        if let Err(e) = self.lib.flush_now() {
            self.say_error(&e.to_string(), ctx);
            return;
        }
        self.audio.stop();
        // From here until the new data is loaded, the old library must not write anything.
        self.frozen = true;
        self.busy = Some(t("data.restoring").to_owned());
        let (tx, ctx, root) = (self.tx.clone(), ctx.clone(), self.lib.root().to_owned());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Restored(backup::restore(&root, &path)));
            ctx.request_repaint();
        });
    }

    pub fn run_erase(&mut self, ctx: &egui::Context) {
        self.audio.stop();
        self.frozen = true;
        self.busy = Some(t("data.erasing").to_owned());
        let (tx, ctx, root) = (self.tx.clone(), ctx.clone(), self.lib.root().to_owned());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Erased(backup::erase_all(&root).map_err(|e| e.to_string())));
            ctx.request_repaint();
        });
    }

    pub fn finish_restore(&mut self, result: Result<Summary, String>, ctx: &egui::Context) {
        self.frozen = false;
        self.busy = None;
        match result {
            Ok(_) => {
                self.reload(true, ctx);
                self.say(t("data.restored"), ctx);
            }
            Err(e) => self.dialog = Some(Dialog::Message { title: t("data.restore_title").to_owned(), text: e, warnings: vec![] }),
        }
    }

    pub fn finish_erase(&mut self, result: Result<(), String>, ctx: &egui::Context) {
        self.frozen = false;
        self.busy = None;
        // Whatever was removed, the library in memory is out of date: load what is on disk now.
        self.reload(false, ctx);
        match result {
            Ok(()) => self.say(t("data.erased"), ctx),
            Err(e) => self.dialog = Some(Dialog::Message { title: t("data.erase_title").to_owned(), text: e, warnings: vec![] }),
        }
    }

    /// Throws away everything held in memory and opens what is on disk, as after a restart.
    fn reload(&mut self, keep_backup_folder: bool, ctx: &egui::Context) {
        let root = self.lib.root().to_owned();
        let (install_id, folder) = (self.lib.settings.install_id.clone(), self.lib.settings.backup_dir.clone());
        match Library::open(&root) {
            Ok(mut lib) => {
                lib.settings.install_id = install_id;
                if keep_backup_folder {
                    lib.settings.backup_dir = folder;
                }
                lib.mark_settings();
                self.lib = lib;
                self.reset_state();
                for w in std::mem::take(&mut self.lib.warnings) {
                    self.say_error(&w, ctx);
                }
                self.save_now();
            }
            Err(e) => {
                self.dialog = Some(Dialog::Message { title: t("data.restore_title").to_owned(), text: e.to_string(), warnings: vec![] });
            }
        }
    }

    // ----- daily copies -----

    /// Makes the daily copy inside the data folder and, if chosen, the full copy in the backup folder.
    /// Runs on its own thread and reads the saved files, so the window is never held up.
    pub fn start_copies(&mut self, force: bool) {
        let folder = self.lib.settings.backup_dir.clone();
        if self.copy_running.swap(true, Ordering::SeqCst) {
            return;
        }
        if force || !folder.is_empty() {
            let _ = self.lib.flush_now();
        }
        self.last_copy = Instant::now();
        self.last_copy_revision = self.lib.revision;
        let (flag, tx, root) = (self.copy_running.clone(), self.tx.clone(), self.lib.root().to_owned());
        std::thread::spawn(move || {
            let day = today_label();
            backup::prune_safety_copy(&root);
            let mut result = backup::daily_snapshot(&root, &day).map(|_| ());
            if result.is_ok() && !folder.is_empty() {
                result = backup::folder_copy(&root, Path::new(&folder), &day).map(|_| ());
            }
            flag.store(false, Ordering::SeqCst);
            if let Err(e) = result {
                let _ = tx.send(Msg::AutoCopy(Err(e)));
            }
        });
    }

    /// Called every frame: copies a changed library to the backup folder every half hour.
    pub fn tick_copies(&mut self) {
        if !self.frozen && !self.lib.settings.backup_dir.is_empty() && self.last_copy.elapsed() > COPY_EVERY && self.lib.revision != self.last_copy_revision {
            self.start_copies(true);
        }
    }
}

fn date_text(ms: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms) {
        chrono::LocalResult::Single(d) => d.format("%Y-%m-%d %H:%M").to_string(),
        _ => "?".to_owned(),
    }
}

fn size_text(path: &Path) -> String {
    bytes_text(std::fs::metadata(path).map_or(0, |m| m.len()))
}

fn bytes_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 { format!("{:.1} MB", bytes as f64 / 1_048_576.0) } else { format!("{} KB", bytes.div_ceil(1024)) }
}

/// Draws one of this file's dialogs. Returns whether it stays open.
pub fn show_dialog(app: &mut App, ctx: &egui::Context, dialog: &mut Dialog) -> bool {
    let (pal, rtl) = (app.pal, app.rtl);
    match dialog {
        Dialog::FirstRun => {
            let (decks, notes) = (app.lib.decks.len(), app.lib.notes.len());
            let mut choice = None;
            modal(ctx, "first-run", 460.0, |ui| {
                ui.label(bold_text(t("first.title"), 22.0));
                ui.add(egui::Label::new(RichText::new(tf("first.body", &[&decks, &notes])).color(pal.muted)).wrap());
                ui.add_space(6.0);
                if widgets::primary(ui, &pal, icons::CHECK, t("first.keep")).clicked() {
                    choice = Some(0);
                }
                if widgets::soft(ui, &pal, icons::ARCHIVE_RESTORE, t("first.restore")).clicked() {
                    choice = Some(2);
                }
                if widgets::ghost(ui, &pal, icons::TRASH_2, t("first.fresh")).clicked() {
                    choice = Some(1);
                }
            });
            // This question has to be answered; Escape and clicking outside do not dismiss it.
            match choice {
                Some(0) => {
                    app.accept_install();
                    false
                }
                Some(1) => {
                    app.dialog = Some(Dialog::EraseAll { first_run: true });
                    false
                }
                Some(_) => {
                    app.begin_restore(true, None, ctx);
                    true
                }
                None => true,
            }
        }
        Dialog::ConfirmRestore { path, summary, first_run } => {
            let (first_run, summary, path) = (*first_run, summary.clone(), path.clone());
            let mut choice = None;
            let (_, close) = modal(ctx, "confirm-restore", 460.0, |ui| {
                ui.label(bold_text(t("data.restore_title"), 20.0));
                ui.add(egui::Label::new(RichText::new(tf("data.restore_body", &[&summary.decks, &summary.notes, &summary.tests])).color(pal.muted)).wrap());
                ui.label(RichText::new(tf("data.made", &[&date_text(summary.created_ms)])).color(pal.muted).size(13.0));
                if !summary.includes_media {
                    ui.label(RichText::new(t("data.no_media")).color(pal.muted).size(13.0));
                }
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::ARCHIVE_RESTORE, t("data.restore_go")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            match choice {
                Some(true) => {
                    if first_run {
                        app.accept_install();
                    }
                    app.run_restore(path, ctx);
                    false
                }
                Some(false) => {
                    if first_run {
                        app.dialog = Some(Dialog::FirstRun);
                    }
                    false
                }
                None if close => {
                    if first_run {
                        app.dialog = Some(Dialog::FirstRun);
                    }
                    false
                }
                None => true,
            }
        }
        Dialog::EraseAll { first_run } => {
            let first_run = *first_run;
            let mut choice = None;
            let (title, body) = if first_run { ("first.fresh_title", "first.fresh_body") } else { ("data.erase_title", "data.erase_body") };
            let (_, close) = modal(ctx, "erase-all", 460.0, |ui| {
                ui.label(bold_text(t(title), 20.0));
                ui.add(egui::Label::new(RichText::new(t(body)).color(pal.muted)).wrap());
                if widgets::soft(ui, &pal, icons::HARD_DRIVE_DOWNLOAD, t("data.erase_backup")).clicked() {
                    choice = Some(2);
                }
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("data.erase_go")).clicked() {
                        choice = Some(1);
                    }
                    if widgets::ghost(ui, &pal, "", t(if first_run { "first.back" } else { "act.cancel" })).clicked() {
                        choice = Some(0);
                    }
                });
            });
            match choice {
                Some(1) => {
                    if first_run {
                        app.accept_install();
                    }
                    app.run_erase(ctx);
                    false
                }
                Some(2) => {
                    app.begin_backup(ctx);
                    true
                }
                _ if choice == Some(0) || close => {
                    if first_run {
                        app.dialog = Some(Dialog::FirstRun);
                    }
                    false
                }
                _ => true,
            }
        }
        Dialog::Snapshots(files) => {
            let mut chosen: Option<PathBuf> = None;
            let mut other = false;
            let mut done = false;
            let (_, close) = modal(ctx, "snapshots", 460.0, |ui| {
                ui.label(bold_text(t("data.auto_title"), 20.0));
                ui.add(egui::Label::new(RichText::new(t("data.auto_body")).color(pal.muted)).wrap());
                if files.is_empty() {
                    ui.label(RichText::new(t("data.auto_none")).color(pal.muted));
                }
                for file in files.iter() {
                    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    let name = stem.strip_prefix("auto-").map_or_else(|| t("data.safety").to_owned(), str::to_owned);
                    if widgets::soft(ui, &pal, icons::HISTORY, &format!("{name}  ·  {}", size_text(file))).clicked() {
                        chosen = Some(file.clone());
                    }
                }
                ui.add_space(4.0);
                if widgets::ghost(ui, &pal, icons::FOLDER_OPEN, t("data.file")).clicked() {
                    other = true;
                }
                buttons(ui, rtl, |ui| {
                    if widgets::ghost(ui, &pal, "", t("act.close")).clicked() {
                        done = true;
                    }
                });
            });
            if let Some(path) = chosen {
                app.prepare_restore(path, false, ctx);
                return false;
            }
            if other {
                let start = Some(backup::snapshot_dir(app.lib.root()));
                app.begin_restore(false, start, ctx);
                return false;
            }
            !done && !close
        }
        Dialog::UnusedMedia(files) => {
            let bytes: u64 = files.iter().map(|f| f.1).sum();
            let mut choice = None;
            let (_, close) = modal(ctx, "unused-media", 440.0, |ui| {
                ui.label(bold_text(t("data.unused_title"), 20.0));
                ui.add(egui::Label::new(RichText::new(tf("data.unused_body", &[&files.len(), &bytes_text(bytes)])).color(pal.muted)).wrap());
                buttons(ui, rtl, |ui| {
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("data.unused_go")).clicked() {
                        choice = Some(true);
                    }
                    if widgets::ghost(ui, &pal, "", t("act.cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            if choice == Some(true) {
                let names: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
                let removed = app.lib.delete_media(&names);
                app.media.clear();
                app.say(&tf("data.unused_done", &[&removed]), ctx);
            }
            choice.is_none() && !close
        }
        _ => true,
    }
}
