fn main() {
    println!("cargo:rerun-if-changed=assets/icons/funki.ico");
    println!("cargo:rerun-if-env-changed=FUNKI_SKIP_WINDOWS_RESOURCE");
    // Embed the icon and version info into the .exe. This is what Explorer, the
    // desktop and Start-menu shortcuts, Task Manager and pinned taskbar items show.
    // `cfg!(windows)` would describe the build machine, so ask Cargo for the target.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("FUNKI_SKIP_WINDOWS_RESOURCE").is_none()
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/funki.ico")
            .set("ProductName", "Funki")
            .set("FileDescription", "Funki")
            .set("LegalCopyright", "MIT License");
        res.compile().expect("failed to embed the Windows icon");
    }
}
