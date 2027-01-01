//! Cross-platform focus restoration and simulated paste automation.
//!
//! When `CipherClipboard` is summoned via a global hotkey, it takes OS window focus.
//! This module captures the active application/window *before* `CipherClipboard` takes
//! focus, and restores focus and simulates `Cmd+V` (macOS) or `Ctrl+V` (Windows/Linux)
//! when an item is chosen.

#![allow(
    clippy::missing_const_for_fn,
    reason = "platform facade functions wrap OS APIs that cannot be const fn; adding const would require unsafe wrappers"
)]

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

mod autostart;
mod clipboard_ops;
mod drag;
mod fonts;
mod hotkey_layout;
mod paste;
mod paths;
mod window;

#[cfg(target_os = "linux")]
pub(crate) use linux::QuoteHotkeyFallback;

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
/// while interacting with the taskbar/tray is common, `false` on Linux where hiding requires a
/// live tray host, and `true` on macOS).
#[must_use]
pub(crate) const fn default_hide_on_blur() -> bool {
    cfg!(target_os = "macos")
}

/// Returns `true` when the window may be hidden/minimized in the background on dismiss.
///
/// On Linux, hiding is allowed only when a live `StatusNotifierItem` tray host is active;
/// without one (e.g. vanilla GNOME without `AppIndicator`), keep the window visible in the
/// taskbar and Alt+Tab switcher so it cannot be stranded.
#[must_use]
pub(crate) const fn supports_window_hiding(has_live_tray: bool) -> bool {
    !cfg!(target_os = "linux") || has_live_tray
}

/// Returns `true` when auto-dismissing the window on focus loss is supported.
#[must_use]
pub(crate) const fn supports_hide_on_blur(has_live_tray: bool) -> bool {
    supports_window_hiding(has_live_tray)
}

/// Returns whether an `--autostart` launch should actually remain hidden once the tray
/// service has been constructed.
///
/// This is a second gate after the pre-window SNI host probe: if tray initialization
/// failed (or no live host is registered), the window must start visible.
#[must_use]
pub(crate) const fn effective_start_hidden(requested: bool, has_live_tray: bool) -> bool {
    requested && supports_window_hiding(has_live_tray)
}

/// Returns `true` when a hidden window has lost its tray recovery path and must be shown.
///
/// This rescues the window if the Linux `StatusNotifier` host disappears while hidden.
#[must_use]
pub(crate) const fn should_rescue_hidden_window(is_visible: bool, has_live_tray: bool) -> bool {
    !is_visible && !supports_window_hiding(has_live_tray)
}

/// Returns `true` when `--autostart` should launch with the main window hidden.
#[must_use]
pub(crate) fn supports_autostart_hidden() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::is_status_notifier_host_available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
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

// Re-export moved platform capabilities at the module root so callers keep using `platform::*`.

#[allow(unused_imports)]
pub(crate) use autostart::{
    autostart_path_warning, autostart_status, detect_temporary_exe_warning,
    format_linux_autostart_desktop, format_macos_launch_agent_plist, format_windows_run_command,
    is_windows_startup_approved_disabled, set_autostart, write_file_atomically, AutostartStatus,
    AUTOSTART_ARG,
};
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::extract_exe_basename;
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::is_clipboard_concealed;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::is_windows_rdp_client_exe;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::uipi_should_skip_paste;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::windows_concealed_decision;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::windows_concealed_detected;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::WindowsConcealedMarkers;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::WINDOWS_CONCEALED_DETECT_FORMATS;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::WINDOWS_CONCEALED_EMIT_FORMATS;
#[cfg(target_os = "windows")]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::WINDOWS_EXCEL_DETECT_FORMATS;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use clipboard_ops::WINDOWS_RDP_CLIENT_EXES;
#[allow(unused_imports)]
pub(crate) use clipboard_ops::{
    check_clipboard_concealed, clear_clipboard, clipboard_change_token,
    concealed_marker_limitation, concealed_marker_support, in_self_clipboard_write_settle_window,
    is_clipboard_excel, log_clipboard_unhandled_diagnostics, mark_clipboard_concealed,
    rdp_concealed_exemption_supported, read_clipboard_files, read_clipboard_text,
    record_self_clipboard_write, sanitize_formats, write_clipboard_files, write_clipboard_image,
    write_clipboard_text, write_clipboard_text_formatted, ClipboardFilesRead, ClipboardFormats,
    ClipboardTextRead, ConcealedCheck, ConcealedMarkerSupport, MAX_FORMATTED_BYTES,
};
#[allow(unused_imports)]
pub(crate) use drag::{
    build_drag_payload, build_macos_webloc, build_windows_url_shortcut, is_item_draggable,
    is_native_drag_active, native_drag_supported, rgba_to_cf_dib, rgba_to_cf_dibv5,
    start_native_drag, suggested_drag_filename, take_native_drag_ended, DragError, DragOutcome,
    DragPayload, DragPayloadKind,
};
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use fonts::windows_font_candidates;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use fonts::windows_font_candidates_for_weight;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use fonts::windows_mono_font_candidates;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use fonts::windows_symbol_font_candidates;
#[allow(unused_imports)]
pub(crate) use fonts::{
    has_tahoma_font, prefer_pixel_snapped_text, should_auto_semibold,
    system_font_candidates_for_weight, system_font_scale, system_mono_font_candidates,
    system_symbol_font_candidates, system_tahoma_font_candidates,
};
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use hotkey_layout::code_to_windows_oem_vk;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use hotkey_layout::decode_windows_vk_key_scan;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use hotkey_layout::decode_windows_vk_to_char;
#[cfg(not(target_os = "linux"))]
#[allow(unused_imports)]
pub(crate) use hotkey_layout::QuoteHotkeyFallback;
#[allow(unused_imports)]
pub(crate) use hotkey_layout::{
    layout_keycap_label, layout_scancode_keycap_label, quote_key_is_ugrave, quote_key_label,
    resolve_punctuation_key, PunctuationKeyResolution,
};
#[allow(unused_imports)]
pub(crate) use paste::{
    restore_focus_and_paste, shutdown_paste_worker, submit_paste_next, try_recv_paste_next_outcome,
    PasteNextJob, PasteNextOutcome, PasteNextPayload,
};
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use paths::remap_msix_local_app_data_path;
#[cfg(target_os = "windows")]
#[allow(unused_imports)]
pub(crate) use paths::DEFAULT_SHELL_PATH_STYLE;
#[cfg(not(target_os = "windows"))]
#[allow(unused_imports)]
pub(crate) use paths::DEFAULT_SHELL_PATH_STYLE;
#[allow(unused_imports)]
pub(crate) use paths::{
    discover_windows_shell_history_sources, ditto_default_dir, open_directory,
    resolve_user_visible_path, shell_history_description, shell_history_import_supported,
    shell_history_sources, ShellPathStyle,
};
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use window::is_app_active;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use window::parse_dwm_accent_abgr;
#[cfg(any(target_os = "windows", test))]
#[allow(unused_imports)]
pub(crate) use window::rgb_to_win32_colorref;
#[allow(unused_imports)]
pub(crate) use window::{
    activate_existing_instance, auto_paste_blocked_warning, capture_active_window,
    configure_viewport_chrome, configure_wgpu_options, cursor_screen_point, hide_application,
    hide_window_viewport, is_app_active_state, main_window_size, monitor_visible_rect_at,
    move_main_window_to_top_left, order_front_main_window, preserve_surface_on_hide,
    register_main_window, set_repaint_context, set_title_bar_dark_mode, setup_reopen_observer,
    show_panic_error_dialog, show_startup_error_dialog, supports_cursor_window_placement,
    system_accent_color, take_reopen_requested, teardown_reopen_observer,
    wake_hidden_window_for_hotkey, SystemTrayBackend,
};

#[cfg(test)]
mod tests;
