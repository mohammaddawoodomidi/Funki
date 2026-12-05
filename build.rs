//! Build script: embeds the Windows icon + version info into funki.exe so the icon shows in
//! Explorer, Start menu, pinned taskbar shortcuts and the installer. (The *runtime* window icon,
//! which drives the live taskbar button and Alt-Tab, is set in `main.rs`.)

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/funki.ico");
    #[cfg(windows)]
    windows_resources();
}

#[cfg(windows)]
fn windows_resources() {
    // Only embed when the *target* is Windows (the build script itself runs on the host).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icons/funki.ico");
    res.set("ProductName", "Funki");
    res.set("FileDescription", "Funki flashcards");
    res.set("CompanyName", "Funki");
    res.set("LegalCopyright", "MIT");
    if let Err(e) = res.compile() {
        // Don't fail the whole build for a cosmetic resource, but say so loudly.
        println!("cargo:warning=failed to embed Windows icon resource: {e}");
    }
}
