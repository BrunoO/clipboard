//! Cross-platform focus restoration and simulated paste automation.
//!
//! When `CipherClipboard` is summoned via a global hotkey, it takes OS window focus.
//! This module captures the active application/window *before* `CipherClipboard` takes
//! focus, and restores focus and simulates `Cmd+V` (macOS) or `Ctrl+V` (Windows/Linux)
//! when an item is chosen.

#![allow(clippy::missing_const_for_fn)]

use std::time::Duration;

pub(crate) mod fs_security;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[cfg(target_os = "linux")]
use linux as backend;
#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(target_os = "windows")]
use windows as backend;

/// Whether this build has automatic shell-history source discovery.
#[must_use]
pub(crate) const fn shell_history_import_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Localized human-readable label for the shell history formats supported on the current OS.
pub(crate) fn shell_history_description() -> &'static str {
    let sh = &crate::i18n::current().shell_history;
    platform_select(&sh.formats_unix, &sh.formats_windows, &sh.formats_unix)
}

/// Returns existing common shell-history files for the current platform.
///
/// Supported on macOS (Zsh/Bash) and Windows (`PSReadLine`/Git Bash); Linux returns empty for now.
#[must_use]
pub(crate) fn shell_history_sources() -> Vec<crate::shell_history::HistorySource> {
    #[cfg(target_os = "macos")]
    {
        macos::shell_history_sources()
    }
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(std::path::PathBuf::from)
            .or_else(dirs::config_dir);
        let home = dirs::home_dir();
        discover_windows_shell_history_sources(appdata.as_deref(), home.as_deref())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Vec::new()
    }
}

/// Returns the default directory where Ditto stores `Ditto.db` on Windows (`%APPDATA%\Ditto`)
/// if that directory exists, or `None` on other platforms.
#[must_use]
pub(crate) fn ditto_default_dir() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(std::path::PathBuf::from)
            .or_else(dirs::config_dir)?;
        let ditto_dir = appdata.join("Ditto");
        if ditto_dir.is_dir() {
            Some(ditto_dir)
        } else {
            None
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Bounded, non-recursive discovery of Windows `PSReadLine` and Git Bash history files.
///
/// Kept host-agnostic so Windows discovery logic is unit-tested on all CI platforms.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn discover_windows_shell_history_sources(
    appdata: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> Vec<crate::shell_history::HistorySource> {
    const MAX_PSREADLINE_SCAN_ENTRIES: usize = 32;

    let mut candidates = Vec::new();
    let mut seen = std::collections::HashSet::new();

    if let Some(appdata_dir) = appdata {
        let psreadline_dir = appdata_dir
            .join("Microsoft")
            .join("Windows")
            .join("PowerShell")
            .join("PSReadLine");

        // Prefer the standard PowerShell console host history first.
        push_history_candidate(
            &mut candidates,
            &mut seen,
            psreadline_dir.join("ConsoleHost_history.txt"),
            crate::shell_history::HistoryFormat::PowerShell,
        );

        // Non-recursively list any other host-specific *_history.txt files (e.g. VS Code host).
        if let Ok(read_dir) = std::fs::read_dir(&psreadline_dir) {
            let mut extra_paths: Vec<std::path::PathBuf> = read_dir
                .take(MAX_PSREADLINE_SCAN_ENTRIES)
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(std::ffi::OsStr::to_str)
                        .is_some_and(|name| name.to_ascii_lowercase().ends_with("_history.txt"))
                })
                .collect();
            extra_paths.sort();
            for path in extra_paths {
                push_history_candidate(
                    &mut candidates,
                    &mut seen,
                    path,
                    crate::shell_history::HistoryFormat::PowerShell,
                );
            }
        }
    }

    if let Some(home_dir) = home {
        // Git Bash on Windows stores history in %USERPROFILE%\.bash_history.
        push_history_candidate(
            &mut candidates,
            &mut seen,
            home_dir.join(".bash_history"),
            crate::shell_history::HistoryFormat::Bash,
        );
    }

    candidates
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn push_history_candidate(
    candidates: &mut Vec<crate::shell_history::HistorySource>,
    seen: &mut std::collections::HashSet<std::path::PathBuf>,
    path: std::path::PathBuf,
    format: crate::shell_history::HistoryFormat,
) {
    if !seen.insert(path.clone()) {
        return;
    }
    let Ok(metadata) = std::fs::metadata(&path) else {
        return;
    };
    if !metadata.is_file() {
        return;
    }
    candidates.push(crate::shell_history::HistorySource {
        path,
        format,
        size_bytes: metadata.len(),
    });
}

#[cfg(target_os = "linux")]
pub(crate) use linux::QuoteHotkeyFallback;

/// Native shell path quoting style for the current operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum ShellPathStyle {
    /// POSIX `sh`/`zsh`/`bash` single-quoted path (`'...'`, escaping `'` as `'\''`).
    Posix,
    /// Windows `cmd` / PowerShell double-quoted path (`"..."`).
    Windows,
}

/// Default shell path quoting style for the current operating system.
#[cfg(target_os = "windows")]
pub(crate) const DEFAULT_SHELL_PATH_STYLE: ShellPathStyle = ShellPathStyle::Windows;
#[cfg(not(target_os = "windows"))]
pub(crate) const DEFAULT_SHELL_PATH_STYLE: ShellPathStyle = ShellPathStyle::Posix;

#[cfg(any(target_os = "windows", test))]
fn strip_prefix_case_insensitive(
    path: &std::path::Path,
    base: &std::path::Path,
) -> Option<std::path::PathBuf> {
    if let Ok(rel) = path.strip_prefix(base) {
        return Some(rel.to_path_buf());
    }
    let mut path_components = path.components();
    for base_comp in base.components() {
        let path_comp = path_components.next()?;
        let base_str = base_comp.as_os_str().to_str()?;
        let path_str = path_comp.as_os_str().to_str()?;
        if !path_str.eq_ignore_ascii_case(base_str) {
            return None;
        }
    }
    Some(path_components.as_path().to_path_buf())
}

/// Remaps a `%LOCALAPPDATA%\...` path into its MSIX virtualized
/// `%LOCALAPPDATA%\Packages\<PackageFamilyName>\LocalCache\Local\...` location.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn remap_msix_local_app_data_path(
    path: &std::path::Path,
    local_app_data: &std::path::Path,
    package_family_name: &str,
) -> std::path::PathBuf {
    if package_family_name.is_empty() {
        return path.to_path_buf();
    }
    let Some(rel) = strip_prefix_case_insensitive(path, local_app_data) else {
        return path.to_path_buf();
    };
    // Avoid double-remapping if the caller already passed a path inside `Packages\...`.
    if rel
        .components()
        .next()
        .and_then(|c| c.as_os_str().to_str())
        .is_some_and(|first| first.eq_ignore_ascii_case("Packages"))
    {
        return path.to_path_buf();
    }
    let mut out = local_app_data
        .join("Packages")
        .join(package_family_name)
        .join("LocalCache")
        .join("Local");
    if !rel.as_os_str().is_empty() {
        out.push(rel);
    }
    out
}

/// Resolves an application path to the real user-visible location on disk.
///
/// On Windows MSIX (Microsoft Store) installs, writes under `%LOCALAPPDATA%`
/// are transparently virtualized by Windows into
/// `%LOCALAPPDATA%\Packages\<PackageFamilyName>\LocalCache\Local\...`.
/// Unpackaged Windows builds, macOS, and Linux return `path` unchanged.
#[must_use]
pub(crate) fn resolve_user_visible_path(path: &std::path::Path) -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let (Some(local_app_data), Some(pfn)) = (
            dirs::data_local_dir(),
            windows::current_package_family_name(),
        ) {
            return remap_msix_local_app_data_path(path, &local_app_data, pfn);
        }
    }
    path.to_path_buf()
}

/// Opens an existing local directory in the OS file manager (Finder, File Explorer, or `xdg-open`).
///
/// Refuses non-directory paths so this helper can never execute arbitrary files.
pub(crate) fn open_directory(path: &std::path::Path) -> Result<(), String> {
    let target = resolve_user_visible_path(path);
    if !path.is_dir() && !target.is_dir() {
        return Err(format!("Directory does not exist: {}", target.display()));
    }

    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&target);
        c
    };

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(&target);
        c
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&target);
        c
    };

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        return Err("Opening folders is not supported on this platform".to_string());
    }

    #[cfg(any(unix, target_os = "windows"))]
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open folder: {e}"))
}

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
        backend::autostart_status()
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
        backend::set_autostart(enabled)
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

/// No-op Quote-key global hotkey fallback on non-Linux platforms.
#[cfg(not(target_os = "linux"))]
pub(crate) struct QuoteHotkeyFallback;

// This type mirrors the Linux fallback's instance API so callers stay platform-agnostic.
#[cfg(not(target_os = "linux"))]
#[allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]
impl QuoteHotkeyFallback {
    #[must_use]
    pub(crate) fn new(
        _hotkey_tx: std::sync::mpsc::SyncSender<()>,
        _paste_next_tx: crossbeam_channel::Sender<()>,
        _quick_transform_tx: std::sync::mpsc::SyncSender<()>,
        _ctx: eframe::egui::Context,
    ) -> Self {
        Self
    }

    #[must_use]
    pub(crate) const fn try_register(
        &self,
        _hk: global_hotkey::hotkey::HotKey,
        _action: crate::hotkey::HotkeyAction,
    ) -> bool {
        false
    }

    pub(crate) const fn clear(&self) {}

    pub(crate) const fn shutdown(&mut self) {}
}

/// Platform-backed system tray icon handle (implemented on Windows, no-op elsewhere).
pub(crate) struct SystemTrayBackend {
    #[cfg(target_os = "windows")]
    tray: windows::WindowsTray,
}

impl std::fmt::Debug for SystemTrayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemTrayBackend").finish_non_exhaustive()
    }
}

impl SystemTrayBackend {
    /// Initializes the OS system tray icon where supported (Windows) and wires click/menu
    /// events to `tray_tx` + `ctx.request_repaint()`.
    #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
    pub(crate) fn new(
        tray_tx: &std::sync::mpsc::Sender<crate::tray::TrayAction>,
        ctx: &eframe::egui::Context,
    ) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            match Self::init_windows(tray_tx.clone(), ctx.clone()) {
                Ok(service) => Some(service),
                Err(e) => {
                    eprintln!("⚠️ Failed to initialize Windows system tray icon: {e}");
                    crate::logging::log_message(
                        "WARN",
                        &format!("Failed to initialize Windows system tray icon: {e}"),
                    );
                    None
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }

    #[cfg(target_os = "windows")]
    fn init_windows(
        tray_tx: std::sync::mpsc::Sender<crate::tray::TrayAction>,
        ctx: eframe::egui::Context,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (rgba, width, height) = crate::tray::load_tray_icon_rgba()?;
        let tray = windows::WindowsTray::new(&rgba, width, height, tray_tx, ctx)
            .map_err(std::io::Error::other)?;
        Ok(Self { tray })
    }

    /// True only while the shell still has a registered notification-area icon.
    /// Rechecked when hiding in case Explorer restarted or the icon was removed.
    #[cfg(target_os = "windows")]
    pub(crate) fn is_live(&self) -> bool {
        self.tray.is_live()
    }

    #[cfg(not(target_os = "windows"))]
    #[allow(dead_code, clippy::unused_self)]
    pub(crate) fn is_live(&self) -> bool {
        false
    }
}

/// Stores a clone of the `egui::Context` to immediately trigger repaints on OS activation.
pub(crate) fn set_repaint_context(ctx: &eframe::egui::Context) {
    #[cfg(target_os = "macos")]
    macos::set_repaint_context(ctx);
    #[cfg(target_os = "windows")]
    windows::set_repaint_context(ctx);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = ctx;
}

/// Registers the root viewport's native window handle from `eframe::CreationContext`
/// so platform helpers (e.g. Windows tray wakeup and activation checks) never need to
/// rediscover the main window by title enumeration.
pub(crate) fn register_main_window(cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "macos")]
    macos::register_main_window(cc);
    #[cfg(target_os = "windows")]
    windows::register_main_window(cc);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = cc;
}

/// Returns true if the application currently has OS focus/activation.
#[cfg(test)]
#[must_use]
pub(crate) fn is_app_active() -> bool {
    is_app_active_state().unwrap_or(false)
}

/// Returns `Some(true)` if this application is currently active at the OS/WM level,
/// `Some(false)` if another application is active, or `None` if the platform/session
/// cannot determine active-window ownership (e.g. pure Wayland without X11).
#[must_use]
#[cfg_attr(
    any(target_os = "macos", target_os = "windows"),
    allow(clippy::unnecessary_wraps)
)]
pub(crate) fn is_app_active_state() -> Option<bool> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        Some(backend::is_active())
    }
    #[cfg(target_os = "linux")]
    {
        backend::is_active()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Result of resolving a punctuation character (e.g. `'\\'`, `'['`, `';'`) to a
/// `global_hotkey::hotkey::Code` on the active OS keyboard layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) enum PunctuationKeyResolution {
    /// Resolved to a layout-specific key code (e.g. `Code::IntlBackslash` for `\` on ISO QWERTY).
    Resolved(global_hotkey::hotkey::Code),
    /// The character requires `AltGr` (`Ctrl+Alt`) on the active layout (e.g. `\` on French AZERTY),
    /// so it cannot be bound as a standalone global hotkey key.
    RequiresAltGr,
    /// The key maps to a Windows virtual key (such as `VK_OEM_8`, e.g. `!` on French AZERTY)
    /// that `global-hotkey` cannot register on Windows.
    UnsupportedKey,
    /// No layout override available or needed; use the default US-QWERTY mapping.
    Default,
}

/// Decodes the packed `i16` returned by Win32 `VkKeyScanExW` into a layout-aware
/// `global_hotkey::hotkey::Code` (or `RequiresAltGr` when both Ctrl and Alt are needed).
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn decode_windows_vk_key_scan(packed: i16) -> PunctuationKeyResolution {
    if packed == -1 {
        return PunctuationKeyResolution::Default;
    }
    let raw = u16::from_ne_bytes(packed.to_ne_bytes());
    let vk = raw & 0x00FF;
    let shift_state = (raw >> 8) & 0x00FF;
    // Bit 1 = Ctrl (0x02), Bit 2 = Alt (0x04); both set indicates AltGr.
    if (shift_state & 0x06) == 0x06 {
        return PunctuationKeyResolution::RequiresAltGr;
    }
    let code = match vk {
        0x30 => global_hotkey::hotkey::Code::Digit0,
        0x31 => global_hotkey::hotkey::Code::Digit1,
        0x32 => global_hotkey::hotkey::Code::Digit2,
        0x33 => global_hotkey::hotkey::Code::Digit3,
        0x34 => global_hotkey::hotkey::Code::Digit4,
        0x35 => global_hotkey::hotkey::Code::Digit5,
        0x36 => global_hotkey::hotkey::Code::Digit6,
        0x37 => global_hotkey::hotkey::Code::Digit7,
        0x38 => global_hotkey::hotkey::Code::Digit8,
        0x39 => global_hotkey::hotkey::Code::Digit9,
        0xBA => global_hotkey::hotkey::Code::Semicolon, // VK_OEM_1
        0xBB => global_hotkey::hotkey::Code::Equal,     // VK_OEM_PLUS
        0xBC => global_hotkey::hotkey::Code::Comma,     // VK_OEM_COMMA
        0xBD => global_hotkey::hotkey::Code::Minus,     // VK_OEM_MINUS
        0xBE => global_hotkey::hotkey::Code::Period,    // VK_OEM_PERIOD
        0xBF => global_hotkey::hotkey::Code::Slash,     // VK_OEM_2
        0xC0 => global_hotkey::hotkey::Code::Backquote, // VK_OEM_3
        0xDB => global_hotkey::hotkey::Code::BracketLeft, // VK_OEM_4
        0xDC => global_hotkey::hotkey::Code::Backslash, // VK_OEM_5
        0xDD => global_hotkey::hotkey::Code::BracketRight, // VK_OEM_6
        0xDE => global_hotkey::hotkey::Code::Quote,     // VK_OEM_7
        0xDF => return PunctuationKeyResolution::UnsupportedKey, // VK_OEM_8 (not supported by global-hotkey)
        0xE2 => global_hotkey::hotkey::Code::IntlBackslash,      // VK_OEM_102
        _ => return PunctuationKeyResolution::Default,
    };
    PunctuationKeyResolution::Resolved(code)
}

/// Resolves a punctuation character against the active Windows keyboard layout so
/// `RegisterHotKey` binds the physical key that actually produces `ch` on non-US/ISO layouts.
#[must_use]
pub(crate) fn resolve_punctuation_key(ch: char) -> PunctuationKeyResolution {
    #[cfg(target_os = "windows")]
    {
        windows::resolve_punctuation_key(ch)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = ch;
        PunctuationKeyResolution::Default
    }
}

/// Maps an OEM/punctuation `Code` to its Windows `VK_*` and US-QWERTY default unshifted char.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) const fn code_to_windows_oem_vk(
    code: global_hotkey::hotkey::Code,
) -> Option<(u32, char)> {
    use global_hotkey::hotkey::Code;
    match code {
        Code::Semicolon => Some((0xBA, ';')),      // VK_OEM_1
        Code::Equal => Some((0xBB, '=')),          // VK_OEM_PLUS
        Code::Comma => Some((0xBC, ',')),          // VK_OEM_COMMA
        Code::Minus => Some((0xBD, '-')),          // VK_OEM_MINUS
        Code::Period => Some((0xBE, '.')),         // VK_OEM_PERIOD
        Code::Slash => Some((0xBF, '/')),          // VK_OEM_2
        Code::Backquote => Some((0xC0, '`')),      // VK_OEM_3
        Code::BracketLeft => Some((0xDB, '[')),    // VK_OEM_4
        Code::Backslash => Some((0xDC, '\\')),     // VK_OEM_5
        Code::BracketRight => Some((0xDD, ']')),   // VK_OEM_6
        Code::Quote => Some((0xDE, '\'')),         // VK_OEM_7
        Code::IntlBackslash => Some((0xE2, '\\')), // VK_OEM_102
        _ => None,
    }
}

/// Decodes the `u32` returned by Win32 `MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl)` into
/// a displayable keycap label when it differs from the US-QWERTY default character.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn decode_windows_vk_to_char(raw: u32, us_default: char) -> Option<String> {
    // High bit (0x8000_0000) flags a dead key; the lower bits hold the base UTF-16 code unit.
    let code_point = raw & 0x7FFF_FFFF;
    if code_point == 0 {
        return None;
    }
    let ch = char::from_u32(code_point)?;
    if ch.is_control() || ch.is_whitespace() {
        return None;
    }
    if ch == us_default {
        return None;
    }
    if ch == '+' {
        // '+' is the hotkey delimiter; use the canonical token name so it round-trips safely.
        return Some("Plus".to_string());
    }
    Some(ch.to_string())
}

/// Returns the actual printed keycap character for an OEM/punctuation `Code` on the active
/// Windows keyboard layout when it differs from US-QWERTY (e.g. `*`, `ù`, `$`, `²`), so
/// hotkey badges match the user's physical keyboard instead of hardcoded guesses.
#[must_use]
pub(crate) fn layout_keycap_label(code: global_hotkey::hotkey::Code) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows::layout_keycap_label(code)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = code;
        None
    }
}

/// Resolves a Windows hardware scan code (from `egui::Event::Key::physical_key`) to its
/// actual unshifted printed keycap character when it differs from `us_default`.
///
/// Used during hotkey recording when `egui` falls back to `physical_key` for keys without
/// a dedicated `egui::Key` variant (e.g. `*` on French AZERTY, which arrives as `Key::Backslash`).
#[must_use]
pub(crate) fn layout_scancode_keycap_label(scancode: u32, us_default: char) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows::layout_scancode_keycap_label(scancode, us_default)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scancode, us_default);
        None
    }
}

/// Returns `true` on Windows when the current keyboard layout produces `ù` for the
/// physical key in the US `Quote` position (French/Belgian AZERTY layouts).
#[must_use]
pub(crate) fn quote_key_is_ugrave() -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::quote_key_is_ugrave()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Returns `true` when the platform requires explicit OS Accessibility permission for
/// simulated auto-paste keystrokes and that permission has not yet been granted (macOS).
#[must_use]
pub(crate) fn auto_paste_permission_missing() -> bool {
    #[cfg(target_os = "macos")]
    {
        !macos::is_trusted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Returns `true` if the platform natively supports extracting text from images (Image OCR).
/// Supported on macOS (Apple Vision framework) and Windows 10/11 (`WinRT` `Windows.Media.Ocr`).
#[must_use]
pub(crate) fn supports_image_ocr() -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        backend::supports_image_ocr()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Extracts plain text from PNG-encoded image bytes using the platform's native OCR framework.
///
/// # Errors
/// Returns an error message if OCR is unsupported on the platform, if the image cannot
/// be decoded, or if OCR processing fails.
pub(crate) fn extract_text_from_png(png_bytes: &[u8]) -> Result<String, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        backend::extract_text_from_png(png_bytes)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = png_bytes;
        Err("Image OCR is only supported on macOS and Windows".to_string())
    }
}

/// Best-effort identity of the application that produced the current clipboard content.
///
/// `name` is a short human-readable label (bundle display name, exe basename, or `WM_CLASS`);
/// `id` is a stable identifier (bundle id, exe basename, `WM_CLASS`) used for self-detection
/// and search. Persisted in the encrypted vault; never logged in release builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceApp {
    pub(crate) name: String,
    pub(crate) id: String,
}

/// Returns the application that owns the current clipboard content, or that was frontmost
/// when the change was observed. Best-effort: returns `None` when the OS cannot tell
/// (e.g. Wayland, missing clipboard owner, query denied). Never blocks on errors.
#[must_use]
pub(crate) fn clipboard_source_app() -> Option<SourceApp> {
    backend::clipboard_source_app()
}

/// Returns this app's own stable source id, used to recognize (and hide) self-copies.
#[must_use]
pub(crate) fn own_source_app_id() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        backend::own_source_app_id()
    }
    #[cfg(target_os = "windows")]
    {
        std::env::current_exe()
            .ok()?
            .file_name()?
            .to_str()
            .map(str::to_ascii_lowercase)
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::env::current_exe()
            .ok()?
            .file_stem()?
            .to_str()
            .map(str::to_string)
    }
}

/// Prompts the user for OS Accessibility permission required by auto-paste (macOS).
pub(crate) fn prompt_auto_paste_permission() {
    #[cfg(target_os = "macos")]
    macos::prompt_permission();
}

/// Opens the OS system settings pane for Accessibility permissions (macOS).
pub(crate) fn open_auto_paste_permission_settings() {
    #[cfg(target_os = "macos")]
    macos::open_accessibility_settings();
}

/// Applies native window chrome styling (dark/light title bar, matching backdrop color,
/// and Windows 11 rounded corners) where supported (Windows DWM and macOS `NSWindow`).
pub(crate) fn set_title_bar_dark_mode(is_dark: bool) {
    #[cfg(target_os = "windows")]
    {
        windows::set_title_bar_dark_mode(is_dark);
    }
    #[cfg(target_os = "macos")]
    {
        macos::set_title_bar_dark_mode(is_dark);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = is_dark;
    }
}

/// Decodes a Windows DWM `AccentColor` `REG_DWORD` (`0xAABBGGRR`) into `(r, g, b)`.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) const fn parse_dwm_accent_abgr(abgr: u32) -> (u8, u8, u8) {
    (
        (abgr & 0xFF) as u8,
        ((abgr >> 8) & 0xFF) as u8,
        ((abgr >> 16) & 0xFF) as u8,
    )
}

/// Encodes `(r, g, b)` into a Win32 `COLORREF` (`0x00BBGGRR`) for `DwmSetWindowAttribute`.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) const fn rgb_to_win32_colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Reads the live OS accent color as `(r, g, b)` when supported
/// (macOS `NSColor.controlAccentColor`, Windows `HKCU\...\DWM\AccentColor`).
#[must_use]
pub(crate) fn system_accent_color() -> Option<(u8, u8, u8)> {
    #[cfg(target_os = "macos")]
    {
        macos::system_accent_color()
    }
    #[cfg(target_os = "windows")]
    {
        windows::system_accent_color()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Displays a native OS error dialog on startup failure where supported (Windows `MessageBoxW`).
pub(crate) fn show_startup_error_dialog(message: &str) {
    #[cfg(target_os = "windows")]
    windows::show_error_dialog(message);
    #[cfg(not(target_os = "windows"))]
    let _ = message;
}

#[cfg_attr(
    not(any(all(target_os = "windows", not(debug_assertions)), test)),
    allow(dead_code)
)]
fn format_panic_error_dialog_message(summary: &str, log_path: Option<&std::path::Path>) -> String {
    let display_path = log_path.map_or_else(
        || "%LOCALAPPDATA%\\cipherclipboard\\app.log".to_string(),
        |path| resolve_user_visible_path(path).display().to_string(),
    );
    format!(
        "CipherClipboard encountered an unexpected error and must close.\n\n\
         {summary}\n\n\
         Diagnostics were written to {display_path}."
    )
}

/// Displays a native OS crash dialog inside the panic hook on release builds where supported (Windows).
pub(crate) fn show_panic_error_dialog(summary: &str) {
    #[cfg(all(target_os = "windows", not(debug_assertions)))]
    windows::show_error_dialog(&format_panic_error_dialog_message(
        summary,
        crate::logging::log_file_path(),
    ));
    #[cfg(not(all(target_os = "windows", not(debug_assertions))))]
    let _ = summary;
}

/// Attempts to bring an already-running `CipherClipboard` instance to the foreground.
pub(crate) fn activate_existing_instance(pid: Option<u32>) {
    #[cfg(target_os = "windows")]
    {
        let _ = windows::activate_existing_instance(pid);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = pid;
}

/// Applies platform-specific window chrome options to the root `egui::ViewportBuilder`
/// (macOS full-size content view with hidden titlebar).
#[must_use]
pub(crate) fn configure_viewport_chrome(
    viewport: eframe::egui::ViewportBuilder,
) -> eframe::egui::ViewportBuilder {
    #[cfg(target_os = "macos")]
    {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        viewport
    }
}

/// Returns the platform-appropriate `wgpu` backend set when `WGPU_BACKEND` is not set.
///
/// On Windows, `wgpu::Backends::PRIMARY` tries Vulkan before Direct3D 12; several Windows
/// Vulkan drivers (notably Intel iGPU Vulkan) flicker the window on every repaint (such as
/// mouse movement). Defaulting to `DX12` on Windows avoids Vulkan swapchain flicker while
/// still allowing `WGPU_BACKEND` overrides.
#[must_use]
const fn default_wgpu_backends() -> eframe::wgpu::Backends {
    #[cfg(target_os = "windows")]
    {
        eframe::wgpu::Backends::DX12
    }
    #[cfg(not(target_os = "windows"))]
    {
        eframe::wgpu::Backends::PRIMARY.union(eframe::wgpu::Backends::GL)
    }
}

/// Builds the `eframe` `wgpu` configuration tailored for a lightweight 2D desktop utility.
///
/// Prefers `LowPower` (the integrated GPU driving the display) across platforms to avoid
/// hybrid-GPU cross-adapter DWM presentation flicker and unnecessary discrete GPU wakeups,
/// and prefers `DX12` on Windows unless overridden via `WGPU_BACKEND` / `WGPU_POWER_PREF`.
///
/// Uses `SurfaceConfig::LOW_LATENCY` (`desired_maximum_frame_latency = 1`) because this app
/// does almost no extra GPU work; the default high-throughput config queues two frames, which
/// adds a frame of input-to-photon latency to every hotkey summon and keypress.
#[must_use]
pub(crate) fn configure_wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut config = eframe::egui_wgpu::WgpuConfiguration::default()
        .with_surface_config(eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY);
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = config.wgpu_setup {
        create_new.instance_descriptor.backends =
            eframe::wgpu::Backends::from_env().unwrap_or_else(default_wgpu_backends);
        create_new.power_preference = eframe::wgpu::PowerPreference::from_env()
            .unwrap_or(eframe::wgpu::PowerPreference::LowPower);
    }
    config
}

/// Returns `true` if `eframe::App::on_exit` must terminate the process immediately after
/// deterministic resource cleanup to avoid `AppKit` Touch Bar KVO teardown crashes (macOS).
#[must_use]
pub(crate) const fn requires_immediate_exit_on_quit() -> bool {
    cfg!(target_os = "macos")
}

/// Returns `true` when the `Cmd` / `Super` modifier should be recorded in custom hotkeys
/// from `egui::Modifiers` (macOS `mac_cmd` / `command`).
#[must_use]
pub(crate) const fn has_recorded_command_modifier(modifiers: eframe::egui::Modifiers) -> bool {
    cfg!(target_os = "macos") && (modifiers.mac_cmd || modifiers.command)
}

/// Selects a platform-specific constant at compile time (`macos`, `windows`, or `other`).
#[must_use]
pub(crate) const fn platform_select<T: Copy>(macos: T, windows: T, other: T) -> T {
    let _ = (macos, windows, other);
    #[cfg(target_os = "macos")]
    {
        macos
    }
    #[cfg(target_os = "windows")]
    {
        windows
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        other
    }
}

/// Platform-specific guidance for locating the `SQLCipher` encryption key in the OS keyring.
pub(crate) const KEYRING_RECOVERY_HINT: &str = platform_select(
    "Key (sensitive): Keychain Access or `security find-generic-password -s cipherclipboard -a db_encryption_key -w`",
    "Key (sensitive): Credential Manager → Windows Credentials → service `cipherclipboard`, account `db_encryption_key`",
    "Key (sensitive): Secret Service/Seahorse or `secret-tool lookup service cipherclipboard username db_encryption_key`",
);

/// Human-readable name of the primary shortcut modifier key (`Cmd` on macOS, `Ctrl` elsewhere).
pub(crate) const PRIMARY_MODIFIER_NAME: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

/// Human-readable name of the OS `Meta` / `Super` modifier key (`Cmd` on macOS, `Win` elsewhere).
pub(crate) const META_MODIFIER_NAME: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Win"
};

/// Re-entrancy guard set while `paste-next-worker` is injecting synthetic paste keystrokes,
/// so the global hotkey listener ignores any self-triggered Paste Next events.
static PASTE_NEXT_IN_FLIGHT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Returns `true` while `paste-next-worker` is simulating a paste keystroke.
#[must_use]
pub(crate) fn is_paste_next_in_flight() -> bool {
    PASTE_NEXT_IN_FLIGHT.load(std::sync::atomic::Ordering::Acquire)
}

/// Sets or clears the `PASTE_NEXT_IN_FLIGHT` re-entrancy guard.
pub(crate) fn set_paste_next_in_flight(in_flight: bool) {
    PASTE_NEXT_IN_FLIGHT.store(in_flight, std::sync::atomic::Ordering::Release);
}

/// Returns the platform default for `hide_on_blur` (`false` on Windows where clicking outside
/// while interacting with the taskbar/tray is common, `true` elsewhere).
#[must_use]
pub(crate) const fn default_hide_on_blur() -> bool {
    !cfg!(target_os = "windows")
}

/// Returns the platform default for `minimize_to_taskbar` (`true` on Windows so
/// the app remains reachable via Taskbar & Alt+Tab by default, `false` elsewhere).
#[must_use]
pub(crate) const fn default_minimize_to_taskbar() -> bool {
    cfg!(target_os = "windows")
}

/// Returns true if the current platform supports minimizing to the taskbar/Alt+Tab on dismiss.
#[must_use]
pub(crate) const fn supports_minimize_to_taskbar() -> bool {
    cfg!(target_os = "windows")
}

/// Pure decision helper for whether window dismissal should minimize rather than hide.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[must_use]
pub(crate) const fn should_minimize_on_hide(
    has_live_tray: bool,
    minimize_to_taskbar: bool,
) -> bool {
    minimize_to_taskbar || !has_live_tray
}

/// Returns the user-facing navigation hint displayed in the bottom bar.
#[must_use]
pub(crate) const fn navigation_hint_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "↑/↓ or Tab • Enter • Cmd+1..9 • Esc"
    } else {
        "↑/↓ or Tab • Enter • Ctrl+1..9 • Esc"
    }
}

/// Returns the tooltip for the header Quit button.
#[must_use]
#[allow(dead_code)]
pub(crate) const fn quit_shortcut_tooltip() -> &'static str {
    if cfg!(target_os = "macos") {
        "Quit CipherClipboard (Cmd+Q)"
    } else {
        "Quit CipherClipboard (Ctrl+Q)"
    }
}

/// Returns the tooltip for the header "+ Secret" button.
#[must_use]
pub(crate) const fn new_secret_shortcut_tooltip() -> &'static str {
    if cfg!(target_os = "macos") {
        "New pinned secret (Cmd+N)"
    } else {
        "New pinned secret (Ctrl+Shift+N)"
    }
}

/// Consumes the platform's New Secret shortcut (`Cmd+N` on macOS, `Ctrl+Shift+N` elsewhere).
#[must_use]
pub(crate) fn consume_new_secret_shortcut(input: &mut eframe::egui::InputState) -> bool {
    if cfg!(target_os = "macos") {
        input.consume_key(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::N)
    } else {
        input.consume_key(
            eframe::egui::Modifiers::CTRL | eframe::egui::Modifiers::SHIFT,
            eframe::egui::Key::N,
        )
    }
}

/// Formats an item quick-copy shortcut badge (e.g. `Cmd+1` on macOS, `Ctrl+1` elsewhere).
#[must_use]
pub(crate) fn format_item_shortcut(num: usize) -> String {
    format!("{PRIMARY_MODIFIER_NAME}+{num}")
}

/// Returns `true` when the platform's primary shortcut modifier is pressed in `egui`.
#[must_use]
pub(crate) const fn is_primary_shortcut_modifier(modifiers: eframe::egui::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.command
    } else {
        modifiers.ctrl
    }
}

/// Builds candidate font paths under the Windows `Fonts` directory.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn windows_font_candidates(windir: Option<&str>) -> Vec<std::path::PathBuf> {
    let base = windir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows");
    let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
    ["segoeui.ttf", "seguisb.ttf", "arial.ttf"]
        .into_iter()
        .map(|name| fonts_dir.join(name))
        .collect()
}

/// Builds candidate symbol/emoji fallback font paths under the Windows `Fonts` directory.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn windows_symbol_font_candidates(windir: Option<&str>) -> Vec<std::path::PathBuf> {
    let base = windir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows");
    let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
    ["seguisym.ttf", "seguiemj.ttf"]
        .into_iter()
        .map(|name| fonts_dir.join(name))
        .collect()
}

/// Returns candidate paths for native system UI fonts on the current platform
/// (San Francisco on macOS, Segoe UI on Windows, `DejaVu` Sans on Linux).
#[must_use]
pub(crate) fn system_font_candidates() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        [
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/SFNSText.ttf",
            "/System/Library/Fonts/SFCompact.ttf",
            "/System/Library/Fonts/HelveticaNeue.ttc",
            "/System/Library/Fonts/Helvetica.ttc",
            "/Library/Fonts/Arial.ttf",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        windows_font_candidates(windir.as_deref())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
}

/// Builds candidate monospace font paths under the Windows `Fonts` directory.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn windows_mono_font_candidates(windir: Option<&str>) -> Vec<std::path::PathBuf> {
    let base = windir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows");
    let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
    [
        "CascadiaMono.ttf",
        "CascadiaCode.ttf",
        "consola.ttf",
        "lucon.ttf",
    ]
    .into_iter()
    .map(|name| fonts_dir.join(name))
    .collect()
}

/// Returns candidate paths for native system monospace fonts on the current platform
/// (`SF Mono`/`Menlo` on macOS, `Cascadia Mono`/`Consolas` on Windows, `JetBrains Mono`/`DejaVu Sans Mono` on Linux).
#[must_use]
pub(crate) fn system_mono_font_candidates() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        [
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/Monaco.ttf",
            "/System/Library/Fonts/Courier.ttc",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        windows_mono_font_candidates(windir.as_deref())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        [
            "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
}

/// Returns secondary symbol/emoji fallback font paths for the current platform.
#[must_use]
pub(crate) fn system_symbol_font_candidates() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        windows_symbol_font_candidates(windir.as_deref())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Platform-tuned scale factor applied to the primary system UI font.
///
/// On Windows, `egui`'s unhinted `ab_glyph` rasterizer renders `segoeui.ttf` slightly
/// thinner than DirectWrite/ClearType at 100%–125% scaling; a modest 4% optical bump
/// improves legibility without changing the overall layout geometry.
#[must_use]
pub(crate) const fn system_font_scale() -> f32 {
    #[cfg(target_os = "windows")]
    {
        1.04
    }
    #[cfg(not(target_os = "windows"))]
    {
        1.0
    }
}

use crate::logging::log_message;

/// Returns a monotonic OS clipboard change counter when supported by the platform
/// (macOS `NSPasteboard.changeCount`, Windows `GetClipboardSequenceNumber`), allowing
/// the monitor thread to skip reading/copying unchanged clipboard payloads.
#[must_use]
pub(crate) fn clipboard_change_token() -> Option<u64> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        backend::clipboard_change_token()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Outcome of probing the OS clipboard for a native copied-file list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) enum ClipboardFilesRead {
    /// No native file-list clipboard format is currently present.
    NotAvailable,
    /// Clipboard is transiently locked by another process; retry on next tick.
    Occupied,
    /// A native file-list format was present and decoded into canonical `file://` URLs.
    Files(Vec<String>),
    /// A native file-list format was present, but was malformed, used an unsupported scheme,
    /// or exceeded count/byte limits. Callers must not fall through to text capture.
    Rejected,
}

/// Reads the native copied-files list from the OS clipboard, if present.
///
/// Supported on macOS (`NSPasteboard` file URLs) and Windows (`CF_HDROP`).
/// Returns [`ClipboardFilesRead::NotAvailable`] on platforms without v1 file-list support.
#[must_use]
pub(crate) fn read_clipboard_files() -> ClipboardFilesRead {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        backend::read_clipboard_files()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        ClipboardFilesRead::NotAvailable
    }
}

/// Brief Windows-only settle window after our own clipboard writes so RDP
/// clipboard redirection can read the payload without monitor contention.
#[cfg(target_os = "windows")]
const SELF_WRITE_MONITOR_SETTLE_MS: u64 = 350;

#[cfg(target_os = "windows")]
static SELF_WRITE_EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
#[cfg(target_os = "windows")]
static LAST_SELF_WRITE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "windows")]
fn monotonic_ms_since_epoch() -> u64 {
    let epoch = SELF_WRITE_EPOCH.get_or_init(std::time::Instant::now);
    u64::try_from(epoch.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .saturating_add(1)
}

/// Records that `CipherClipboard` just wrote to the OS clipboard so the background
/// monitor yields briefly instead of racing Windows clipboard redirectors.
pub(crate) fn record_self_clipboard_write() {
    #[cfg(target_os = "windows")]
    {
        LAST_SELF_WRITE_MS.store(
            monotonic_ms_since_epoch(),
            std::sync::atomic::Ordering::Release,
        );
    }
}

/// Returns `true` while inside the short post-write settle window.
#[must_use]
pub(crate) fn in_self_clipboard_write_settle_window() -> bool {
    #[cfg(target_os = "windows")]
    {
        let last = LAST_SELF_WRITE_MS.load(std::sync::atomic::Ordering::Acquire);
        if last == 0 {
            return false;
        }
        monotonic_ms_since_epoch().saturating_sub(last) < SELF_WRITE_MONITOR_SETTLE_MS
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Writes canonical `file://` URLs back to the OS clipboard using the platform's native
/// copied-files representation (always with copy semantics, never cut/move).
///
/// # Errors
/// Returns an error string if validation fails, the platform is unsupported, or the OS
/// clipboard rejects the write. Never includes file paths in the error message.
pub(crate) fn write_clipboard_files(file_urls: &[String]) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    let res = backend::write_clipboard_files(file_urls);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let res = {
        let _ = file_urls;
        Err("File clipboard replay is not supported on this platform.".to_string())
    };
    if res.is_ok() {
        record_self_clipboard_write();
    }
    res
}

/// Result of attempting to read Unicode text from the OS clipboard.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ClipboardTextRead {
    /// Text payload decoded from the clipboard.
    Text(String),
    /// Clipboard does not currently advertise text (or payload is empty/oversized).
    NotAvailable,
    /// Clipboard is transiently busy or a delayed-render provider (such as RDP `mstsc.exe`)
    /// has not finished rendering the advertised text yet; caller should retry on the next tick.
    Occupied,
}

/// Reads Unicode text using the platform's clipboard backend.
///
/// Windows pre-checks `CF_UNICODETEXT`, opens the clipboard with our registered main window
/// HWND so RDP delayed-rendering providers (`mstsc.exe`) see a real requester window, and
/// surfaces transient delayed-render failures as [`ClipboardTextRead::Occupied`] for retry.
#[cfg_attr(target_os = "windows", allow(clippy::needless_pass_by_ref_mut))]
pub(crate) fn read_clipboard_text(clipboard: &mut arboard::Clipboard) -> ClipboardTextRead {
    #[cfg(target_os = "windows")]
    {
        let _ = clipboard;
        backend::read_clipboard_text()
    }
    #[cfg(not(target_os = "windows"))]
    {
        match clipboard.get_text() {
            Ok(text) => ClipboardTextRead::Text(text),
            Err(arboard::Error::ClipboardOccupied) => ClipboardTextRead::Occupied,
            Err(_) => ClipboardTextRead::NotAvailable,
        }
    }
}

/// Logs metadata-only diagnostics (format flags, format count, owner PID — never clipboard
/// contents) when a clipboard change event yields no captured payload.
pub(crate) fn log_clipboard_unhandled_diagnostics(change_token: Option<u64>) {
    #[cfg(target_os = "windows")]
    backend::log_clipboard_unhandled_diagnostics(change_token);
    #[cfg(not(target_os = "windows"))]
    let _ = change_token;
}

/// Writes text using the platform's clipboard backend.
///
/// Windows uses the application's owning HWND so clipboard redirection
/// providers such as RDP can observe the update; other platforms retain
/// `arboard`'s cross-platform writer.
#[cfg_attr(target_os = "windows", allow(clippy::needless_pass_by_ref_mut))]
pub(crate) fn write_clipboard_text(
    clipboard: &mut arboard::Clipboard,
    text: &str,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let res = {
        let _ = clipboard;
        backend::write_clipboard_text(text)
    };
    #[cfg(not(target_os = "windows"))]
    let res = clipboard
        .set_text(text.to_owned())
        .map_err(|error| error.to_string());
    if res.is_ok() {
        record_self_clipboard_write();
    }
    res
}

/// Clears the clipboard using the platform's native writer where needed.
#[cfg_attr(target_os = "windows", allow(clippy::needless_pass_by_ref_mut))]
pub(crate) fn clear_clipboard(clipboard: &mut arboard::Clipboard) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let res = {
        let _ = clipboard;
        backend::clear_clipboard()
    };
    #[cfg(not(target_os = "windows"))]
    let res = clipboard.clear().map_err(|error| error.to_string());
    if res.is_ok() {
        record_self_clipboard_write();
    }
    res
}

/// Writes an RGBA image using the platform's clipboard backend.
///
/// Windows publishes both registered `"PNG"` (preserving full alpha transparency)
/// and `CF_DIB` (universal fallback) under the app's owning HWND so RDP clipboard
/// redirection observes the update; other platforms retain `arboard`'s writer.
#[cfg_attr(target_os = "windows", allow(clippy::needless_pass_by_ref_mut))]
pub(crate) fn write_clipboard_image(
    clipboard: &mut arboard::Clipboard,
    width: usize,
    height: usize,
    rgba: &[u8],
    png_bytes: Option<&[u8]>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let res = {
        let _ = clipboard;
        backend::write_clipboard_image(width, height, rgba, png_bytes)
    };
    #[cfg(not(target_os = "windows"))]
    let res = {
        let _ = png_bytes;
        clipboard
            .set_image(arboard::ImageData {
                width,
                height,
                bytes: std::borrow::Cow::Borrowed(rgba),
            })
            .map_err(|error| error.to_string())
    };
    if res.is_ok() {
        record_self_clipboard_write();
    }
    res
}

/// Outcome of inspecting OS concealed/privacy clipboard markers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConcealedCheck {
    /// No concealed marker is active on the current clipboard.
    NotConcealed,
    /// A concealed marker is active and the clipboard item should be skipped.
    Skip { reason: String },
    /// A concealed marker is active, but the clipboard owner is a known Remote Desktop
    /// client and `allow_rdp_concealed` is enabled.
    #[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
    AllowRdp { reason: String },
}

/// Checks if the current clipboard content is marked as concealed or transient
/// by password managers (e.g. 1Password, Bitwarden, `KeePass`, `KeePassXC`, macOS Keychain).
#[cfg(test)]
#[must_use]
pub(crate) fn is_clipboard_concealed() -> bool {
    matches!(
        check_clipboard_concealed(false),
        ConcealedCheck::Skip { .. }
    )
}

/// Inspects OS concealed/privacy clipboard markers, optionally exempting known Remote
/// Desktop clients on Windows when `allow_rdp_concealed` is enabled.
#[must_use]
pub(crate) fn check_clipboard_concealed(allow_rdp_concealed: bool) -> ConcealedCheck {
    #[cfg(target_os = "windows")]
    {
        windows::check_clipboard_concealed(allow_rdp_concealed)
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let _ = allow_rdp_concealed;
        if backend::is_clipboard_concealed() {
            ConcealedCheck::Skip {
                reason: "os concealed marker".to_string(),
            }
        } else {
            ConcealedCheck::NotConcealed
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = allow_rdp_concealed;
        ConcealedCheck::NotConcealed
    }
}

/// Whether this platform exposes the Remote Desktop concealed-marker exemption setting.
#[must_use]
pub(crate) const fn rdp_concealed_exemption_supported() -> bool {
    cfg!(target_os = "windows")
}

/// Checks if the current OS clipboard advertises native Microsoft Excel formats
/// (`XML Spreadsheet` / `Biff12` / `Biff8` on Windows; `com.microsoft.Excel.*` /
/// `org.openxmlformats.spreadsheetml.sheet` on macOS).
///
/// Used at capture time so single-column or single-cell Excel copies are recognized
/// as spreadsheet data without reading heavy binary spreadsheet payloads.
#[must_use]
pub(crate) fn is_clipboard_excel() -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        backend::is_clipboard_excel()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

/// Windows clipboard formats whose presence identifies native Microsoft Excel data.
#[cfg(target_os = "windows")]
pub(crate) const WINDOWS_EXCEL_DETECT_FORMATS: [&str; 3] = ["XML Spreadsheet", "Biff12", "Biff8"];

/// Which half of the concealed-clipboard contract a platform can honor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConcealedMarkerSupport {
    /// Incoming markers are detected and outgoing secrets are marked natively.
    DetectAndEmit,
    /// Incoming markers are detected, but outgoing secrets cannot be marked natively.
    DetectOnly,
}

/// Returns the platform's concealed-marker capability.
#[must_use]
pub(crate) const fn concealed_marker_support() -> ConcealedMarkerSupport {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        ConcealedMarkerSupport::DetectAndEmit
    } else {
        ConcealedMarkerSupport::DetectOnly
    }
}

/// Returns a user-facing explanation when native marker emission is unavailable.
#[must_use]
pub(crate) const fn concealed_marker_limitation() -> Option<&'static str> {
    match concealed_marker_support() {
        ConcealedMarkerSupport::DetectAndEmit => None,
        ConcealedMarkerSupport::DetectOnly => Some(
            "Concealed clipboard items from other apps are detected, but this platform cannot advertise the same marker for secrets CipherClipboard copies. Copied secrets are still masked and auto-cleared.",
        ),
    }
}

/// Windows clipboard formats whose presence marks incoming content as concealed.
#[cfg(any(target_os = "windows", test))]
pub(crate) const WINDOWS_CONCEALED_DETECT_FORMATS: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
    "CanIncludeInClipboardHistory",
];

/// Windows clipboard formats emitted to mark outgoing secrets as concealed.
#[cfg(any(target_os = "windows", test))]
pub(crate) const WINDOWS_CONCEALED_EMIT_FORMATS: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "CanIncludeInClipboardHistory",
    "CanUploadClipboardContentToCloud",
];

/// Known Windows Remote Desktop / VDI client executable names (lowercase) whose redirected
/// clipboard items routinely carry Windows exclusion markers to suppress Cloud Clipboard
/// and `Win+V` history sync loops.
#[cfg(any(target_os = "windows", test))]
pub(crate) const WINDOWS_RDP_CLIENT_EXES: &[&str] = &[
    "mstsc.exe",
    "msrdc.exe",
    "windowsapp.exe",
    "rdpclip.exe",
    "wfica32.exe",
    "cdviewer.exe",
    "vmware-view.exe",
    "vmware-remotemks.exe",
    "remotedesktopmanager.exe",
    "remotedesktopmanager64.exe",
    "mremoteng.exe",
    "royalts.exe",
    "rustdesk.exe",
    "anydesk.exe",
    "teamviewer.exe",
    "parsec.exe",
];

/// Extracts the executable filename (basename) from a Windows or POSIX image path.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn extract_exe_basename(image_path: &str) -> Option<&str> {
    image_path
        .rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty())
}

/// Returns `true` if `exe_name` matches a known Windows Remote Desktop / VDI client.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn is_windows_rdp_client_exe(exe_name: &str) -> bool {
    WINDOWS_RDP_CLIENT_EXES
        .iter()
        .any(|candidate| exe_name.eq_ignore_ascii_case(candidate))
}

/// Pure incoming-marker decision shared by Windows FFI and host-agnostic tests.
#[cfg(any(target_os = "windows", test))]
pub(crate) const fn windows_concealed_detected(
    exclude_available: bool,
    ignore_available: bool,
    history_excluded: bool,
) -> bool {
    exclude_available || ignore_available || history_excluded
}

/// Active Windows concealed/exclusion clipboard marker flags.
#[cfg(any(target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WindowsConcealedMarkers {
    pub(crate) exclude: bool,
    pub(crate) ignore: bool,
    pub(crate) history_zero: bool,
}

/// Pure concealed-marker + RDP exemption decision shared by Windows FFI and host-agnostic tests.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_concealed_decision(
    markers: WindowsConcealedMarkers,
    owner_exe: Option<&str>,
    allow_rdp_concealed: bool,
) -> ConcealedCheck {
    if !windows_concealed_detected(markers.exclude, markers.ignore, markers.history_zero) {
        return ConcealedCheck::NotConcealed;
    }

    let owner_label = owner_exe.unwrap_or("unknown");
    let reason = format!(
        "exclude={}, ignore={}, history_zero={}, owner={owner_label}",
        markers.exclude, markers.ignore, markers.history_zero
    );
    if allow_rdp_concealed && owner_exe.is_some_and(is_windows_rdp_client_exe) {
        ConcealedCheck::AllowRdp { reason }
    } else {
        ConcealedCheck::Skip { reason }
    }
}

/// Pure UIPI decision: an unqueryable or higher-integrity target must skip auto-paste.
#[cfg(any(target_os = "windows", test))]
pub(crate) const fn uipi_should_skip_paste(
    target_pid: u32,
    target_level: Option<u32>,
    self_level: u32,
) -> bool {
    if target_pid == 0 {
        return false;
    }
    match target_level {
        None => true,
        Some(level) => level > self_level,
    }
}

/// Attaches OS-native privacy/concealed markers to the current clipboard entry
/// so OS clipboard history, cloud sync, Universal Clipboard, and other clipboard
/// managers do not record or broadcast secrets copied by `CipherClipboard`.
pub(crate) fn mark_clipboard_concealed() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    backend::mark_clipboard_concealed();

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = concealed_marker_support();

    record_self_clipboard_write();
}

/// Hides the entire application at the OS level (macOS `[NSApp hide:]`).
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn hide_application() {
    #[cfg(target_os = "macos")]
    macos::hide_app();
}

/// Applies the platform-specific window dismissal policy when hiding the UI:
/// - On Windows, minimizes to taskbar if `minimize_to_taskbar` is enabled or if no live tray icon exists;
///   otherwise hides the viewport (`Visible(false)`) cleanly to the system tray.
/// - On macOS, invokes OS-level application hiding (`NSApp.hide`) while keeping the winit viewport
///   marked visible so `eframe` avoids the 100ms invisible-window repaint throttle and can render
///   a fresh Metal frame before unhiding.
/// - On Linux, hides the viewport (`Visible(false)`) and invokes OS-level application hiding.
pub(crate) fn hide_window_viewport(
    ctx: &eframe::egui::Context,
    has_live_tray: bool,
    minimize_to_taskbar: bool,
) {
    #[cfg(target_os = "windows")]
    {
        if should_minimize_on_hide(has_live_tray, minimize_to_taskbar) {
            if !has_live_tray && !minimize_to_taskbar {
                log_message(
                    "WARN",
                    "No live tray icon; minimizing to taskbar instead of hiding",
                );
            }
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Minimized(true));
        } else {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Visible(false));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (ctx, has_live_tray, minimize_to_taskbar);
        hide_application();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (has_live_tray, minimize_to_taskbar);
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Visible(false));
        hide_application();
    }
}

/// Wakes a hidden window immediately at the OS level when the Toggle Window hotkey fires,
/// before `eframe` processes `UserEvent::RequestRepaint`, bypassing its 100 ms
/// `INVISIBLE_WINDOW_REPAINT_INTERVAL` throttle for invisible/minimized windows (macOS and
/// Windows).
pub(crate) fn wake_hidden_window_for_hotkey() {
    #[cfg(target_os = "macos")]
    macos::wake_hidden_window_for_hotkey();
    #[cfg(target_os = "windows")]
    windows::wake_hidden_window_for_hotkey();
}

/// Whether `App::ui()` should avoid early-returning a blank frame when `hide_window()` runs
/// (macOS hides at the OS level via `NSApp.hide`, so preserving the last Metal drawable prevents
/// a blank-frame flash when unhiding).
#[must_use]
pub(crate) const fn preserve_surface_on_hide() -> bool {
    cfg!(target_os = "macos")
}

/// Checks whether the captured auto-paste target blocks simulated keystrokes (e.g. due to
/// Windows UIPI when the target runs elevated as Administrator) and returns a user-facing
/// warning toast message when blocked.
#[must_use]
pub(crate) fn auto_paste_blocked_warning() -> Option<&'static str> {
    #[cfg(target_os = "windows")]
    {
        if windows::target_is_elevated() {
            log_message(
                "WARN",
                "Auto-paste blocked: target app runs as Administrator",
            );
            return Some(
                "Auto-paste blocked: target app runs as Administrator. Paste manually (Ctrl+V).",
            );
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Unhides and orders the main window front at the OS level.
pub(crate) fn order_front_main_window() {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    backend::order_front_main_window();
}

/// Checks and clears any pending reopen requests triggered by OS events (e.g. Dock icon click, Windows second instance).
#[must_use]
pub(crate) fn take_reopen_requested() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::take_reopen_requested()
    }
    #[cfg(target_os = "windows")]
    {
        windows::take_reopen_requested()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Registers OS-level activation and reopen observers (e.g. macOS Dock click, Windows second-instance listener).
pub(crate) fn setup_reopen_observer() {
    #[cfg(target_os = "macos")]
    macos::setup_reopen_observer();
    #[cfg(target_os = "windows")]
    windows::setup_reopen_observer();
}

/// Removes the OS reopen observer to prevent leaks or deadlocks on app termination.
pub(crate) fn teardown_reopen_observer() {
    #[cfg(target_os = "macos")]
    macos::teardown_reopen_observer();
    #[cfg(target_os = "windows")]
    windows::teardown_reopen_observer();
}

/// Captures the current frontmost application/window before `CipherClipboard` gains focus.
pub(crate) fn capture_active_window() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    backend::capture_frontmost();
}

#[derive(Clone, Copy)]
struct PasteRequest {
    restore_focus: bool,
    auto_paste: bool,
    auto_paste_delay_ms: u64,
}

fn restore_focus_platform() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    backend::restore_focus();
}

/// Serializes synthetic paste sequences between `focus-paste-worker` and `paste-next-worker`
/// so their clipboard writes and keystrokes never interleave.
static PASTE_SIMULATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn simulate_paste_if_foreground() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        let _guard = PASTE_SIMULATION_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !backend::is_target_foreground() {
            log_message(
                "WARN",
                "Auto-paste skipped: captured target window/application is not in the foreground",
            );
            return;
        }
        #[cfg(target_os = "windows")]
        let _ = backend::simulate_paste();
        #[cfg(not(target_os = "windows"))]
        backend::simulate_paste();
    }
}

fn wait_for_modifiers_released(modifiers: global_hotkey::hotkey::Modifiers, timeout: Duration) {
    if modifiers.is_empty() {
        return;
    }
    let deadline = std::time::Instant::now() + timeout;
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    while backend::are_modifiers_held(modifiers) {
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = deadline;
}

fn simulate_paste_foreground(
    release_modifiers: global_hotkey::hotkey::Modifiers,
) -> Result<(), &'static str> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        backend::simulate_paste_foreground(release_modifiers)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = release_modifiers;
        Err("paste simulation unsupported on this platform")
    }
}

// The sender lives only in `PasteWorker`; shutdown drops it so both the `recv`
// and `recv_timeout` Disconnected arms below become reachable.
fn paste_worker_loop(rx: &std::sync::mpsc::Receiver<PasteRequest>) {
    let mut pending: Option<PasteRequest> = None;
    loop {
        let mut req = if let Some(r) = pending.take() {
            r
        } else {
            let Ok(r) = rx.recv() else {
                break;
            };
            r
        };
        // Coalesce any burst of queued requests, keeping only the latest.
        // A disconnected channel means shutdown already dropped the sender, so
        // do not begin new focus/paste side effects for this request.
        loop {
            match rx.try_recv() {
                Ok(newer) => req = newer,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }

        // If auto_paste is active, focus MUST be switched to the target application
        // so the simulated keystrokes are received by that application.
        if req.restore_focus || req.auto_paste {
            restore_focus_platform();
        }

        if req.auto_paste {
            // Give the OS window server time to switch key focus to the target
            // application before dispatching keystrokes. If a newer request arrives
            // during this window, supersede this paste immediately.
            match rx.recv_timeout(Duration::from_millis(req.auto_paste_delay_ms)) {
                Ok(newer) => {
                    pending = Some(newer);
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }

            // Shutdown may have dropped the sender just after the delay elapsed.
            // Also honor a request that arrived in that narrow window.
            match rx.try_recv() {
                Ok(newer) => {
                    pending = Some(newer);
                    continue;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }

            simulate_paste_if_foreground();
        }
    }
}

/// Owned paste-worker state. Dropping the sender lets the worker exit through
/// its existing `Disconnected` break path; the join handle is taken exactly once.
#[derive(Debug)]
struct PasteWorker {
    sender: std::sync::Mutex<Option<std::sync::mpsc::Sender<PasteRequest>>>,
    handle: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl PasteWorker {
    fn send(&self, request: PasteRequest) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tx) = sender.as_ref() {
            let _ = tx.send(request);
        }
    }

    /// Drops the only sender, then joins the worker so in-flight OS side effects complete.
    fn shutdown(&self) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(sender);

        let handle = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            if handle.join().is_err() {
                log_message("ERROR", "focus-paste worker panicked during shutdown");
            }
        }
    }
}

static PASTE_WORKER: std::sync::OnceLock<PasteWorker> = std::sync::OnceLock::new();

fn paste_worker() -> &'static PasteWorker {
    PASTE_WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<PasteRequest>();
        let handle = std::thread::Builder::new()
            .name("focus-paste-worker".to_string())
            .spawn(move || paste_worker_loop(&rx));
        if let Err(e) = &handle {
            log_message("ERROR", &format!("Failed to spawn focus-paste worker: {e}"));
        }
        PasteWorker {
            sender: std::sync::Mutex::new(Some(tx)),
            handle: std::sync::Mutex::new(handle.ok()),
        }
    })
}

/// Shuts down both paste workers if they were started. Safe to call more than once.
pub(crate) fn shutdown_paste_worker() {
    if let Some(worker) = PASTE_WORKER.get() {
        worker.shutdown();
    }
    if let Some(worker) = PASTE_NEXT_WORKER.get() {
        worker.shutdown();
    }
}

/// Restores focus to the previous application and optionally simulates a paste keystroke.
pub(crate) fn restore_focus_and_paste(
    restore_focus: bool,
    auto_paste: bool,
    auto_paste_delay_ms: u64,
) {
    if !restore_focus && !auto_paste {
        return;
    }

    paste_worker().send(PasteRequest {
        restore_focus,
        auto_paste,
        auto_paste_delay_ms,
    });
}

/// Payload executed by the ordered `paste-next-worker`.
pub(crate) enum PasteNextPayload {
    Text {
        text: zeroize::Zeroizing<String>,
        conceal: bool,
    },
    Image {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
}

/// A single Paste Next unit of work executed strictly in submission order.
pub(crate) struct PasteNextJob {
    pub(crate) seq: u64,
    pub(crate) payload: PasteNextPayload,
    pub(crate) settle_ms: u64,
    pub(crate) release_modifiers: global_hotkey::hotkey::Modifiers,
    pub(crate) db: crate::db::Database,
    pub(crate) ctx: eframe::egui::Context,
}

/// Completion outcome emitted by `paste-next-worker` for `App::logic()` reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PasteNextOutcome {
    Pasted { seq: u64 },
    Failed { seq: u64, reason: &'static str },
}

/// RAII guard ensuring `PASTE_NEXT_IN_FLIGHT` is always cleared even if simulation unwinds.
struct PasteNextInFlightGuard;

impl PasteNextInFlightGuard {
    fn enter() -> Self {
        set_paste_next_in_flight(true);
        Self
    }
}

impl Drop for PasteNextInFlightGuard {
    fn drop(&mut self) {
        set_paste_next_in_flight(false);
    }
}

trait PasteNextExecutor {
    fn execute_job(&mut self, job: PasteNextJob) -> PasteNextOutcome;
}

struct OsPasteNextExecutor {
    clipboard: Option<arboard::Clipboard>,
}

impl OsPasteNextExecutor {
    const fn new() -> Self {
        Self { clipboard: None }
    }

    fn ensure_clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(cb) => self.clipboard = Some(cb),
                Err(e) => {
                    log_message("WARN", &format!("Paste Next clipboard init failed: {e}"));
                    return None;
                }
            }
        }
        self.clipboard.as_mut()
    }
}

impl PasteNextExecutor for OsPasteNextExecutor {
    fn execute_job(&mut self, job: PasteNextJob) -> PasteNextOutcome {
        const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(500);

        let seq = job.seq;
        // Paste Next never switches window focus, so only a brief clipboard-settle delay is needed.
        let settle_ms = job.settle_ms.clamp(15, 40);
        let release_modifiers = job.release_modifiers;
        let db = job.db;
        let ctx = job.ctx;

        // 1. Wait for physical hotkey modifiers to be released (bounded timeout).
        wait_for_modifiers_released(release_modifiers, MODIFIER_RELEASE_TIMEOUT);

        // 2. Serialize clipboard write + synthetic paste against `focus-paste-worker`.
        let outcome = {
            let _lock = PASTE_SIMULATION_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            // Write payload and arm unified skip marker immediately before OS clipboard write.
            let write_ok = match job.payload {
                PasteNextPayload::Text { text, conceal } => {
                    db.skip_next_capture(crate::db::SkipCaptureTarget::Text(text.clone()));
                    let res = self
                        .ensure_clipboard()
                        .is_some_and(|cb| write_clipboard_text(cb, text.as_str()).is_ok());
                    if res && conceal {
                        mark_clipboard_concealed();
                    }
                    res
                }
                PasteNextPayload::Image {
                    width,
                    height,
                    rgba,
                } => {
                    let fp = crate::media::image_fingerprint(width, height, &rgba);
                    db.skip_next_capture(crate::db::SkipCaptureTarget::Image(fp));
                    self.ensure_clipboard().is_some_and(|cb| {
                        write_clipboard_image(cb, width, height, &rgba, None).is_ok()
                    })
                }
            };

            if write_ok {
                // 3. Wait settle_ms so the OS pasteboard is updated and readable.
                std::thread::sleep(Duration::from_millis(settle_ms));

                // 4. Simulate paste into the current foreground window with re-entrancy guard.
                let sim_res = {
                    let _guard = PasteNextInFlightGuard::enter();
                    simulate_paste_foreground(release_modifiers)
                };

                match sim_res {
                    Ok(()) => PasteNextOutcome::Pasted { seq },
                    Err(reason) => {
                        db.clear_skip_capture();
                        PasteNextOutcome::Failed { seq, reason }
                    }
                }
            } else {
                // Drop cached clipboard handle so next job retries initialization.
                self.clipboard = None;
                db.clear_skip_capture();
                PasteNextOutcome::Failed {
                    seq,
                    reason: "clipboard write failed",
                }
            }
        };

        ctx.request_repaint();
        outcome
    }
}

fn paste_next_worker_loop<E: PasteNextExecutor>(
    rx: &std::sync::mpsc::Receiver<PasteNextJob>,
    outcome_tx: &crossbeam_channel::Sender<PasteNextOutcome>,
    executor: &mut E,
) {
    while let Ok(job) = rx.recv() {
        let outcome = executor.execute_job(job);
        if outcome_tx.send(outcome).is_err() {
            break;
        }
    }
}

struct PasteNextWorker {
    sender: std::sync::Mutex<Option<std::sync::mpsc::Sender<PasteNextJob>>>,
    outcome_rx: crossbeam_channel::Receiver<PasteNextOutcome>,
    handle: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl PasteNextWorker {
    fn send(&self, job: PasteNextJob) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tx) = sender.as_ref() {
            let _ = tx.send(job);
        }
    }

    fn shutdown(&self) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(sender);

        let handle = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            if handle.join().is_err() {
                log_message("ERROR", "paste-next-worker panicked during shutdown");
            }
        }
    }
}

static PASTE_NEXT_WORKER: std::sync::OnceLock<PasteNextWorker> = std::sync::OnceLock::new();

fn paste_next_worker() -> &'static PasteNextWorker {
    PASTE_NEXT_WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<PasteNextJob>();
        let (outcome_tx, outcome_rx) = crossbeam_channel::unbounded::<PasteNextOutcome>();
        let handle = std::thread::Builder::new()
            .name("paste-next-worker".to_string())
            .spawn(move || {
                let mut executor = OsPasteNextExecutor::new();
                paste_next_worker_loop(&rx, &outcome_tx, &mut executor);
            });
        if let Err(e) = &handle {
            log_message("ERROR", &format!("Failed to spawn paste-next-worker: {e}"));
        }
        PasteNextWorker {
            sender: std::sync::Mutex::new(Some(tx)),
            outcome_rx,
            handle: std::sync::Mutex::new(handle.ok()),
        }
    })
}

/// Submits a Paste Next job to the ordered `paste-next-worker` without blocking the caller.
pub(crate) fn submit_paste_next(job: PasteNextJob) {
    paste_next_worker().send(job);
}

/// Non-blocking poll for completed Paste Next outcomes (returns `None` if worker not started or empty).
#[must_use]
pub(crate) fn try_recv_paste_next_outcome() -> Option<PasteNextOutcome> {
    PASTE_NEXT_WORKER
        .get()
        .and_then(|worker| worker.outcome_rx.try_recv().ok())
}

// ---------------------------------------------------------------------------
// Outbound native drag-and-drop (macOS & Windows in v1; Linux graceful no-op)
// ---------------------------------------------------------------------------

/// Whether this platform supports native outbound drag-and-drop in v1.
#[must_use]
pub(crate) const fn native_drag_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Returns `true` if a clipboard history entry of `kind` may be dragged out.
///
/// `ItemKind::Secret` and `ItemKind::Files` are not draggable in v1.
#[must_use]
pub(crate) const fn is_item_draggable(kind: crate::db::ItemKind) -> bool {
    !matches!(
        kind,
        crate::db::ItemKind::Secret | crate::db::ItemKind::Files
    )
}

/// High-level payload category for an outbound drag session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragPayloadKind {
    Text,
    Url,
    Image,
}

/// Platform-neutral payload for an outbound native drag-and-drop session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DragPayload {
    pub(crate) kind: DragPayloadKind,
    pub(crate) suggested_filename: String,
    pub(crate) file_bytes: Vec<u8>,
    pub(crate) text: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) png_bytes: Option<Vec<u8>>,
}

/// Outcome returned by [`start_native_drag`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum DragOutcome {
    Completed,
    Cancelled,
    Unsupported,
}

/// Error returned when preparing or starting an outbound native drag session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum DragError {
    SecretBlocked,
    UnsupportedKind,
    MissingImageData,
    InvalidUrl,
    WindowUnavailable,
    Platform(String),
}

impl std::fmt::Display for DragError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SecretBlocked => write!(f, "Secret entries cannot be dragged"),
            Self::UnsupportedKind => write!(f, "This entry type cannot be dragged"),
            Self::MissingImageData => write!(f, "Image data is unavailable for dragging"),
            Self::InvalidUrl => write!(f, "URL is not a valid http/https address"),
            Self::WindowUnavailable => write!(f, "Application window is unavailable for dragging"),
            Self::Platform(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for DragError {}

/// Returns the native OS bookmark file extension for URL drops on the current platform.
#[must_use]
const fn native_url_bookmark_extension() -> &'static str {
    platform_select("webloc", "url", "txt")
}

/// Generates a deterministic, content-free timestamped filename for a dragged entry.
///
/// Never derives filenames from clipboard text, URL paths, or annotations.
#[must_use]
pub(crate) fn suggested_drag_filename(
    kind: crate::db::ItemKind,
    code_lang: Option<crate::code::CodeLanguage>,
    has_valid_url: bool,
    now: jiff::civil::DateTime,
    url_bookmark_ext: &str,
) -> String {
    let ts = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    );
    match kind {
        crate::db::ItemKind::Code => {
            let ext = code_lang.map_or("txt", crate::code::CodeLanguage::file_extension);
            format!("clipboard-snippet-{ts}.{ext}")
        }
        crate::db::ItemKind::Url => {
            let ext = if has_valid_url {
                url_bookmark_ext
            } else {
                "txt"
            };
            format!("clipboard-link-{ts}.{ext}")
        }
        crate::db::ItemKind::Color => format!("clipboard-color-{ts}.txt"),
        crate::db::ItemKind::Image => format!("clipboard-image-{ts}.png"),
        crate::db::ItemKind::Text | crate::db::ItemKind::Secret | crate::db::ItemKind::Files => {
            format!("clipboard-text-{ts}.txt")
        }
    }
}

/// Validates that `url` is an `http`/`https` URL with a non-empty host and no control chars.
fn validate_bookmark_url(url: &url::Url) -> Result<&str, DragError> {
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        return Err(DragError::InvalidUrl);
    }
    let raw = url.as_str();
    if raw.contains(['\r', '\n', '\0']) {
        return Err(DragError::InvalidUrl);
    }
    Ok(raw)
}

/// Builds a macOS `.webloc` XML property list bookmark for a validated `http`/`https` URL.
///
/// # Errors
/// Returns [`DragError::InvalidUrl`] if `url` is not a valid `http`/`https` URL with a host.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn build_macos_webloc(url: &url::Url) -> Result<Vec<u8>, DragError> {
    let raw = validate_bookmark_url(url)?;
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(ch),
        }
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>URL</key>\n\
         \t<string>{escaped}</string>\n\
         </dict>\n\
         </plist>\n"
    );
    Ok(xml.into_bytes())
}

/// Builds a Windows `.url` Internet Shortcut INI file for a validated `http`/`https` URL.
///
/// # Errors
/// Returns [`DragError::InvalidUrl`] if `url` is not a valid `http`/`https` URL with a host.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn build_windows_url_shortcut(url: &url::Url) -> Result<Vec<u8>, DragError> {
    let raw = validate_bookmark_url(url)?;
    let ini = format!("[InternetShortcut]\r\nURL={raw}\r\n");
    Ok(ini.into_bytes())
}

/// Builds a platform-native [`DragPayload`] for a clipboard history item.
///
/// # Errors
/// Returns [`DragError::SecretBlocked`] for `ItemKind::Secret`, or
/// [`DragError::MissingImageData`] when `ItemKind::Image` has no PNG bytes.
pub(crate) fn build_drag_payload(
    item: &crate::db::ClipboardItem,
    image_png: Option<Vec<u8>>,
    now: jiff::civil::DateTime,
) -> Result<DragPayload, DragError> {
    match item.kind {
        crate::db::ItemKind::Secret => return Err(DragError::SecretBlocked),
        crate::db::ItemKind::Files => return Err(DragError::UnsupportedKind),
        _ => {}
    }

    let code_lang = if item.kind == crate::db::ItemKind::Code {
        item.code_language()
    } else {
        None
    };
    let parsed_url = if item.kind == crate::db::ItemKind::Url {
        item.parsed_url()
    } else {
        None
    };

    let suggested_filename = suggested_drag_filename(
        item.kind,
        code_lang,
        parsed_url.is_some(),
        now,
        native_url_bookmark_extension(),
    );

    match item.kind {
        crate::db::ItemKind::Image => {
            let png = image_png
                .filter(|b| !b.is_empty())
                .ok_or(DragError::MissingImageData)?;
            Ok(DragPayload {
                kind: DragPayloadKind::Image,
                suggested_filename,
                file_bytes: png.clone(),
                text: None,
                url: None,
                png_bytes: Some(png),
            })
        }
        crate::db::ItemKind::Url => {
            if let Some(ref url) = parsed_url {
                let file_bytes = {
                    #[cfg(target_os = "macos")]
                    {
                        build_macos_webloc(url)?
                    }
                    #[cfg(target_os = "windows")]
                    {
                        build_windows_url_shortcut(url)?
                    }
                    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                    {
                        url.as_str().as_bytes().to_vec()
                    }
                };
                Ok(DragPayload {
                    kind: DragPayloadKind::Url,
                    suggested_filename,
                    file_bytes,
                    text: Some(item.content.clone()),
                    url: Some(url.as_str().to_string()),
                    png_bytes: None,
                })
            } else {
                Ok(DragPayload {
                    kind: DragPayloadKind::Text,
                    suggested_filename,
                    file_bytes: item.content.as_bytes().to_vec(),
                    text: Some(item.content.clone()),
                    url: None,
                    png_bytes: None,
                })
            }
        }
        crate::db::ItemKind::Text | crate::db::ItemKind::Code | crate::db::ItemKind::Color => {
            Ok(DragPayload {
                kind: DragPayloadKind::Text,
                suggested_filename,
                file_bytes: item.content.as_bytes().to_vec(),
                text: Some(item.content.clone()),
                url: None,
                png_bytes: None,
            })
        }
        crate::db::ItemKind::Secret => Err(DragError::SecretBlocked),
        crate::db::ItemKind::Files => Err(DragError::UnsupportedKind),
    }
}

/// Converts raw RGBA pixels into a 32-bit bottom-up Windows `CF_DIB` (`BITMAPINFOHEADER` + BGRA).
///
/// Kept in `src/platform/mod.rs` so Windows DIB encoding is unit-tested on all CI platforms.
///
/// # Errors
/// Returns [`DragError::Platform`] if dimensions exceed [`crate::media::MAX_IMAGE_PIXELS`] or
/// the RGBA buffer length does not match `width * height * 4`.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn rgba_to_cf_dib(
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<Vec<u8>, DragError> {
    let (width_i32, height_i32, image_size_u32, expected_len) =
        checked_rgba_dib_dimensions(width, height, rgba)?;

    // Standard 40-byte BITMAPINFOHEADER followed by bottom-up 32-bit BGRA scanlines.
    let mut dib = Vec::with_capacity(40 + expected_len);
    dib.extend_from_slice(&40_u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&width_i32.to_le_bytes()); // biWidth
    dib.extend_from_slice(&height_i32.to_le_bytes()); // biHeight (positive = bottom-up)
    dib.extend_from_slice(&1_u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32_u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0_u32.to_le_bytes()); // biCompression (BI_RGB)
    dib.extend_from_slice(&image_size_u32.to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&0_i32.to_le_bytes()); // biXPelsPerMeter
    dib.extend_from_slice(&0_i32.to_le_bytes()); // biYPelsPerMeter
    dib.extend_from_slice(&0_u32.to_le_bytes()); // biClrUsed
    dib.extend_from_slice(&0_u32.to_le_bytes()); // biClrImportant

    append_bottom_up_bgra_pixels(&mut dib, width, height, rgba);
    Ok(dib)
}

/// Converts RGBA pixels into a 32-bit bottom-up Windows `CF_DIBV5`, with explicit
/// BGRA channel masks so consumers that do not accept PNG retain alpha correctly.
///
/// The byte layout is unit-tested on all CI platforms.
///
/// # Errors
/// Returns [`DragError::Platform`] if dimensions exceed [`crate::media::MAX_IMAGE_PIXELS`] or
/// the RGBA buffer length does not match `width * height * 4`.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn rgba_to_cf_dibv5(
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<Vec<u8>, DragError> {
    const HEADER_SIZE: usize = 124;
    const BI_BITFIELDS: u32 = 3;
    const LCS_SRGB: u32 = 0x7352_4742;
    const LCS_GM_IMAGES: u32 = 4;

    let (width_i32, height_i32, image_size_u32, expected_len) =
        checked_rgba_dib_dimensions(width, height, rgba)?;

    // BITMAPV5HEADER: BITMAPINFOHEADER, explicit RGBA masks, sRGB color space,
    // zeroed endpoints/gamma/profile fields, and the image rendering intent.
    let mut dib = Vec::with_capacity(HEADER_SIZE + expected_len);
    dib.extend_from_slice(
        &u32::try_from(HEADER_SIZE)
            .map_err(|_| DragError::Platform("DIBV5 header size overflow".to_string()))?
            .to_le_bytes(),
    );
    dib.extend_from_slice(&width_i32.to_le_bytes());
    dib.extend_from_slice(&height_i32.to_le_bytes());
    dib.extend_from_slice(&1_u16.to_le_bytes()); // bV5Planes
    dib.extend_from_slice(&32_u16.to_le_bytes()); // bV5BitCount
    dib.extend_from_slice(&BI_BITFIELDS.to_le_bytes()); // bV5Compression
    dib.extend_from_slice(&image_size_u32.to_le_bytes()); // bV5SizeImage
    dib.extend_from_slice(&0_i32.to_le_bytes()); // bV5XPelsPerMeter
    dib.extend_from_slice(&0_i32.to_le_bytes()); // bV5YPelsPerMeter
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ClrUsed
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ClrImportant
    dib.extend_from_slice(&0x00ff_0000_u32.to_le_bytes()); // bV5RedMask
    dib.extend_from_slice(&0x0000_ff00_u32.to_le_bytes()); // bV5GreenMask
    dib.extend_from_slice(&0x0000_00ff_u32.to_le_bytes()); // bV5BlueMask
    dib.extend_from_slice(&0xff00_0000_u32.to_le_bytes()); // bV5AlphaMask
    dib.extend_from_slice(&LCS_SRGB.to_le_bytes()); // bV5CSType
    for _ in 0..9 {
        dib.extend_from_slice(&0_i32.to_le_bytes()); // bV5Endpoints
    }
    for _ in 0..3 {
        dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5GammaRed/Green/Blue
    }
    dib.extend_from_slice(&LCS_GM_IMAGES.to_le_bytes()); // bV5Intent
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ProfileData
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ProfileSize
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5Reserved
    debug_assert_eq!(dib.len(), HEADER_SIZE);

    append_bottom_up_bgra_pixels(&mut dib, width, height, rgba);
    Ok(dib)
}

fn checked_rgba_dib_dimensions(
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<(i32, i32, u32, usize), DragError> {
    if width == 0 || height == 0 || width.saturating_mul(height) > crate::media::MAX_IMAGE_PIXELS {
        return Err(DragError::Platform(
            "Image dimensions exceed safe DIB bounds".to_string(),
        ));
    }
    let expected_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| DragError::Platform("Image byte size overflow".to_string()))?;
    if rgba.len() != expected_len {
        return Err(DragError::Platform(
            "RGBA pixel buffer length mismatch".to_string(),
        ));
    }
    let width_i32 = i32::try_from(width)
        .map_err(|_| DragError::Platform("Image width overflow".to_string()))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| DragError::Platform("Image height overflow".to_string()))?;
    let image_size_u32 = u32::try_from(expected_len)
        .map_err(|_| DragError::Platform("Image size overflow".to_string()))?;
    Ok((width_i32, height_i32, image_size_u32, expected_len))
}

fn append_bottom_up_bgra_pixels(dib: &mut Vec<u8>, width: usize, height: usize, rgba: &[u8]) {
    let row_bytes = width * 4;
    for y in (0..height).rev() {
        let row = &rgba[y * row_bytes..(y + 1) * row_bytes];
        let (pixels, _) = row.as_chunks::<4>();
        for px in pixels {
            dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
}

/// Returns `true` while an outbound native OS drag session is in progress.
#[must_use]
pub(crate) fn is_native_drag_active() -> bool {
    backend::is_native_drag_active()
}

/// Consumes and returns `true` once after a native outbound drag session ends
/// (needed on macOS where `beginDraggingSessionWithItems` is non-blocking so
/// `hide_on_blur` grace timers refresh when the drag actually finishes).
#[must_use]
pub(crate) fn take_native_drag_ended() -> bool {
    backend::take_native_drag_ended()
}

/// Starts a native OS outbound drag-and-drop session for `payload`.
///
/// # Errors
/// Returns [`DragError`] if the platform drag session cannot be started.
pub(crate) fn start_native_drag(
    payload: DragPayload,
    pointer_pos: eframe::egui::Pos2,
) -> Result<DragOutcome, DragError> {
    backend::start_native_drag(payload, pointer_pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_platform_capture_and_restore_no_panic() {
        // Calling capture and restore should never panic on any platform
        capture_active_window();
        restore_focus_and_paste(false, false, 120);
        let _ = is_app_active();
        let _ = is_clipboard_concealed();
        let _ = take_reopen_requested();
        hide_application();
        order_front_main_window();
        setup_reopen_observer();
    }

    #[test]
    fn test_concealed_marker_support_matches_ui_limitation() {
        let support = concealed_marker_support();
        let limitation = concealed_marker_limitation();

        assert_eq!(
            support == ConcealedMarkerSupport::DetectOnly,
            limitation.is_some()
        );

        if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
            assert_eq!(support, ConcealedMarkerSupport::DetectAndEmit);
            assert!(limitation.is_none());
        } else {
            assert_eq!(support, ConcealedMarkerSupport::DetectOnly);
            assert!(limitation.is_some_and(|text| text.contains("cannot advertise")));
        }
    }

    #[test]
    fn test_windows_concealed_marker_decision_helper() {
        assert!(!windows_concealed_detected(false, false, false));
        assert!(windows_concealed_detected(true, false, false));
        assert!(windows_concealed_detected(false, true, false));
        assert!(windows_concealed_detected(false, false, true));
        assert!(windows_concealed_detected(true, true, true));
    }

    #[test]
    fn test_windows_concealed_marker_format_names() {
        assert_eq!(
            WINDOWS_CONCEALED_DETECT_FORMATS,
            [
                "ExcludeClipboardContentFromMonitorProcessing",
                "Clipboard Viewer Ignore",
                "CanIncludeInClipboardHistory",
            ]
        );
        assert_eq!(
            WINDOWS_CONCEALED_EMIT_FORMATS,
            [
                "ExcludeClipboardContentFromMonitorProcessing",
                "CanIncludeInClipboardHistory",
                "CanUploadClipboardContentToCloud",
            ]
        );
    }

    #[test]
    fn test_windows_rdp_client_exe_matching() {
        assert_eq!(
            extract_exe_basename(r"C:\Windows\System32\mstsc.exe"),
            Some("mstsc.exe")
        );
        assert_eq!(extract_exe_basename("msrdc.exe"), Some("msrdc.exe"));
        assert_eq!(extract_exe_basename(""), None);

        assert!(is_windows_rdp_client_exe("mstsc.exe"));
        assert!(is_windows_rdp_client_exe("MSTSC.EXE"));
        assert!(is_windows_rdp_client_exe("msrdc.exe"));
        assert!(is_windows_rdp_client_exe("wfica32.exe"));
        assert!(is_windows_rdp_client_exe("vmware-view.exe"));
        assert!(!is_windows_rdp_client_exe("1Password.exe"));
        assert!(!is_windows_rdp_client_exe("KeePassXC.exe"));
        assert!(!is_windows_rdp_client_exe("Bitwarden.exe"));
    }

    #[test]
    fn test_windows_concealed_decision_with_rdp_exemption() {
        let none = WindowsConcealedMarkers {
            exclude: false,
            ignore: false,
            history_zero: false,
        };
        let exclude_only = WindowsConcealedMarkers {
            exclude: true,
            ignore: false,
            history_zero: false,
        };
        let exclude_and_history = WindowsConcealedMarkers {
            exclude: true,
            ignore: false,
            history_zero: true,
        };

        // No concealed markers -> always NotConcealed
        assert_eq!(
            windows_concealed_decision(none, Some("1Password.exe"), true),
            ConcealedCheck::NotConcealed
        );

        // Password manager with concealed marker -> always Skip even when allow_rdp_concealed is true
        assert!(matches!(
            windows_concealed_decision(exclude_only, Some("KeePassXC.exe"), true),
            ConcealedCheck::Skip { ref reason }
                if reason.contains("exclude=true") && reason.contains("owner=KeePassXC.exe")
        ));

        // Unknown owner with concealed marker -> Skip (fail closed)
        assert!(matches!(
            windows_concealed_decision(exclude_only, None, true),
            ConcealedCheck::Skip { ref reason } if reason.contains("owner=unknown")
        ));

        // RDP client with allow_rdp_concealed = true -> AllowRdp
        assert!(matches!(
            windows_concealed_decision(exclude_and_history, Some("mstsc.exe"), true),
            ConcealedCheck::AllowRdp { ref reason }
                if reason.contains("exclude=true")
                    && reason.contains("history_zero=true")
                    && reason.contains("owner=mstsc.exe")
        ));

        // RDP client with allow_rdp_concealed = false -> Skip
        assert!(matches!(
            windows_concealed_decision(exclude_only, Some("mstsc.exe"), false),
            ConcealedCheck::Skip { ref reason } if reason.contains("owner=mstsc.exe")
        ));
    }

    #[test]
    fn test_paste_next_worker_executes_ten_rapid_jobs_in_order() {
        struct MockExecutor {
            recorded: Vec<(u64, String)>,
        }
        impl PasteNextExecutor for MockExecutor {
            fn execute_job(&mut self, job: PasteNextJob) -> PasteNextOutcome {
                let text = match job.payload {
                    PasteNextPayload::Text { text, .. } => text.to_string(),
                    PasteNextPayload::Image { .. } => "image".to_string(),
                };
                self.recorded.push((job.seq, text));
                PasteNextOutcome::Pasted { seq: job.seq }
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let db =
            crate::db::Database::open(&dir.path().join("mock_pn.db"), &"11".repeat(32)).unwrap();
        let ctx = eframe::egui::Context::default();

        let (tx, rx) = std::sync::mpsc::channel::<PasteNextJob>();
        let (outcome_tx, outcome_rx) = crossbeam_channel::unbounded::<PasteNextOutcome>();

        for seq in 1..=10_u64 {
            tx.send(PasteNextJob {
                seq,
                payload: PasteNextPayload::Text {
                    text: zeroize::Zeroizing::new(format!("item-{seq}")),
                    conceal: false,
                },
                settle_ms: 20,
                release_modifiers: global_hotkey::hotkey::Modifiers::empty(),
                db: db.clone(),
                ctx: ctx.clone(),
            })
            .unwrap();
        }
        drop(tx);

        let mut mock = MockExecutor {
            recorded: Vec::new(),
        };
        paste_next_worker_loop(&rx, &outcome_tx, &mut mock);

        let expected_recorded: Vec<(u64, String)> =
            (1..=10_u64).map(|i| (i, format!("item-{i}"))).collect();
        assert_eq!(mock.recorded, expected_recorded);

        let outcomes: Vec<PasteNextOutcome> = outcome_rx.try_iter().collect();
        let expected_outcomes: Vec<PasteNextOutcome> = (1..=10_u64)
            .map(|seq| PasteNextOutcome::Pasted { seq })
            .collect();
        assert_eq!(outcomes, expected_outcomes);
    }

    #[test]
    fn test_uipi_should_skip_paste_fails_closed() {
        assert!(!uipi_should_skip_paste(0, None, 0x2000));
        assert!(uipi_should_skip_paste(42, None, 0x2000));
        assert!(!uipi_should_skip_paste(42, Some(0x2000), 0x2000));
        assert!(uipi_should_skip_paste(42, Some(0x3000), 0x2000));
        assert!(!uipi_should_skip_paste(42, Some(0x1000), 0x2000));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_linux_mark_clipboard_concealed_runs_explicit_noop() {
        super::linux::reset_mark_called();
        mark_clipboard_concealed();
        assert!(super::linux::mark_called());
    }

    #[test]
    fn test_paste_worker_shutdown_joins_and_is_idempotent() {
        let (tx, rx) = std::sync::mpsc::channel::<PasteRequest>();
        let handle = std::thread::Builder::new()
            .name("test-focus-paste-worker".to_string())
            .spawn(move || paste_worker_loop(&rx))
            .unwrap();
        let worker = PasteWorker {
            sender: std::sync::Mutex::new(Some(tx)),
            handle: std::sync::Mutex::new(Some(handle)),
        };

        worker.send(PasteRequest {
            restore_focus: false,
            auto_paste: false,
            auto_paste_delay_ms: 0,
        });
        worker.shutdown();
        worker.shutdown();

        assert!(worker
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none());
        assert!(worker
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none());
    }

    #[test]
    fn test_image_ocr_helpers_do_not_panic() {
        let _ = supports_image_ocr();
        let res = extract_text_from_png(&[]);
        assert!(res.is_err());
    }

    #[test]
    fn test_should_minimize_on_hide_decision() {
        use super::should_minimize_on_hide;

        // Tray icon live, minimize setting false -> hide to tray (false)
        assert!(!should_minimize_on_hide(true, false));

        // Tray icon live, minimize setting true -> minimize to taskbar (true)
        assert!(should_minimize_on_hide(true, true));

        // No live tray, minimize setting false -> fallback minimize to taskbar (true)
        assert!(should_minimize_on_hide(false, false));

        // No live tray, minimize setting true -> minimize to taskbar (true)
        assert!(should_minimize_on_hide(false, true));
    }

    #[test]
    fn test_configure_wgpu_options_defaults() {
        let backends = super::default_wgpu_backends();
        #[cfg(target_os = "windows")]
        assert_eq!(backends, eframe::wgpu::Backends::DX12);
        #[cfg(not(target_os = "windows"))]
        assert!(backends.contains(eframe::wgpu::Backends::PRIMARY));

        let config = super::configure_wgpu_options();
        assert_eq!(
            config.surface,
            eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
            "lightweight GUI should use one queued frame to minimize summon latency"
        );
        match config.wgpu_setup {
            eframe::egui_wgpu::WgpuSetup::CreateNew(create_new) => {
                if std::env::var_os("WGPU_POWER_PREF").is_none() {
                    assert_eq!(
                        create_new.power_preference,
                        eframe::wgpu::PowerPreference::LowPower
                    );
                }
                if std::env::var_os("WGPU_BACKEND").is_none() {
                    assert_eq!(create_new.instance_descriptor.backends, backends);
                }
            }
            eframe::egui_wgpu::WgpuSetup::Existing(_) => {
                panic!("Expected WgpuSetup::CreateNew from configure_wgpu_options");
            }
        }
    }

    #[test]
    fn test_discover_windows_shell_history_sources() {
        let dir = tempfile::tempdir().unwrap();
        let appdata = dir.path().join("Roaming");
        let psreadline = appdata
            .join("Microsoft")
            .join("Windows")
            .join("PowerShell")
            .join("PSReadLine");
        std::fs::create_dir_all(&psreadline).unwrap();
        std::fs::write(
            psreadline.join("ConsoleHost_history.txt"),
            "Get-Process\r\n",
        )
        .unwrap();
        std::fs::write(
            psreadline.join("Visual Studio Code Host_history.txt"),
            "cargo test\r\n",
        )
        .unwrap();
        std::fs::write(psreadline.join("notes.txt"), "ignored").unwrap();

        let home = dir.path().join("UserHome");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".bash_history"), "git status\n").unwrap();

        let sources = super::discover_windows_shell_history_sources(Some(&appdata), Some(&home));
        assert_eq!(sources.len(), 3);
        assert_eq!(
            sources[0].path.file_name().and_then(|n| n.to_str()),
            Some("ConsoleHost_history.txt")
        );
        assert_eq!(
            sources[0].format,
            crate::shell_history::HistoryFormat::PowerShell
        );
        assert_eq!(
            sources[1].path.file_name().and_then(|n| n.to_str()),
            Some("Visual Studio Code Host_history.txt")
        );
        assert_eq!(
            sources[1].format,
            crate::shell_history::HistoryFormat::PowerShell
        );
        assert_eq!(
            sources[2].path.file_name().and_then(|n| n.to_str()),
            Some(".bash_history")
        );
        assert_eq!(sources[2].format, crate::shell_history::HistoryFormat::Bash);
    }

    fn test_item(kind: crate::db::ItemKind, content: &str) -> crate::db::ClipboardItem {
        crate::db::ClipboardItem {
            id: 1,
            kind,
            content: content.to_string(),
            width: None,
            height: None,
            created_at: "2026-12-01 20:45:00".to_string(),
            embedded_colors: Vec::new(),
            file_refs: Vec::new(),
            label: None,
            notes: None,
            is_pinned: false,
            is_excel: false,
            ..Default::default()
        }
    }

    #[test]
    fn test_suggested_drag_filename_per_kind_and_language() {
        let now = jiff::civil::date(2026, 12, 1).at(20, 45, 9, 0);
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Text, None, false, now, "webloc"),
            "clipboard-text-20261201-204509.txt"
        );
        assert_eq!(
            suggested_drag_filename(
                crate::db::ItemKind::Code,
                Some(crate::code::CodeLanguage::Rust),
                false,
                now,
                "webloc"
            ),
            "clipboard-snippet-20261201-204509.rs"
        );
        assert_eq!(
            suggested_drag_filename(
                crate::db::ItemKind::Code,
                Some(crate::code::CodeLanguage::Json),
                false,
                now,
                "url"
            ),
            "clipboard-snippet-20261201-204509.json"
        );
        assert_eq!(
            suggested_drag_filename(
                crate::db::ItemKind::Code,
                Some(crate::code::CodeLanguage::Dax),
                false,
                now,
                "url"
            ),
            "clipboard-snippet-20261201-204509.dax"
        );
        assert_eq!(
            suggested_drag_filename(
                crate::db::ItemKind::Code,
                Some(crate::code::CodeLanguage::PowerQuery),
                false,
                now,
                "url"
            ),
            "clipboard-snippet-20261201-204509.pq"
        );
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Code, None, false, now, "url"),
            "clipboard-snippet-20261201-204509.txt"
        );
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Url, None, true, now, "webloc"),
            "clipboard-link-20261201-204509.webloc"
        );
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Url, None, true, now, "url"),
            "clipboard-link-20261201-204509.url"
        );
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Url, None, false, now, "webloc"),
            "clipboard-link-20261201-204509.txt"
        );
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Color, None, false, now, "url"),
            "clipboard-color-20261201-204509.txt"
        );
        assert_eq!(
            suggested_drag_filename(crate::db::ItemKind::Image, None, false, now, "url"),
            "clipboard-image-20261201-204509.png"
        );
    }

    #[test]
    fn test_bookmark_builders_escape_and_reject_unsafe_schemes() {
        let ok_url = url::Url::parse("https://example.com/path?a=1&b=2#tag='x'").unwrap();
        let webloc = String::from_utf8(build_macos_webloc(&ok_url).unwrap()).unwrap();
        assert!(webloc.contains("<key>URL</key>"));
        assert!(webloc.contains("https://example.com/path?a=1&amp;b=2#tag=&apos;x&apos;"));
        assert!(!webloc.contains("&b="));

        let win_url = String::from_utf8(build_windows_url_shortcut(&ok_url).unwrap()).unwrap();
        assert_eq!(
            win_url,
            "[InternetShortcut]\r\nURL=https://example.com/path?a=1&b=2#tag='x'\r\n"
        );

        let file_url = url::Url::parse("file:///etc/passwd").unwrap();
        assert_eq!(build_macos_webloc(&file_url), Err(DragError::InvalidUrl));
        assert_eq!(
            build_windows_url_shortcut(&file_url),
            Err(DragError::InvalidUrl)
        );

        let js_url = url::Url::parse("javascript:alert(1)").unwrap();
        assert_eq!(build_macos_webloc(&js_url), Err(DragError::InvalidUrl));
        assert_eq!(
            build_windows_url_shortcut(&js_url),
            Err(DragError::InvalidUrl)
        );
    }

    #[test]
    fn test_build_drag_payload_blocks_secrets_and_validates_images() {
        let now = jiff::civil::date(2026, 12, 1).at(20, 45, 9, 0);

        let secret = test_item(crate::db::ItemKind::Secret, "super-secret-value");
        assert!(!is_item_draggable(secret.kind));
        assert_eq!(
            build_drag_payload(&secret, None, now),
            Err(DragError::SecretBlocked)
        );

        let img_item = test_item(crate::db::ItemKind::Image, "");
        assert!(is_item_draggable(img_item.kind));
        assert_eq!(
            build_drag_payload(&img_item, None, now),
            Err(DragError::MissingImageData)
        );
        assert_eq!(
            build_drag_payload(&img_item, Some(Vec::new()), now),
            Err(DragError::MissingImageData)
        );

        let png = vec![0x89, b'P', b'N', b'G'];
        let img_payload = build_drag_payload(&img_item, Some(png.clone()), now).unwrap();
        assert_eq!(img_payload.kind, DragPayloadKind::Image);
        assert_eq!(
            img_payload.suggested_filename,
            "clipboard-image-20261201-204509.png"
        );
        assert_eq!(img_payload.file_bytes, png);
        assert_eq!(img_payload.png_bytes, Some(png));

        let text_item = test_item(crate::db::ItemKind::Text, "  keep whitespace \n");
        let text_payload = build_drag_payload(&text_item, None, now).unwrap();
        assert_eq!(text_payload.kind, DragPayloadKind::Text);
        assert_eq!(text_payload.file_bytes, b"  keep whitespace \n");
        assert_eq!(text_payload.text.as_deref(), Some("  keep whitespace \n"));
    }

    #[test]
    fn test_rgba_to_cf_dib_bottom_up_bgra_and_bounds() {
        // 2x2 RGBA: top row = [Red, Green], bottom row = [Blue, White]
        let rgba = [
            255, 0, 0, 255, // (0,0) red
            0, 255, 0, 255, // (1,0) green
            0, 0, 255, 255, // (0,1) blue
            255, 255, 255, 128, // (1,1) translucent white
        ];
        let dib = rgba_to_cf_dib(2, 2, &rgba).unwrap();
        assert_eq!(dib.len(), 40 + 16);
        // Header: biSize=40, biWidth=2, biHeight=2, biPlanes=1, biBitCount=32
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(dib[12..14].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
        // Bottom-up row 0 in DIB = source row 1: Blue (B=255,G=0,R=0,A=255), White
        assert_eq!(&dib[40..44], &[255, 0, 0, 255]);
        assert_eq!(&dib[44..48], &[255, 255, 255, 128]);
        // Bottom-up row 1 in DIB = source row 0: Red (B=0,G=0,R=255,A=255), Green
        assert_eq!(&dib[48..52], &[0, 0, 255, 255]);
        assert_eq!(&dib[52..56], &[0, 255, 0, 255]);

        assert!(rgba_to_cf_dib(0, 2, &[]).is_err());
        assert!(rgba_to_cf_dib(2, 2, &[0; 4]).is_err());
    }

    #[test]
    fn test_rgba_to_cf_dibv5_declares_alpha_and_bottom_up_bgra() {
        let rgba = [
            255, 0, 0, 128, // top row: translucent red
            0, 0, 255, 255, // bottom row: opaque blue
        ];
        let dibv5 = rgba_to_cf_dibv5(1, 2, &rgba).unwrap();
        assert_eq!(dibv5.len(), 124 + rgba.len());
        assert_eq!(u32::from_le_bytes(dibv5[0..4].try_into().unwrap()), 124);
        assert_eq!(i32::from_le_bytes(dibv5[4..8].try_into().unwrap()), 1);
        assert_eq!(i32::from_le_bytes(dibv5[8..12].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(dibv5[12..14].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(dibv5[14..16].try_into().unwrap()), 32);
        assert_eq!(u32::from_le_bytes(dibv5[16..20].try_into().unwrap()), 3); // BI_BITFIELDS
        assert_eq!(
            u32::from_le_bytes(dibv5[40..44].try_into().unwrap()),
            0x00ff_0000
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[44..48].try_into().unwrap()),
            0x0000_ff00
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[48..52].try_into().unwrap()),
            0x0000_00ff
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[52..56].try_into().unwrap()),
            0xff00_0000
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[56..60].try_into().unwrap()),
            0x7352_4742
        );
        // Bottom-up order: opaque blue first, then translucent red, both BGRA.
        assert_eq!(&dibv5[124..128], &[255, 0, 0, 255]);
        assert_eq!(&dibv5[128..132], &[0, 0, 255, 128]);

        assert!(rgba_to_cf_dibv5(0, 2, &[]).is_err());
        assert!(rgba_to_cf_dibv5(1, 2, &[0; 4]).is_err());
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn test_self_clipboard_settle_window_is_inactive_off_windows() {
        record_self_clipboard_write();
        assert!(!in_self_clipboard_write_settle_window());
    }

    #[test]
    fn test_build_drag_payload_url_and_files_and_png_bounds() {
        let now = jiff::civil::date(2026, 12, 1).at(20, 45, 9, 0);

        let files_item = test_item(crate::db::ItemKind::Files, r#"["file:///tmp/a.txt"]"#);
        assert!(!is_item_draggable(files_item.kind));
        assert_eq!(
            build_drag_payload(&files_item, None, now),
            Err(DragError::UnsupportedKind)
        );

        let url_item = test_item(crate::db::ItemKind::Url, "https://example.com/docs");
        assert!(is_item_draggable(url_item.kind));
        let url_payload = build_drag_payload(&url_item, None, now).unwrap();
        assert_eq!(url_payload.kind, DragPayloadKind::Url);
        assert_eq!(url_payload.url.as_deref(), Some("https://example.com/docs"));
        assert_eq!(
            url_payload.text.as_deref(),
            Some("https://example.com/docs")
        );
        assert!(String::from_utf8(url_payload.file_bytes)
            .unwrap()
            .contains("https://example.com/docs"));

        let bad_url_item = test_item(crate::db::ItemKind::Url, "not-a-valid-url");
        let fallback_payload = build_drag_payload(&bad_url_item, None, now).unwrap();
        assert_eq!(fallback_payload.kind, DragPayloadKind::Text);
        assert_eq!(
            fallback_payload.suggested_filename,
            "clipboard-link-20261201-204509.txt"
        );
        assert_eq!(fallback_payload.url, None);

        let valid_png = crate::media::rgba_to_png(2, 2, &[255; 16]).unwrap();
        assert!(crate::media::png_header_within_bounds(&valid_png));
        assert!(!crate::media::png_header_within_bounds(b"not a png"));
    }

    #[test]
    fn test_format_windows_run_command_quoting_and_validation() {
        let cmd = format_windows_run_command(
            r"C:\Users\Alice\AppData\Local\Programs\CipherClipboard.exe",
        )
        .unwrap();
        assert_eq!(
            cmd,
            r#""C:\Users\Alice\AppData\Local\Programs\CipherClipboard.exe" --autostart"#
        );

        let spaced =
            format_windows_run_command(r"C:\Program Files\CipherClipboard\app.exe").unwrap();
        assert_eq!(
            spaced,
            r#""C:\Program Files\CipherClipboard\app.exe" --autostart"#
        );

        assert!(format_windows_run_command("").is_err());
        assert!(format_windows_run_command("bad\0path").is_err());
        assert!(format_windows_run_command("bad\npath").is_err());
        assert!(format_windows_run_command("bad\"path").is_err());
    }

    #[test]
    fn test_is_windows_startup_approved_disabled() {
        let enabled = [0x02, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let disabled = [0x03, 0x00, 0x00, 0x00, 0x10, 0x20, 0x30, 0x40, 0, 0, 0, 0];
        assert!(!is_windows_startup_approved_disabled(&enabled));
        assert!(is_windows_startup_approved_disabled(&disabled));
        assert!(!is_windows_startup_approved_disabled(&[]));
        assert!(!is_windows_startup_approved_disabled(&[0x03; 11]));
    }

    #[test]
    fn test_format_macos_launch_agent_plist_escapes_xml() {
        let plist =
            format_macos_launch_agent_plist("/Applications/R&D <Test>'s \"App\"/CipherClipboard")
                .unwrap();
        assert!(plist.contains("<string>com.cipherclipboard.app</string>"));
        assert!(plist.contains(
            "<string>/Applications/R&amp;D &lt;Test&gt;&apos;s &quot;App&quot;/CipherClipboard</string>"
        ));
        assert!(plist.contains("<string>--autostart</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains("<true/>"));
        assert!(plist.contains("<string>Interactive</string>"));

        assert!(format_macos_launch_agent_plist("").is_err());
        assert!(format_macos_launch_agent_plist("/tmp/bad\npath").is_err());
    }

    #[test]
    fn test_format_linux_autostart_desktop_escapes_exec() {
        let desktop =
            format_linux_autostart_desktop(r#"/opt/my $app "100%" `test`\bin/CipherClipboard"#)
                .unwrap();
        assert!(desktop.contains("[Desktop Entry]"));
        assert!(desktop.contains(
            r#"Exec="/opt/my \$app \"100%%\" \`test\`\\bin/CipherClipboard" --autostart"#
        ));
        assert!(desktop.contains("X-GNOME-Autostart-enabled=true"));

        assert!(format_linux_autostart_desktop("").is_err());
        assert!(format_linux_autostart_desktop("/opt/bad\rpath").is_err());
    }

    #[test]
    fn test_detect_temporary_exe_warning() {
        let tmp = std::path::Path::new("/tmp/test-temp-dir");
        assert!(detect_temporary_exe_warning(
            std::path::Path::new(
                "/Volumes/CipherClipboard/CipherClipboard.app/Contents/MacOS/CipherClipboard"
            ),
            Some(tmp),
        )
        .is_some());
        assert!(detect_temporary_exe_warning(
            std::path::Path::new("/tmp/test-temp-dir/CipherClipboard.exe"),
            Some(tmp),
        )
        .is_some());
        assert!(detect_temporary_exe_warning(
            std::path::Path::new(
                "/Applications/CipherClipboard.app/Contents/MacOS/CipherClipboard"
            ),
            Some(tmp),
        )
        .is_none());
    }

    #[test]
    fn test_write_file_atomically_creates_and_replaces_without_leftover_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested").join("autostart.plist");
        write_file_atomically(&target, "first").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "first");

        write_file_atomically(&target, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "second");

        let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], "autostart.plist");
    }

    #[test]
    fn test_remap_msix_local_app_data_path() {
        let local_app_data: std::path::PathBuf = ["C:", "Users", "Alice", "AppData", "Local"]
            .iter()
            .collect();
        let pfn = "12345BrunoO.CipherClipboard_abc123def456";

        let log_path = local_app_data.join("cipherclipboard").join("app.log");
        let expected_log = local_app_data
            .join("Packages")
            .join(pfn)
            .join("LocalCache")
            .join("Local")
            .join("cipherclipboard")
            .join("app.log");
        assert_eq!(
            remap_msix_local_app_data_path(&log_path, &local_app_data, pfn),
            expected_log
        );

        // Case-insensitive prefix match (Windows paths).
        let lower_scripts: std::path::PathBuf = [
            "c:",
            "users",
            "alice",
            "appdata",
            "local",
            "cipherclipboard",
            "transforms",
        ]
        .iter()
        .collect();
        let expected_scripts = local_app_data
            .join("Packages")
            .join(pfn)
            .join("LocalCache")
            .join("Local")
            .join("cipherclipboard")
            .join("transforms");
        assert_eq!(
            remap_msix_local_app_data_path(&lower_scripts, &local_app_data, pfn),
            expected_scripts
        );

        // Idempotent when already inside `Packages\...`.
        assert_eq!(
            remap_msix_local_app_data_path(&expected_log, &local_app_data, pfn),
            expected_log
        );

        // Unrelated paths outside `%LOCALAPPDATA%` stay untouched.
        let other: std::path::PathBuf = ["D:", "Work", "notes.txt"].iter().collect();
        assert_eq!(
            remap_msix_local_app_data_path(&other, &local_app_data, pfn),
            other
        );

        // Empty package family name leaves path untouched.
        assert_eq!(
            remap_msix_local_app_data_path(&log_path, &local_app_data, ""),
            log_path
        );
    }

    #[test]
    fn test_format_panic_error_dialog_message_uses_resolved_log_path() {
        let custom_log: std::path::PathBuf = ["tmp", "cipherclipboard", "app.log"].iter().collect();
        let msg = format_panic_error_dialog_message("boom", Some(&custom_log));
        assert!(msg.contains("boom"));
        assert!(msg.contains(&resolve_user_visible_path(&custom_log).display().to_string()));
        assert!(!msg.contains("%LOCALAPPDATA%"));

        let fallback = format_panic_error_dialog_message("boom", None);
        assert!(fallback.contains("%LOCALAPPDATA%\\cipherclipboard\\app.log"));
    }
}
