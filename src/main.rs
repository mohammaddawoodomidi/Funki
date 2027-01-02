// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
// No console window on Windows in release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod diag;
mod ui;

use eframe::egui;
use funki::core::{library::Library, store};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Stable identifier shared by the taskbar button, the shortcuts and the installer.
const APP_ID: &str = "funki";
#[cfg(windows)]
const WINDOWS_APP_USER_MODEL_ID: &str = "io.github.funki.Funki";

fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FUNKI_DATA") {
        return PathBuf::from(dir);
    }
    directories::ProjectDirs::from("io.github", "funki", "Funki")
        .map_or_else(|| PathBuf::from("funki-data"), |d| d.data_dir().to_path_buf())
}

/// How the window process tells the launcher what happened.
const EXIT_OK: i32 = 0;
/// A message was already shown to the person (for example "already running"): do not try again.
const EXIT_HANDLED: i32 = 2;
/// The window could not be created or drawn: try another renderer.
const EXIT_RENDERER_FAILED: i32 = 3;
/// Funki crashed after its window was up.
const EXIT_CRASHED: i32 = 4;

fn fatal(message: &str) -> ! {
    eprintln!("{message}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Funki")
        .set_description(message)
        .show();
    std::process::exit(EXIT_HANDLED)
}

/// Groups the window with its pinned shortcut and gives it the right icon on the Windows taskbar.
#[cfg(windows)]
fn set_windows_app_id() {
    let wide: Vec<u16> = WINDOWS_APP_USER_MODEL_ID.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 string that outlives the call.
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

/// The box around all screens in pixels (left, top, right, bottom), where the system can tell.
#[cfg(windows)]
fn screens_box() -> Option<[f32; 4]> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
    }
    // SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN
    // SAFETY: GetSystemMetrics takes an integer and has no other requirements.
    let (x, y, w, h) = unsafe { (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)) };
    (w > 0 && h > 0).then(|| [x as f32, y as f32, (x + w) as f32, (y + h) as f32])
}

#[cfg(not(windows))]
fn screens_box() -> Option<[f32; 4]> {
    None
}

/// A window saved on a screen that is no longer there would open out of reach (Windows leaves it
/// where it was asked to be). Such a position is dropped, and the system places the window.
fn window_is_reachable(w: &funki::core::model::WindowState) -> bool {
    screens_box().is_none_or(|screens| w.reachable_on(screens))
}

fn window_icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("../assets/icons/256.png")) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// Ways of drawing the window. The launcher tries them in this order until one gets a window on
/// screen: the GPU, then (on Windows) OpenGL, then a software renderer for PCs and virtual
/// machines without a usable GPU driver, and last Vulkan, whose drivers and add-on layers are the
/// most common source of crashes on Windows.
#[cfg(windows)]
const CHAIN: [&str; 5] = ["wgpu", "glow", "wgpu-visual", "wgpu-software", "wgpu-vulkan"];
#[cfg(not(windows))]
const CHAIN: [&str; 3] = ["wgpu", "wgpu-software", "glow"];

/// Frames drawn so far by the window process. After a few, the window is known to work.
static FRAMES: AtomicU32 = AtomicU32::new(0);
const READY_AFTER_FRAMES: u32 = 3;

/// Called by the UI after every frame. Tells the launcher, through a file, that drawing works.
pub(crate) fn frame_painted() {
    let n = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 {
        diag::line("window process: first frame");
    }
    if n == READY_AFTER_FRAMES {
        diag::line("window process: drawing works");
        if let Some(path) = std::env::var_os("FUNKI_READY_FILE") {
            let _ = std::fs::write(path, b"ready");
        }
    }
}

/// The renderers to try, starting with an explicit choice or the one that worked last time.
fn renderer_chain(root: &Path) -> Vec<&'static str> {
    let explicit = std::env::var("FUNKI_RENDERER").ok();
    let remembered = std::fs::read_to_string(root.join("renderer.txt")).ok();
    let first = explicit.or(remembered).map(|s| s.trim().to_owned());
    let mut chain: Vec<&'static str> = Vec::new();
    if let Some(first) = first
        && let Some(found) = CHAIN.iter().find(|r| **r == first)
    {
        chain.push(found);
    }
    let rest: Vec<&'static str> = CHAIN.iter().copied().filter(|r| !chain.contains(r)).collect();
    chain.extend(rest);
    chain
}

fn wgpu_options(renderer: &str) -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
    let mut config = WgpuConfiguration::default();
    // One frame queued at most: with two, the window can show a frame drawn for the old size,
    // stretched, while the edge is being dragged. This GUI does very little GPU work, which is
    // what egui recommends this setting for.
    config.surface = eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY;
    if let WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        // On Windows, ask for one backend at a time instead of letting wgpu probe them all.
        if cfg!(windows) {
            if renderer == "wgpu-visual" {
                // A DirectComposition swap chain: the window is composed by DWM instead of
                // presenting straight to the window, which is how browsers resize smoothly.
                setup.instance_descriptor.backend_options.dx12.presentation_system = eframe::wgpu::Dx12SwapchainKind::DxgiFromVisual;
            }
            setup.instance_descriptor.backends = if renderer == "wgpu-vulkan" {
                eframe::wgpu::Backends::VULKAN
            } else {
                eframe::wgpu::Backends::DX12
            };
        }
        if renderer == "wgpu-software" {
            setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _surface| {
                adapters
                    .iter()
                    .find(|a| a.get_info().device_type == eframe::wgpu::DeviceType::Cpu)
                    .cloned()
                    .ok_or_else(|| "no software adapter".to_owned())
            }));
        }
    }
    config
}

/// The window process: opens the data folder and runs the app with one renderer.
/// Returns the exit code for the launcher.
fn run_window(root: &Path, renderer: &str) -> i32 {
    let lock = match store::lock(root) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => fatal("Funki is already running."),
        // A read-only or unusual file system should not stop people from studying.
        Err(e) => {
            diag::line(&format!("could not lock the data folder: {e}"));
            None
        }
    };
    let swept = store::sweep_leftovers(root);
    if swept > 0 {
        diag::line(&format!("cleaned up {swept} leftover temporary files from an earlier session"));
    }
    let mut library = match Library::open(root) {
        Ok(l) => l,
        Err(e) => fatal(&format!("Funki could not open its data folder ({}):\n{e}", root.display())),
    };
    diag::line(&format!(
        "window process: data loaded ({} decks, {} notes, {} tests)",
        library.decks.len(),
        library.notes.len(),
        library.tests.len()
    ));
    ui::dev::seed_if_requested(&mut library);
    ui::dev::simulate_failure(renderer);

    let saved = library.settings.window.map(|w| if window_is_reachable(&w) { w } else { funki::core::model::WindowState { x: None, y: None, ..w } });
    let size = saved.map_or([1120.0, 740.0], |w| [w.width, w.height]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Funki")
        .with_app_id(APP_ID)
        .with_inner_size(ui::dev::window_size().unwrap_or(size))
        .with_min_inner_size(funki::core::model::WindowState::MIN_SIZE)
        .with_icon(window_icon())
        .with_drag_and_drop(true);
    if ui::dev::window_size().is_none()
        && let Some(w) = saved
    {
        if let (Some(x), Some(y)) = (w.x, w.y) {
            viewport = viewport.with_position([x, y]);
        }
        if w.maximized {
            viewport = viewport.with_maximized(true);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: if renderer == "glow" { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        wgpu_options: wgpu_options(renderer),
        ..Default::default()
    };
    diag::line(&format!("window process: opening the window with the {renderer} renderer (this is where graphics drivers load)"));
    // A panic while the renderer starts is turned into an exit code, so the next one can be tried.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eframe::run_native(
            "Funki",
            options,
            Box::new(move |cc| {
                diag::line("window process: window and renderer created, building the app");
                let app = ui::App::new(cc, library, lock);
                diag::line("window process: app built, drawing the first frames");
                Ok(Box::new(app))
            }),
        )
    }));
    let drew = FRAMES.load(Ordering::Relaxed) >= READY_AFTER_FRAMES;
    match outcome {
        Ok(Ok(())) => EXIT_OK,
        Ok(Err(e)) if !drew => {
            diag::line(&format!("window process: the {renderer} renderer failed: {e}"));
            EXIT_RENDERER_FAILED
        }
        Ok(Err(e)) => {
            diag::line(&format!("window process: stopped with an error: {e}"));
            EXIT_CRASHED
        }
        Err(_) if !drew => {
            diag::line(&format!("window process: the {renderer} renderer panicked"));
            EXIT_RENDERER_FAILED
        }
        Err(_) => EXIT_CRASHED,
    }
}

/// Shows the window in the launcher's own process (no fallback to other renderers is possible here).
fn run_in_process(root: &Path, renderer: &str) -> ! {
    #[cfg(windows)]
    set_windows_app_id();
    let code = run_window(root, renderer);
    if code == EXIT_CRASHED {
        fatal(&format!("Funki stopped unexpectedly.\n\nDetails are in {}", diag::file().display()));
    }
    std::process::exit(code)
}

fn describe_exit(status: &std::process::ExitStatus) -> String {
    match status.code() {
        // Windows reports crashes as large codes, such as 0xC0000005 for a memory access violation.
        Some(code) if !(0..=255).contains(&code) => format!("exit code {:#010x}", code as u32),
        Some(code) => format!("exit code {code}"),
        None => "ended by a signal (a crash)".to_owned(),
    }
}

/// The launcher: starts the window in a separate process and watches it. If the window process
/// crashes, hangs or reports a renderer problem before it has drawn anything, the next renderer
/// is tried automatically, so a driver problem on one PC does not mean a silent, dead app.
fn launch(root: &Path) -> ! {
    use std::time::{Duration, Instant};
    let Ok(exe) = std::env::current_exe() else {
        fatal("Funki could not find its own program file.");
    };
    let ready = root.join("ready.flag");
    let watchdog = Duration::from_secs(
        std::env::var("FUNKI_WATCHDOG_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(30),
    );
    let chain = renderer_chain(root);
    let mut failures: Vec<String> = Vec::new();
    for (index, renderer) in chain.iter().enumerate() {
        let _ = std::fs::remove_file(&ready);
        diag::line(&format!("launcher: trying the {renderer} renderer"));
        let mut child = match std::process::Command::new(&exe)
            .args(std::env::args_os().skip(1))
            .env("FUNKI_WORKER", renderer)
            .env("FUNKI_READY_FILE", &ready)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                // Some systems refuse to start a second copy of the program (for example Windows
                // error 740, "requires elevation", or a restricted sandbox). Funki needs no special
                // rights, so show the window from this very process instead of giving up.
                diag::line(&format!("launcher: could not start the window process ({e}); opening the window in this process instead"));
                run_in_process(root, renderer);
            }
        };
        let child_id = child.id();
        diag::line(&format!("launcher: window process started (p{child_id})"));
        let started = Instant::now();
        let mut drew = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(e) => {
                    diag::line(&format!("launcher: could not watch the window process: {e}"));
                    break None;
                }
            }
            if ready.exists() {
                drew = true;
                break child.wait().ok();
            }
            if started.elapsed() > watchdog {
                let step = diag::last_line_of(child.id()).unwrap_or_else(|| "nothing written".to_owned());
                diag::line(&format!("launcher: no window after {} s, stopping the {renderer} attempt. Last step of the window process: {step}", watchdog.as_secs()));
                let _ = child.kill();
                let _ = child.wait();
                failures.push(format!("{renderer}: no window appeared within {} s (last step: {})", watchdog.as_secs(), step.split("] ").nth(1).unwrap_or(&step)));
                break None;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let Some(status) = status else { continue };
        if drew && index > 0 {
            // This renderer works on this PC: start with it next time.
            let _ = std::fs::write(root.join("renderer.txt"), renderer);
        }
        match status.code() {
            Some(EXIT_OK) => {
                let _ = std::fs::remove_file(&ready);
                std::process::exit(0)
            }
            Some(EXIT_HANDLED) => std::process::exit(EXIT_HANDLED),
            _ if drew => {
                let what = describe_exit(&status);
                let step = diag::last_line_of(child_id).unwrap_or_default();
                diag::line(&format!("launcher: the window process stopped unexpectedly ({what}). Last step: {step}"));
                fatal(&format!(
                    "Funki stopped unexpectedly ({what}).\n\nDetails are in {}",
                    diag::file().display()
                ));
            }
            _ => {
                let what = describe_exit(&status);
                let step = diag::last_line_of(child_id).unwrap_or_else(|| "nothing written".to_owned());
                diag::line(&format!("launcher: the {renderer} renderer failed before drawing ({what}). Last step of the window process: {step}"));
                failures.push(format!("{renderer}: {what} (last step: {})", step.split("] ").nth(1).unwrap_or(&step)));
            }
        }
    }
    let _ = std::fs::remove_file(&ready);
    diag::line("launcher: no renderer worked");
    fatal(&format!(
        "Funki could not open its window.\n\n{}\n\nYour graphics driver may be missing or too old. \
         Updating it usually helps. Details are in {}",
        failures.join("\n"),
        diag::file().display()
    ));
}

fn main() {
    let root = data_dir();
    diag::init(&root);
    diag::init_logger();
    // Without a console (Windows release builds) a panic would otherwise leave no trace at all.
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        diag::line(&format!("PANIC in thread '{}': {info}", thread.name().unwrap_or("unnamed")));
    }));
    if let Ok(renderer) = std::env::var("FUNKI_WORKER") {
        // The window process (started by the launcher below).
        #[cfg(windows)]
        set_windows_app_id();
        let started = std::time::Instant::now();
        let code = run_window(&root, &renderer);
        diag::line(&format!("window process: finished with code {code} after {:.1} s", started.elapsed().as_secs_f32()));
        if code == EXIT_CRASHED {
            fatal(&format!("Funki stopped unexpectedly.\n\nDetails are in {}", diag::file().display()));
        }
        std::process::exit(code);
    }
    diag::trim();
    diag::line("---- Funki is starting ----");
    diag::system_report(&root);
    if std::env::var_os("FUNKI_NO_LAUNCHER").is_some() {
        // For debugging: one process, no fallback.
        #[cfg(windows)]
        set_windows_app_id();
        let renderer = renderer_chain(&root)[0];
        std::process::exit(run_window(&root, renderer));
    }
    launch(&root)
}
