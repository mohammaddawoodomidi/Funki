// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
      <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
      <supportedOS Id="{35138b9a-5d96-4fbd-8e2d-a2440225f93a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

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
            .set("LegalCopyright", "Copyright (c) 2026 MDO. MIT License.")
            .set("CompanyName", "MDO")
            // Says plainly that Funki never needs administrator rights. Without a manifest Windows
            // may guess, and a wrong guess shows "requires elevation" and the app will not start.
            .set_manifest(MANIFEST);
        res.compile().expect("failed to embed the Windows icon");
    }
}
