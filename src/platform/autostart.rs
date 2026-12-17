//! Platform module: autostart.

/// CLI flag passed by OS autostart entries so `CipherClipboard` launches quietly in the background.
pub(crate) const AUTOSTART_ARG: &str = "--autostart";

/// Current OS-level "Start at logon" registration state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum AutostartStatus {
    /// Registered and active for the current user.
    Enabled,
    /// Not registered for the current user.
    Disabled,
    /// Registered in `Run`, but explicitly disabled in Windows Task Manager / Startup settings.
    DisabledByOs,
    /// Autostart is not supported on this platform.
    Unsupported,
}

/// Queries the live OS "Start at logon" state for the current user.
#[must_use]
pub(crate) fn autostart_status() -> AutostartStatus {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        super::backend::autostart_status()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        AutostartStatus::Unsupported
    }
}

/// Enables or disables "Start at logon" for the current user without requiring elevation.
pub(crate) fn set_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        super::backend::set_autostart(enabled)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = enabled;
        Err("Start at logon is not supported on this platform".to_string())
    }
}

/// Returns a user-facing warning if the current executable lives in a temporary or mounted location
/// (such as a macOS DMG volume or `%TEMP%`) that may not exist on the next sign-in.
#[must_use]
pub(crate) fn autostart_path_warning() -> Option<&'static str> {
    let exe = std::env::current_exe().ok()?;
    let temp_dir = std::env::temp_dir();
    detect_temporary_exe_warning(&exe, Some(&temp_dir))
}

/// Pure helper that detects mounted-DMG or temporary-directory executable paths.
#[must_use]
pub(crate) fn detect_temporary_exe_warning(
    exe_path: &std::path::Path,
    temp_dir: Option<&std::path::Path>,
) -> Option<&'static str> {
    let path_str = exe_path.to_string_lossy();
    if path_str.starts_with("/Volumes/") {
        return Some(
            "CipherClipboard is running from a mounted disk image. Copy it to Applications before enabling Start at logon.",
        );
    }
    if let Some(tmp) = temp_dir {
        if !tmp.as_os_str().is_empty() && exe_path.starts_with(tmp) {
            return Some(
                "CipherClipboard is running from a temporary folder. Move it to a permanent location before enabling Start at logon.",
            );
        }
    }
    None
}

#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", target_os = "linux", test)),
    allow(dead_code)
)]
fn validate_autostart_exe_path(exe_path: &str) -> Result<&str, String> {
    if exe_path.is_empty() {
        return Err("Executable path is empty".to_string());
    }
    if exe_path.contains(['\0', '\r', '\n']) {
        return Err("Executable path contains invalid control characters".to_string());
    }
    Ok(exe_path)
}

/// Formats the `HKCU\...\Run` command value (`"<exe>" --autostart`) for Windows.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn format_windows_run_command(exe_path: &str) -> Result<String, String> {
    let exe_path = validate_autostart_exe_path(exe_path)?;
    if exe_path.contains('"') {
        return Err("Executable path contains invalid quote character".to_string());
    }
    Ok(format!("\"{exe_path}\" {AUTOSTART_ARG}"))
}

/// Interprets a Windows `StartupApproved\Run` `REG_BINARY` value.
///
/// Windows writes a 12-byte blob whose first byte is even (`0x02`/`0x06`) when enabled
/// and odd (`0x03`/`0x05`/etc.) when disabled in Task Manager or Startup Apps settings.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
#[must_use]
pub(crate) fn is_windows_startup_approved_disabled(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && bytes[0] % 2 == 1
}

/// Formats a per-user macOS `LaunchAgent` plist launching `CipherClipboard` with `--autostart`.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn format_macos_launch_agent_plist(exe_path: &str) -> Result<String, String> {
    let exe_path = validate_autostart_exe_path(exe_path)?;
    let mut escaped = String::with_capacity(exe_path.len());
    for ch in exe_path.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(ch),
        }
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
             <key>Label</key>\n\
             <string>com.cipherclipboard.app</string>\n\
             <key>ProgramArguments</key>\n\
             <array>\n\
                 <string>{escaped}</string>\n\
                 <string>{AUTOSTART_ARG}</string>\n\
             </array>\n\
             <key>RunAtLoad</key>\n\
             <true/>\n\
             <key>ProcessType</key>\n\
             <string>Interactive</string>\n\
         </dict>\n\
         </plist>\n"
    ))
}

/// Formats a Freedesktop XDG `.desktop` autostart entry launching `CipherClipboard` with `--autostart`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn format_linux_autostart_desktop(exe_path: &str) -> Result<String, String> {
    let exe_path = validate_autostart_exe_path(exe_path)?;
    let mut escaped = String::with_capacity(exe_path.len());
    for ch in exe_path.chars() {
        match ch {
            '\\' | '"' | '`' | '$' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            '%' => escaped.push_str("%%"),
            _ => escaped.push(ch),
        }
    }
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=CipherClipboard\n\
         Comment=Encrypted clipboard & snippet vault\n\
         Exec=\"{escaped}\" {AUTOSTART_ARG}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         X-GNOME-Autostart-enabled=true\n"
    ))
}

/// Writes `content` to `path` atomically via a sibling temporary file + rename.
#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux", test)),
    allow(dead_code)
)]
pub(crate) fn write_file_atomically(path: &std::path::Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("autostart");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    if let Err(e) = std::fs::write(&tmp_path, content.as_bytes()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to write {}: {e}", tmp_path.display()));
    }
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to save {}: {e}", path.display()));
    }
    Ok(())
}
