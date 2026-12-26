// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Backups of the whole library (a `.funkibackup` file, which is a zip), restoring them, and
//! erasing everything.
//!
//! A backup holds the settings, progress, milestones, decks, notes and test results, and by
//! default the pictures and sounds. Restoring never trusts the file: every entry name is checked,
//! sizes are capped, the contents are unpacked beside the real data and opened as a library
//! first, and only then swapped in. If any step of the swap fails, the old data is put back.

use super::library::Library;
use super::media;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const EXTENSION: &str = "funkibackup";
const MANIFEST: &str = "manifest.json";
const FORMAT: u32 = 1;
const MAX_ENTRIES: usize = 500_000;
const MAX_JSON: u64 = 512 * 1024 * 1024;
const MAX_TOTAL: u64 = 16 * 1024 * 1024 * 1024;
const KEEP_SNAPSHOTS: usize = 7;
const KEEP_COPIES: usize = 5;
const COPY_PREFIX: &str = "Funki-backup-";
const SINGLE_FILES: [&str; 3] = ["settings.json", "progress.json", "milestones.json"];
const FOLDERS: [&str; 3] = ["decks", "notes", "tests"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Summary {
    pub app: String,
    pub format: u32,
    pub created_ms: i64,
    pub decks: usize,
    pub notes: usize,
    pub tests: usize,
    pub media: usize,
    pub includes_media: bool,
}

fn files_in(dir: &Path, json_only: bool) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let keep = if json_only { name.ends_with(".json") } else { media::sanitize_name(&name).as_deref() == Some(name.as_str()) };
            keep.then(|| (name, e.path()))
        })
        .collect();
    out.sort();
    out
}

/// Writes a backup of the data in `root` to `dest`. The data should be saved first
/// (`Library::flush_now`). `dest` only appears once the whole file is complete.
pub fn export(root: &Path, dest: &Path, with_media: bool) -> Result<Summary, String> {
    if let (Ok(r), Some(Ok(d))) = (root.canonicalize(), dest.parent().map(Path::canonicalize))
        && d.starts_with(&r)
        && !d.starts_with(r.join("snapshots"))
    {
        return Err("Choose a place outside Funki's own data folder.".to_owned());
    }
    let mut summary = Summary { app: "funki".to_owned(), format: FORMAT, created_ms: super::model::now_ms(), includes_media: with_media, ..Summary::default() };
    let mut plan: Vec<(String, PathBuf)> = Vec::new();
    for name in SINGLE_FILES {
        let path = root.join(name);
        if path.is_file() {
            plan.push((name.to_owned(), path));
        }
    }
    for folder in FOLDERS {
        let list = files_in(&root.join(folder), true);
        match folder {
            "decks" => summary.decks = list.len(),
            "notes" => summary.notes = list.len(),
            _ => summary.tests = list.len(),
        }
        plan.extend(list.into_iter().map(|(n, p)| (format!("{folder}/{n}"), p)));
    }
    if with_media {
        let list = files_in(&root.join("media"), false);
        summary.media = list.len();
        plan.extend(list.into_iter().map(|(n, p)| (format!("media/{n}"), p)));
    }

    let mut tmp_name = dest.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = dest.with_file_name(tmp_name);
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let mut zip = ZipWriter::new(File::create(&tmp)?);
        let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true);
        let stored = packed.compression_method(CompressionMethod::Stored);
        zip.start_file(MANIFEST, packed)?;
        zip.write_all(&serde_json::to_vec_pretty(&summary)?)?;
        for (name, path) in &plan {
            // Pictures and sounds are already compressed.
            zip.start_file(name.as_str(), if name.starts_with("media/") { stored } else { packed })?;
            io::copy(&mut File::open(path)?, &mut zip)?;
        }
        zip.finish()?.sync_all()?;
        fs::rename(&tmp, dest)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(summary)
}

#[derive(PartialEq, Eq)]
enum Kind {
    Manifest,
    Single,
    Record,
    Media,
}

/// Which entries a backup may contain. Anything else, and any odd name, is refused.
fn classify(name: &str) -> Option<Kind> {
    if name == MANIFEST {
        return Some(Kind::Manifest);
    }
    if SINGLE_FILES.contains(&name) {
        return Some(Kind::Single);
    }
    let (folder, file) = name.split_once('/')?;
    if file.contains('/') || file.is_empty() {
        return None;
    }
    if FOLDERS.contains(&folder) {
        let stem = file.strip_suffix(".json")?;
        return (!stem.is_empty() && stem.len() <= 20 && stem.bytes().all(|b| b.is_ascii_digit())).then_some(Kind::Record);
    }
    (folder == "media" && media::sanitize_name(file).as_deref() == Some(file)).then_some(Kind::Media)
}

fn read_limited(reader: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    reader.take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit {
        return Err(io::Error::other("an entry is too large"));
    }
    Ok(out)
}

/// Unpacks a backup into `staging` after checking it. Nothing outside `staging` is touched.
fn unpack(archive: &Path, staging: &Path) -> Result<Summary, String> {
    let bad = |e: &dyn std::fmt::Display| format!("This is not a usable Funki backup ({e}).");
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| bad(&e))?;
    if zip.len() > MAX_ENTRIES {
        return Err(bad(&"too many files"));
    }
    let manifest: Summary = {
        let entry = zip.by_name(MANIFEST).map_err(|_| bad(&"no manifest"))?;
        let bytes = read_limited(entry, 1024 * 1024).map_err(|e| bad(&e))?;
        serde_json::from_slice(&bytes).map_err(|e| bad(&e))?
    };
    if manifest.app != "funki" {
        return Err(bad(&"it is not from Funki"));
    }
    if manifest.format > FORMAT {
        return Err("This backup was made by a newer Funki. Please update the app first.".to_owned());
    }
    fs::create_dir_all(staging).map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut found = Summary { includes_media: manifest.includes_media, ..manifest.clone() };
    (found.decks, found.notes, found.tests, found.media) = (0, 0, 0, 0);
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| bad(&e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.enclosed_name().and_then(|p| p.to_str().map(|s| s.replace('\\', "/"))).ok_or_else(|| bad(&"an unsafe file name"))?;
        let kind = classify(&name).ok_or_else(|| bad(&format!("unexpected entry {name}")))?;
        if kind == Kind::Manifest {
            continue;
        }
        if !seen.insert(name.clone()) {
            return Err(bad(&"a file appears twice"));
        }
        let limit = if kind == Kind::Media { media::MAX_MEDIA_BYTES } else { MAX_JSON };
        if entry.size() > limit {
            return Err(bad(&"a file is too large"));
        }
        let target = staging.join(&name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = File::create_new(&target).map_err(|e| e.to_string())?;
        // `take` stops a file that lies about its size; the checksum is verified at the end of the read.
        let written = io::copy(&mut entry.take(limit + 1), &mut out).map_err(|e| bad(&e))?;
        if written > limit {
            return Err(bad(&"a file is too large"));
        }
        out.sync_all().map_err(|e| e.to_string())?;
        total += written;
        if total > MAX_TOTAL {
            return Err(bad(&"it is too large"));
        }
        match (kind, name.split('/').next()) {
            (Kind::Record, Some("decks")) => found.decks += 1,
            (Kind::Record, Some("notes")) => found.notes += 1,
            (Kind::Record, _) => found.tests += 1,
            (Kind::Media, _) => found.media += 1,
            _ => {}
        }
    }
    if (found.decks, found.notes, found.tests) != (manifest.decks, manifest.notes, manifest.tests) || (manifest.includes_media && found.media != manifest.media) {
        return Err(bad(&"files are missing"));
    }
    Ok(found)
}

/// Reads only the description at the front of a backup (cheap, however large the file is).
pub fn describe(archive: &Path) -> Result<Summary, String> {
    let bad = |e: &dyn std::fmt::Display| format!("This is not a usable Funki backup ({e}).");
    let mut zip = ZipArchive::new(File::open(archive).map_err(|e| e.to_string())?).map_err(|e| bad(&e))?;
    let entry = zip.by_name(MANIFEST).map_err(|_| bad(&"no manifest"))?;
    let summary: Summary = serde_json::from_slice(&read_limited(entry, 1024 * 1024).map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
    if summary.app != "funki" {
        return Err(bad(&"it is not from Funki"));
    }
    if summary.format > FORMAT {
        return Err("This backup was made by a newer Funki. Please update the app first.".to_owned());
    }
    Ok(summary)
}

/// Reads a backup's description without restoring it (used to show "12 decks, 3 notes...").
pub fn inspect(archive: &Path) -> Result<Summary, String> {
    let staging = std::env::temp_dir().join(format!("funki-inspect-{}-{}", std::process::id(), super::model::now_ms()));
    let result = unpack(archive, &staging);
    let _ = fs::remove_dir_all(&staging);
    result
}

struct Swap {
    done: Vec<(PathBuf, PathBuf)>,
}

impl Swap {
    fn mv(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)?;
        self.done.push((from.to_owned(), to.to_owned()));
        Ok(())
    }
    fn undo(&mut self) {
        while let Some((from, to)) = self.done.pop() {
            let _ = fs::rename(&to, &from);
        }
    }
}

/// Replaces the data in `root` with the contents of `archive`. The library must not be used (or
/// saved) between calling this and opening a new one. On failure the old data is left as it was.
pub fn restore(root: &Path, archive: &Path) -> Result<Summary, String> {
    let stamp = super::model::now_ms();
    let staging = root.join(format!("import-restore-{stamp}"));
    let old = root.join(format!("import-old-{stamp}"));
    let cleanup = || {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&old);
    };
    // Keep a full copy of what is being replaced, so a mistaken restore can be taken back.
    if has_content(root) {
        if let Err(e) = fs::create_dir_all(snapshot_dir(root)).map_err(|e| e.to_string()).and_then(|()| export(root, &safety_copy(root), true).map(|_| ())) {
            return Err(format!("Funki could not save a safety copy of your current data first ({e}), so nothing was changed."));
        }
    }
    let summary = match unpack(archive, &staging) {
        Ok(s) => s,
        Err(e) => {
            cleanup();
            return Err(e);
        }
    };
    // Open it as a library before touching anything real: if it does not load, it is not restored.
    match Library::open(&staging) {
        Ok(lib) if (lib.decks.len(), lib.notes.len(), lib.tests.len()) == (summary.decks, summary.notes, summary.tests) => {}
        _ => {
            cleanup();
            return Err("This backup is damaged and was not restored. Your current data is untouched.".to_owned());
        }
    }
    let mut names: Vec<String> = FOLDERS.iter().map(|s| (*s).to_owned()).collect();
    if summary.includes_media {
        names.push("media".to_owned());
    }
    for single in SINGLE_FILES {
        names.push(single.to_owned());
        names.push(format!("{single}.bak"));
    }
    let mut swap = Swap { done: Vec::new() };
    let result = (|| -> io::Result<()> {
        fs::create_dir_all(&old)?;
        for name in &names {
            let (current, kept, incoming) = (root.join(name), old.join(name), staging.join(name));
            if fs::symlink_metadata(&current).is_ok() {
                swap.mv(&current, &kept)?;
            }
            if fs::symlink_metadata(&incoming).is_ok() {
                swap.mv(&incoming, &current)?;
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            for sub in ["decks", "notes", "tests", "media"] {
                let _ = fs::create_dir_all(root.join(sub));
            }
            cleanup();
            Ok(summary)
        }
        Err(e) => {
            swap.undo();
            cleanup();
            Err(format!("Restoring failed ({e}). Your current data was put back."))
        }
    }
}

/// Deletes everything Funki stored in `root` (the lock file stays while the app runs).
pub fn erase_all(root: &Path) -> io::Result<()> {
    let mut first_error = None;
    let mut remove = |path: PathBuf| {
        let result = match fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(_) => Ok(()),
        };
        if let Err(e) = result {
            first_error.get_or_insert(e);
        }
    };
    for entry in fs::read_dir(root)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Only what Funki itself makes: the data folder may have been pointed at a shared place.
        let ours = if entry.file_type().is_ok_and(|t| t.is_dir()) {
            matches!(name.as_str(), "decks" | "notes" | "tests" | "media" | "snapshots" | "renderer") || name.starts_with("import-")
        } else {
            name != "funki.lock"
                && (name.ends_with(".json") || name.ends_with(".bak") || name.ends_with(".tmp") || name.contains(".corrupt-") || matches!(name.as_str(), "renderer.txt" | "funki.log" | "ready.flag" | ".write-test"))
        };
        if ours {
            remove(entry.path());
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

// ----- automatic copies -----

pub fn snapshot_dir(root: &Path) -> PathBuf {
    root.join("snapshots")
}

fn newest_first(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix) && n.ends_with(&format!(".{EXTENSION}"))))
        .collect();
    found.sort();
    found.reverse();
    found
}

fn has_content(root: &Path) -> bool {
    FOLDERS.iter().any(|f| !files_in(&root.join(f), true).is_empty())
}

/// Once a day, keeps a small copy of the data (without pictures and sounds) inside the data folder,
/// so a damaged file or a mistaken change can be rolled back. Returns the new file, if one was made.
pub fn daily_snapshot(root: &Path, day: &str) -> Result<Option<PathBuf>, String> {
    if !has_content(root) {
        return Ok(None);
    }
    let dir = snapshot_dir(root);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("auto-{day}.{EXTENSION}"));
    if dest.exists() {
        return Ok(None);
    }
    export(root, &dest, false)?;
    for old in newest_first(&dir, "auto-").into_iter().skip(KEEP_SNAPSHOTS) {
        let _ = fs::remove_file(old);
    }
    Ok(Some(dest))
}

/// The copy made just before the last restore (if still there), then the daily copies, newest first.
pub fn list_snapshots(root: &Path) -> Vec<PathBuf> {
    let mut list = Vec::new();
    let safety = safety_copy(root);
    if safety.is_file() {
        list.push(safety);
    }
    list.extend(newest_first(&snapshot_dir(root), "auto-"));
    list
}

pub fn safety_copy(root: &Path) -> PathBuf {
    snapshot_dir(root).join(format!("before-restore.{EXTENSION}"))
}

/// Removes the copy made before a restore once it is a week old.
pub fn prune_safety_copy(root: &Path) {
    let path = safety_copy(root);
    let old = fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > std::time::Duration::from_secs(7 * 24 * 3600));
    if old {
        let _ = fs::remove_file(path);
    }
}

/// A full copy (with pictures and sounds) in a folder the learner chose, one per day, newest few kept.
/// This is the copy that survives uninstalling the app.
pub fn folder_copy(root: &Path, folder: &Path, day: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let dest = folder.join(format!("{COPY_PREFIX}{day}.{EXTENSION}"));
    export(root, &dest, true)?;
    for old in newest_first(folder, COPY_PREFIX).into_iter().skip(KEEP_COPIES) {
        let _ = fs::remove_file(old);
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn library_with_data(root: &Path) -> Library {
        let mut lib = Library::open(root).expect("open");
        let deck = lib.create_deck("Spanish").expect("deck");
        lib.add_card(deck, "hola".into(), "hello".into(), vec![], None).expect("card");
        lib.create_note("", "Note", "body");
        fs::write(root.join("media/pic.png"), b"png-bytes").expect("media");
        lib.flush_now().expect("flush");
        lib
    }

    #[test]
    fn a_backup_restores_into_an_empty_folder() {
        let (a, b, out) = (tempfile::tempdir().expect("a"), tempfile::tempdir().expect("b"), tempfile::tempdir().expect("o"));
        drop(library_with_data(a.path()));
        let file = out.path().join("x.funkibackup");
        let made = export(a.path(), &file, true).expect("export");
        assert_eq!((made.decks, made.media), (1, 1));
        assert_eq!(inspect(&file).expect("inspect"), made);
        restore(b.path(), &file).expect("restore");
        let lib = Library::open(b.path()).expect("open restored");
        assert_eq!(lib.decks.len(), 1);
        assert_eq!(fs::read(b.path().join("media/pic.png")).expect("media"), b"png-bytes");
        assert!(fs::read_dir(b.path()).expect("dir").flatten().all(|e| !e.file_name().to_string_lossy().starts_with("import-")), "no leftovers");
    }

    #[test]
    fn restoring_replaces_what_was_there() {
        let (a, b, out) = (tempfile::tempdir().expect("a"), tempfile::tempdir().expect("b"), tempfile::tempdir().expect("o"));
        drop(library_with_data(a.path()));
        let mut other = Library::open(b.path()).expect("open");
        other.create_deck("Other").expect("deck");
        other.create_deck("Another").expect("deck");
        other.flush_now().expect("flush");
        drop(other);
        let file = out.path().join("x.funkibackup");
        export(a.path(), &file, true).expect("export");
        restore(b.path(), &file).expect("restore");
        let lib = Library::open(b.path()).expect("open");
        assert_eq!(lib.decks.len(), 1);
        assert_eq!(lib.decks[0].name, "Spanish");
        // What was replaced is kept as a full copy that can be restored again.
        let safety = safety_copy(b.path());
        assert!(safety.is_file());
        assert_eq!(describe(&safety).expect("describe").decks, 2);
    }

    fn zip_with(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).expect("file"));
        for (name, bytes) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).expect("start");
            zip.write_all(bytes).expect("write");
        }
        zip.finish().expect("finish");
    }

    #[test]
    fn hostile_archives_are_refused_and_leave_data_alone() {
        let (root, out) = (tempfile::tempdir().expect("r"), tempfile::tempdir().expect("o"));
        drop(library_with_data(root.path()));
        let manifest = br#"{"app":"funki","format":1,"decks":0,"notes":0,"tests":0,"media":0,"includes_media":false}"#;
        let cases: Vec<Vec<(&str, &[u8])>> = vec![
            vec![("manifest.json", manifest), ("../evil.json", b"{}")],
            vec![("manifest.json", manifest), ("decks/../../evil.json", b"{}")],
            vec![("manifest.json", manifest), ("/etc/passwd", b"x")],
            vec![("manifest.json", manifest), ("decks/abc.json", b"{}")],
            vec![("manifest.json", manifest), ("media/CON", b"x")],
            vec![("manifest.json", manifest), ("other/file.txt", b"x")],
            vec![("settings.json", b"{}")],
            vec![("manifest.json", br#"{"app":"someone-else","format":1}"#)],
            vec![("manifest.json", br#"{"app":"funki","format":99}"#)],
        ];
        for (i, entries) in cases.iter().enumerate() {
            let file = out.path().join(format!("{i}.funkibackup"));
            zip_with(&file, entries);
            assert!(restore(root.path(), &file).is_err(), "case {i} should be refused");
        }
        assert!(!out.path().join("evil.json").exists() && !root.path().join("evil.json").exists());
        let lib = Library::open(root.path()).expect("open");
        assert_eq!(lib.decks.len(), 1, "the current data is untouched");
        assert!(fs::read_dir(root.path()).expect("dir").flatten().all(|e| !e.file_name().to_string_lossy().starts_with("import-")));
        // Not a zip at all.
        fs::write(out.path().join("junk.funkibackup"), b"not a zip").expect("junk");
        assert!(restore(root.path(), &out.path().join("junk.funkibackup")).is_err());
    }

    #[test]
    fn a_backup_with_missing_files_is_refused() {
        let (root, out) = (tempfile::tempdir().expect("r"), tempfile::tempdir().expect("o"));
        let file = out.path().join("m.funkibackup");
        zip_with(&file, &[("manifest.json", br#"{"app":"funki","format":1,"decks":2,"notes":0,"tests":0,"media":0,"includes_media":false}"#)]);
        assert!(restore(root.path(), &file).is_err());
    }

    #[test]
    fn a_backup_cannot_be_written_into_the_data_folder_and_erase_removes_everything() {
        let root = tempfile::tempdir().expect("r");
        drop(library_with_data(root.path()));
        assert!(export(root.path(), &root.path().join("x.funkibackup"), true).is_err());
        fs::write(root.path().join("funki.lock"), b"").expect("lock");
        erase_all(root.path()).expect("erase");
        let left: Vec<String> = fs::read_dir(root.path()).expect("dir").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["funki.lock".to_owned()]);
    }

    #[test]
    fn daily_snapshots_are_made_once_and_pruned() {
        let root = tempfile::tempdir().expect("r");
        assert_eq!(daily_snapshot(root.path(), "2026-01-01").expect("empty"), None, "nothing to keep yet");
        drop(library_with_data(root.path()));
        assert!(daily_snapshot(root.path(), "2026-01-01").expect("first").is_some());
        assert!(daily_snapshot(root.path(), "2026-01-01").expect("same day").is_none());
        for d in 2..=12 {
            daily_snapshot(root.path(), &format!("2026-01-{d:02}")).expect("snapshot");
        }
        let kept = list_snapshots(root.path());
        assert_eq!(kept.len(), KEEP_SNAPSHOTS);
        assert!(kept[0].to_string_lossy().contains("2026-01-12"));
        let summary = inspect(&kept[0]).expect("inspect");
        assert!(!summary.includes_media);
    }

    #[test]
    fn folder_copies_keep_only_the_newest() {
        let (root, out) = (tempfile::tempdir().expect("r"), tempfile::tempdir().expect("o"));
        drop(library_with_data(root.path()));
        for d in 1..=8 {
            folder_copy(root.path(), &out.path().join("nested/backups"), &format!("2026-02-{d:02}")).expect("copy");
        }
        assert_eq!(newest_first(&out.path().join("nested/backups"), COPY_PREFIX).len(), KEEP_COPIES);
    }
}
