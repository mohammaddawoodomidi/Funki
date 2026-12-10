// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Batch-wise delivery: some model/scheduler items are not used by the placeholder UI yet.
// Remove this line once the full UI (batch 3+) is in place.
#![allow(dead_code)]

mod anki_export;
mod anki_import;
mod app;
mod audio;
mod csv_io;
mod error;
mod fonts;
mod htmltext;
mod i18n;
mod i18n_data;
mod media;
mod model;
mod note_cards;
mod proto;
mod quiz;
mod rtl;
mod rtl_table;
mod scheduler;
mod settings;
mod stats;
mod storage;
mod tasks;
mod template;
mod theme;

use eframe::egui;
use std::sync::Arc;

/// Must match `StartupWMClass` in the Linux .desktop file and the Windows shortcut AppUserModelID,
/// otherwise the dock/taskbar cannot associate the running window with its icon.
const APP_ID: &str = "funki";

/// Windows AppUserModelID. Must match `MyAppUserModelId` in packaging/windows/funki.iss so pinned
/// shortcuts and the running window share one taskbar button and icon.
#[cfg(windows)]
const APP_USER_MODEL_ID: &str = "Funki.Flashcards";

fn load_icon() -> Option<egui::IconData> {
    const PNG: &[u8] = include_bytes!("../assets/icons/funki-256.png");
    match image::load_from_memory_with_format(PNG, image::ImageFormat::Png) {
        Ok(img) => {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            Some(egui::IconData { rgba: rgba.into_raw(), width, height })
        }
        Err(e) => {
            log::warn!("could not decode embedded window icon: {e}");
            None
        }
    }
}

/// Windows: group all Funki windows under one taskbar button and let pinned shortcuts that carry
/// the same AppUserModelID share the right icon.
#[cfg(windows)]
fn set_app_user_model_id() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = APP_USER_MODEL_ID.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `id` is a valid NUL-terminated UTF-16 string that outlives the call.
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    #[cfg(windows)]
    set_app_user_model_id();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Funki")
        .with_app_id(APP_ID) // Wayland app_id / X11 WM_CLASS -> matches funki.desktop
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([480.0, 440.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    // Window size, position and maximized state are remembered automatically between launches
    // (eframe's `persist_window` defaults to on, and the `persistence` feature is enabled).
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    eframe::run_native("Funki", options, Box::new(|cc| Ok(Box::new(app::FunkiApp::new(cc)))))
}
