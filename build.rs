fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(target_os = "windows")]
    {
        println!("cargo::rerun-if-changed=assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "CipherClipboard");
        res.set(
            "FileDescription",
            "CipherClipboard — Encrypted Cross-Platform Clipboard Manager",
        );
        res.set("LegalCopyright", "Copyright (c) 2026 BrunoO");
        // Declare Per-Monitor V2 DPI awareness in the embedded Windows manifest so
        // Windows never applies blurry bitmap DPI virtualization on 125%/150% displays.
        res.set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#,
        );
        // A missing rc.exe / windres used to leave the exe with no icon or
        // version resource while the build still reported success. That is
        // not a valid release: fail loudly instead of shipping a generic exe.
        res.compile().unwrap_or_else(|e| {
            panic!(
                "Failed to compile Windows resources (icon/version info): {e}. \
                 Install the Windows SDK (rc.exe) or matching-architecture MinGW windres/ar."
            )
        });
    }
}
