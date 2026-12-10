//! On-disk persistence: one JSON file per deck / note, plus `settings.json`.
//!
//! Safety properties:
//!  * Writes are atomic (temp file + fsync + rename) so a crash or power loss can't truncate data.
//!  * A rolling `.bak` copy (at most every 5 minutes) is kept next to every file.
//!  * A file that fails to parse is restored from `.bak` if possible, otherwise renamed to
//!    `*.corrupt-<timestamp>` (never deleted) and reported as a warning; other files still load.
//!  * Deleting moves the file to `trash/` instead of erasing it.
//!
//! Location: the OS data dir (`%APPDATA%\funki\Funki\data` on Windows, `~/.local/share/Funki` on
//! Linux). Set `FUNKI_DATA_DIR` to override (portable installs, tests).

use crate::error::{FunkiError, IoContext, Result};
use crate::model::{now_ts, Deck, Note};
use crate::settings::Settings;
use crate::quiz::TestLog;
use crate::stats::StatsData;
use serde::{de::DeserializeOwned, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

const BACKUP_MIN_AGE: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub struct Loaded<T> {
    pub items: Vec<T>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Open the default location (or `FUNKI_DATA_DIR`), creating directories as needed.
    pub fn open_default() -> Result<Self> {
        let root = match std::env::var_os("FUNKI_DATA_DIR").filter(|v| !v.is_empty()) {
            Some(p) => PathBuf::from(p),
            None => directories::ProjectDirs::from("io", "funki", "Funki")
                .map(|d| d.data_dir().to_path_buf())
                .ok_or_else(|| FunkiError::msg("could not determine a data directory for this user"))?,
        };
        Self::open_at(root)
    }

    pub fn open_at(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        for sub in ["decks", "notes", "trash", "media"] {
            let p = root.join(sub);
            fs::create_dir_all(&p).ctx(|| format!("creating {}", p.display()))?;
        }
        Ok(Store { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn media_dir(&self) -> PathBuf {
        self.root.join("media")
    }
    fn decks_dir(&self) -> PathBuf {
        self.root.join("decks")
    }
    fn notes_dir(&self) -> PathBuf {
        self.root.join("notes")
    }
    fn trash_dir(&self) -> PathBuf {
        self.root.join("trash")
    }
    fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    // ---- settings -------------------------------------------------------------------------

    /// Never fails: a missing/corrupt settings file yields defaults (the bad file is kept aside).
    pub fn load_settings(&self) -> Settings {
        let path = self.settings_path();
        let mut s = match read_json::<Settings>(&path) {
            Ok(s) => s,
            Err(_) if !path.exists() => Settings::default(),
            Err(e) => {
                log::warn!("settings unreadable ({e}); using defaults");
                quarantine(&path);
                Settings::default()
            }
        };
        s.sanitize();
        s
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        write_json_atomic(&self.settings_path(), s)
    }

    // ---- statistics -----------------------------------------------------------------------

    /// Never fails: missing or corrupt statistics start from zero (the bad file is kept aside).
    pub fn load_stats(&self) -> StatsData {
        let path = self.root.join("stats.json");
        match read_json::<StatsData>(&path) {
            Ok(s) => s,
            Err(_) if !path.exists() => StatsData::default(),
            Err(e) => {
                log::warn!("statistics unreadable ({e}); starting fresh");
                quarantine(&path);
                StatsData::default()
            }
        }
    }

    pub fn save_stats(&self, s: &StatsData) -> Result<()> {
        write_json_atomic(&self.root.join("stats.json"), s)
    }

    // ---- test history ---------------------------------------------------------------------

    pub fn load_tests(&self) -> TestLog {
        let path = self.root.join("tests.json");
        match read_json::<TestLog>(&path) {
            Ok(t) => t,
            Err(_) if !path.exists() => TestLog::default(),
            Err(e) => {
                log::warn!("test history unreadable ({e}); starting fresh");
                quarantine(&path);
                TestLog::default()
            }
        }
    }

    pub fn save_tests(&self, t: &TestLog) -> Result<()> {
        write_json_atomic(&self.root.join("tests.json"), t)
    }

    // ---- decks ----------------------------------------------------------------------------

    pub fn load_decks(&self) -> Loaded<Deck> {
        let mut out: Loaded<Deck> = load_dir(&self.decks_dir(), |d: &Deck| d.id);
        out.items.sort_by_key(|d| d.name.to_lowercase());
        out
    }

    pub fn save_deck(&self, deck: &Deck) -> Result<()> {
        write_json_atomic(&self.decks_dir().join(format!("{}.json", deck.id)), deck)
    }

    pub fn delete_deck(&self, id: Uuid) -> Result<()> {
        self.trash(&self.decks_dir().join(format!("{id}.json")), "deck", id)
    }

    // ---- notes ----------------------------------------------------------------------------

    pub fn load_notes(&self) -> Loaded<Note> {
        let mut out: Loaded<Note> = load_dir(&self.notes_dir(), |n: &Note| n.id);
        out.items.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.modified.cmp(&a.modified)));
        out
    }

    pub fn save_note(&self, note: &Note) -> Result<()> {
        write_json_atomic(&self.notes_dir().join(format!("{}.json", note.id)), note)
    }

    pub fn delete_note(&self, id: Uuid) -> Result<()> {
        self.trash(&self.notes_dir().join(format!("{id}.json")), "note", id)
    }

    fn trash(&self, path: &Path, kind: &str, id: Uuid) -> Result<()> {
        if !path.exists() {
            return Ok(()); // never saved yet: nothing to remove
        }
        let dest = self.trash_dir().join(format!("{kind}-{id}-{}.json", now_ts()));
        fs::rename(path, &dest).ctx(|| format!("moving {} to trash", path.display()))?;
        let _ = fs::remove_file(path.with_extension("json.bak"));
        Ok(())
    }
}

// -------------------------------------------------------------------------------------------
// helpers
// -------------------------------------------------------------------------------------------

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = fs::read(path).ctx(|| format!("reading {}", path.display()))?;
    // Tolerate a UTF-8 BOM (Windows editors add one when people hand-edit files).
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    serde_json::from_slice(bytes)
        .map_err(|source| FunkiError::Json { context: path.display().to_string(), source })
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)
        .map_err(|source| FunkiError::Json { context: path.display().to_string(), source })?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = File::create(&tmp).ctx(|| format!("creating {}", tmp.display()))?;
        f.write_all(&bytes).ctx(|| format!("writing {}", tmp.display()))?;
        f.sync_all().ctx(|| format!("flushing {}", tmp.display()))?;
    }
    if path.exists() {
        refresh_backup(path);
    }
    fs::rename(&tmp, path).ctx(|| format!("replacing {}", path.display())).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e
    })
}

/// Copy the current file to `.bak`, but only if the existing backup is missing or stale.
fn refresh_backup(path: &Path) {
    let bak = path.with_extension("json.bak");
    let stale = fs::metadata(&bak)
        .and_then(|m| m.modified())
        .map(|t| t.elapsed().map(|e| e > BACKUP_MIN_AGE).unwrap_or(false))
        .unwrap_or(true);
    if stale {
        if let Err(e) = fs::copy(path, &bak) {
            log::warn!("could not refresh backup {}: {e}", bak.display());
        }
    }
}

/// Rename a bad file out of the way; returns the new path if that worked.
fn quarantine(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let dest = path.with_file_name(format!("{name}.corrupt-{}", now_ts()));
    fs::rename(path, &dest).ok().map(|_| dest)
}

fn load_dir<T: DeserializeOwned>(dir: &Path, id_of: impl Fn(&T) -> Uuid) -> Loaded<T> {
    let mut items: Vec<T> = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            warnings.push(format!("could not read {}: {e}", dir.display()));
            return Loaded { items, warnings };
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort(); // deterministic duplicate handling

    for path in paths {
        let fname = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let parsed = match read_json::<T>(&path) {
            Ok(v) => Some(v),
            Err(first_err) => {
                let bak = path.with_extension("json.bak");
                match read_json::<T>(&bak) {
                    Ok(v) => {
                        warnings.push(format!("{fname} was damaged and was restored from its backup"));
                        let _ = quarantine(&path);
                        let _ = fs::copy(&bak, &path); // put the good copy back in place
                        Some(v)
                    }
                    Err(_) => {
                        let moved = quarantine(&path)
                            .map(|p| format!(" (kept as {})", p.display()))
                            .unwrap_or_default();
                        warnings.push(format!("{fname} could not be read: {first_err}{moved}"));
                        None
                    }
                }
            }
        };
        if let Some(v) = parsed {
            if seen.insert(id_of(&v)) {
                items.push(v);
            } else {
                warnings.push(format!("{fname} has the same id as another file and was skipped"));
            }
        }
    }
    Loaded { items, warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Card;

    fn temp_store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("funki-test-{tag}-{}", Uuid::new_v4()));
        Store::open_at(dir).unwrap()
    }

    #[test]
    fn deck_round_trip() {
        let st = temp_store("rt");
        let mut d = Deck::new("Spanish");
        d.cards.push(Card::new("hola", "hello"));
        st.save_deck(&d).unwrap();
        let loaded = st.load_decks();
        assert!(loaded.warnings.is_empty());
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].cards[0].back, "hello");
    }

    #[test]
    fn corrupt_file_is_quarantined_and_others_still_load() {
        let st = temp_store("corrupt");
        st.save_deck(&Deck::new("Good")).unwrap();
        fs::write(st.decks_dir().join(format!("{}.json", Uuid::new_v4())), b"{ not json").unwrap();
        let loaded = st.load_decks();
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.warnings.len(), 1);
        let leftovers = fs::read_dir(st.decks_dir()).unwrap().flatten().count();
        assert_eq!(leftovers, 2, "good deck + quarantined corrupt file");
    }

    #[test]
    fn damaged_file_is_restored_from_backup() {
        let st = temp_store("bak");
        let mut d = Deck::new("Keep me");
        st.save_deck(&d).unwrap();
        d.description = "second save creates the backup".into();
        st.save_deck(&d).unwrap();
        fs::write(st.decks_dir().join(format!("{}.json", d.id)), b"").unwrap();
        let loaded = st.load_decks();
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].name, "Keep me");
        assert_eq!(loaded.warnings.len(), 1);
    }

    #[test]
    fn delete_moves_to_trash() {
        let st = temp_store("trash");
        let d = Deck::new("Bye");
        st.save_deck(&d).unwrap();
        st.delete_deck(d.id).unwrap();
        assert!(st.load_decks().items.is_empty());
        assert_eq!(fs::read_dir(st.trash_dir()).unwrap().count(), 1);
        st.delete_deck(Uuid::new_v4()).unwrap(); // deleting something never saved is fine
    }

    #[test]
    fn bom_prefixed_json_loads() {
        let st = temp_store("bom");
        let d = Deck::new("Bom");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend(serde_json::to_vec(&d).unwrap());
        fs::write(st.decks_dir().join(format!("{}.json", d.id)), bytes).unwrap();
        assert_eq!(st.load_decks().items.len(), 1);
    }
}
