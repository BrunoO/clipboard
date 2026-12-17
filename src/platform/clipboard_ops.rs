//! Platform module: clipboard ops.

/// Returns a monotonic OS clipboard change counter when supported by the platform
/// (macOS `NSPasteboard.changeCount`, Windows `GetClipboardSequenceNumber`), allowing
/// the monitor thread to skip reading/copying unchanged clipboard payloads.
#[must_use]
pub(crate) fn clipboard_change_token() -> Option<u64> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        super::backend::clipboard_change_token()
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
        super::backend::read_clipboard_files()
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
    let res = super::backend::write_clipboard_files(file_urls);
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
        super::backend::read_clipboard_text()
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
    super::backend::log_clipboard_unhandled_diagnostics(change_token);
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
        super::backend::write_clipboard_text(text)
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
        super::backend::clear_clipboard()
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
        super::backend::write_clipboard_image(width, height, rgba, png_bytes)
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
        super::windows::check_clipboard_concealed(allow_rdp_concealed)
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let _ = allow_rdp_concealed;
        if super::backend::is_clipboard_concealed() {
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
        super::backend::is_clipboard_excel()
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
    super::backend::mark_clipboard_concealed();

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = concealed_marker_support();

    record_self_clipboard_write();
}
