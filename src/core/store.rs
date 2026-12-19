//! On-disk storage: small JSON files, written atomically with a backup copy.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const FORMAT: u32 = 1;

#[derive(Serialize)]
struct EnvelopeRef<'a, T> {
    version: u32,
    data: &'a T,
}

#[derive(Deserialize)]
struct Envelope {
    version: u32,
    data: serde_json::Value,
}

/// Removes what a crash or a forced quit can leave behind: half-finished saves (`*.tmp`) and the
/// folders an interrupted import unpacked into (`import-*`). Call once at start-up, while holding
/// the data folder's lock, so nothing that is still in use is touched. Returns how many were removed.
pub fn sweep_leftovers(root: &Path) -> usize {
    let mut removed = 0;
    let mut folders = vec![root.to_path_buf()];
    for sub in ["decks", "notes", "tests"] {
        folders.push(root.join(sub));
    }
    for folder in folders {
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let gone = if path.is_dir() {
                folder == root && name.starts_with("import-") && fs::remove_dir_all(&path).is_ok()
            } else {
                name.ends_with(".tmp") && fs::remove_file(&path).is_ok()
            };
            removed += usize::from(gone);
        }
    }
    removed
}

/// Write via a temporary file and rename, so a crash or power cut leaves either
/// the old file or the new one, never a half-written one.
pub fn atomic_write(path: &Path, bytes: &[u8], backup: bool) -> io::Result<()> {
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if backup && path.exists() {
            fs::copy(path, backup_path(path))?;
        }
        // Antivirus scanners on Windows can briefly lock files.
        let mut attempt = 0;
        loop {
            match fs::rename(&tmp, path) {
                Ok(()) => return Ok(()),
                Err(_) if attempt < 5 => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(40 * attempt));
                }
                Err(e) => return Err(e),
            }
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

pub fn save_json<T: Serialize>(path: &Path, data: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(&EnvelopeRef {
        version: FORMAT,
        data,
    })?;
    atomic_write(path, &bytes, true)
}

#[derive(Debug)]
pub enum LoadError {
    /// Written by a newer Funki; touching it could destroy data.
    Newer(PathBuf),
    Io(io::Error),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Newer(p) => write!(
                f,
                "{} was saved by a newer version of Funki. Please update Funki.",
                p.display()
            ),
            LoadError::Io(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for LoadError {}
impl From<io::Error> for LoadError {
    fn from(e: io::Error) -> Self {
        LoadError::Io(e)
    }
}

fn try_parse<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, LoadError> {
    let bytes = fs::read(path)?;
    let Ok(envelope) = serde_json::from_slice::<Envelope>(&bytes) else {
        return Ok(None);
    };
    if envelope.version > FORMAT {
        return Err(LoadError::Newer(path.to_owned()));
    }
    Ok(serde_json::from_value(envelope.data).ok())
}

/// Load a file, falling back to its backup if it is damaged. A damaged file is
/// set aside (never deleted) and reported in `warnings`.
pub fn load_json<T: DeserializeOwned>(
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<T>, LoadError> {
    let backup = backup_path(path);
    if path.exists() {
        if let Some(value) = try_parse(path)? {
            return Ok(Some(value));
        }
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".corrupt-{}", super::model::now_ms()));
        let aside = path.with_file_name(name);
        fs::rename(path, &aside)?;
        warnings.push(format!(
            "A damaged file was set aside as {}.",
            aside.display()
        ));
    } else if !backup.exists() {
        return Ok(None);
    }
    if backup.exists()
        && let Some(value) = try_parse(&backup)?
    {
        fs::copy(&backup, path)?;
        warnings.push(format!(
            "Restored {} from its backup.",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        return Ok(Some(value));
    }
    Ok(None)
}

pub fn remove_with_backup(path: &Path) -> io::Result<()> {
    for p in [path.to_owned(), backup_path(path)] {
        match fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Every record file in a folder, including ones that only have a backup left.
pub fn record_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = std::collections::BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if let Some(stem) = name.strip_suffix(".bak") {
            if stem.ends_with(".json") {
                out.insert(path.with_file_name(stem));
            }
        } else if name.ends_with(".json") {
            out.insert(path);
        }
    }
    Ok(out.into_iter().collect())
}

/// Held for the life of the process so two windows can't overwrite each other.
pub struct InstanceLock(#[allow(dead_code)] File);

pub fn lock(root: &Path) -> io::Result<Option<InstanceLock>> {
    fs::create_dir_all(root)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("funki.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(InstanceLock(file))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn start_up_sweep_removes_only_leftovers() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        for sub in ["decks", "media", "import-123", "import-123/m0"] {
            std::fs::create_dir_all(root.join(sub)).expect("mkdir");
        }
        for file in ["settings.json", "settings.json.tmp", "decks/1.json", "decks/1.json.tmp", "decks/1.json.bak", "media/pic.png", "import-123/m0/a"] {
            std::fs::write(root.join(file), b"x").expect("write");
        }
        assert_eq!(super::sweep_leftovers(root), 3, "two temp files and one import folder");
        for kept in ["settings.json", "decks/1.json", "decks/1.json.bak", "media/pic.png"] {
            assert!(root.join(kept).exists(), "{kept} must stay");
        }
        assert!(!root.join("import-123").exists() && !root.join("decks/1.json.tmp").exists());
        assert_eq!(super::sweep_leftovers(root), 0);
    }
}
