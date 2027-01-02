// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Diagnostics: a log file that says why Funki did not open, or why it stopped.
//!
//! The launcher and the window process both append to the same `funki.log`. It sits next to
//! `funki.exe` when that folder can be written to (the portable zip), otherwise in the data folder,
//! otherwise in the temporary folder. Every line starts with the time and the process id, so the
//! launcher can tell what the window process was doing when it crashed or hung.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();
const MAX_BYTES: usize = 256 * 1024;

fn can_append(path: &Path) -> bool {
    std::fs::OpenOptions::new().create(true).append(true).open(path).is_ok()
}

/// Chooses the log file once. Both processes reach the same answer.
pub fn init(data_root: &Path) {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("funki.log"));
    }
    candidates.push(data_root.join("funki.log"));
    candidates.push(std::env::temp_dir().join("funki.log"));
    for dir in candidates.iter().filter_map(|c| c.parent()) {
        let _ = std::fs::create_dir_all(dir);
    }
    let chosen = candidates.iter().find(|c| can_append(c)).cloned().unwrap_or_else(|| data_root.join("funki.log"));
    let _ = LOG_FILE.set(chosen);
}

pub fn file() -> PathBuf {
    LOG_FILE.get().cloned().unwrap_or_else(|| PathBuf::from("funki.log"))
}

/// Appends one line. Never fails loudly: a log must not be the reason the app stops.
pub fn line(text: &str) {
    use std::io::Write;
    eprintln!("{text}");
    let Some(path) = LOG_FILE.get() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let _ = writeln!(f, "[{}.{:03} p{}] {text}", now.as_secs(), now.subsec_millis(), std::process::id());
    }
}

/// Keeps the log from growing without end: past 256 KB the older half is dropped.
pub fn trim() {
    let path = file();
    if let Ok(text) = std::fs::read_to_string(&path)
        && text.len() > MAX_BYTES
    {
        let keep = text.len() / 2;
        let start = text.char_indices().map(|(i, _)| i).find(|i| *i >= keep).unwrap_or(0);
        let rest = &text[start..];
        // Start at a whole line.
        let rest = rest.find('\n').map_or(rest, |n| &rest[n + 1..]);
        let _ = std::fs::write(&path, rest);
    }
}

/// The last line a given process wrote, to show how far it got before it stopped.
pub fn last_line_of(pid: u32) -> Option<String> {
    let text = std::fs::read_to_string(file()).ok()?;
    let marker = format!(" p{pid}] ");
    text.lines().rev().find(|l| l.contains(&marker)).map(str::to_owned)
}

/// Sends the messages of the libraries Funki uses (graphics start-up above all) to the log.
struct FileLogger;

impl log::Log for FileLogger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        match m.level() {
            log::Level::Error | log::Level::Warn => true,
            log::Level::Info => ["funki", "eframe", "egui_wgpu", "egui_glow", "wgpu", "winit"].iter().any(|p| m.target().starts_with(p)),
            _ => false,
        }
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            line(&format!("{} {}: {}", r.level(), r.target(), r.args()));
        }
    }
    fn flush(&self) {}
}

/// `RUST_LOG` keeps working for developers; otherwise the messages go to the log file.
pub fn init_logger() {
    if std::env::var_os("RUST_LOG").is_some() {
        env_logger::init();
    } else if log::set_logger(&FileLogger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

#[cfg(windows)]
fn windows_version() -> String {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: no console flashes up.
    std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|e| format!("unknown ({e})"))
}

#[cfg(not(windows))]
fn windows_version() -> String {
    String::new()
}

/// A short report on the computer and the installation, written at every start.
pub fn system_report(data_root: &Path) {
    line(&format!("Funki {} ({} {}); {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, funki::ORIGIN));
    if cfg!(windows) {
        line(&format!("Windows: {}", windows_version()));
    }
    line(&format!(
        "program: {} | args: {} | cpus: {}",
        std::env::current_exe().map_or_else(|e| format!("unknown ({e})"), |p| p.display().to_string()),
        std::env::args_os().count().saturating_sub(1),
        std::thread::available_parallelism().map_or(0, |n| n.get()),
    ));
    line(&format!("data folder: {} | log: {}", data_root.display(), file().display()));
    // Can the data folder really be written? (Read-only folders and some security software say no.)
    let probe = data_root.join(".write-test");
    let writable = std::fs::create_dir_all(data_root).and_then(|()| std::fs::write(&probe, b"x"));
    let _ = std::fs::remove_file(&probe);
    match writable {
        Ok(()) => line("data folder: writable"),
        Err(e) => line(&format!("data folder: NOT writable ({e})")),
    }
    let vars: Vec<String> = std::env::vars()
        .filter(|(k, _)| k.starts_with("FUNKI_") || k.starts_with("WGPU_") || k == "RUST_LOG")
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    if !vars.is_empty() {
        line(&format!("settings from the environment: {}", vars.join(" ")));
    }
}
