//! Platform module: window.

use super::resolve_user_visible_path;

/// Platform-backed system tray icon handle (implemented on Windows and Linux, no-op on macOS).
pub(crate) struct SystemTrayBackend {
    #[cfg(target_os = "windows")]
    tray: super::windows::WindowsTray,
    #[cfg(target_os = "linux")]
    tray: super::linux::LinuxTray,
}

impl std::fmt::Debug for SystemTrayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemTrayBackend").finish_non_exhaustive()
    }
}

impl SystemTrayBackend {
    /// Initializes the OS system tray icon where supported (Windows and Linux) and wires
    /// click/menu events to `tray_tx` + `ctx.request_repaint()`.
    #[cfg_attr(
        not(any(target_os = "windows", target_os = "linux")),
        allow(unused_variables)
    )]
    pub(crate) fn new(
        tray_tx: &std::sync::mpsc::Sender<crate::tray::TrayAction>,
        ctx: &eframe::egui::Context,
    ) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            match Self::init_windows(tray_tx.clone(), ctx.clone()) {
                Ok(service) => Some(service),
                Err(e) => {
                    eprintln!(
                        "⚠️ Failed to initialize Windows system tray icon: {}",
                        crate::logging::sanitized_error(&e)
                    );
                    crate::logging::log_message(
                        "WARN",
                        &format!("Failed to initialize Windows system tray icon: {e}"),
                    );
                    None
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            match super::linux::LinuxTray::new(tray_tx.clone(), ctx.clone()) {
                Ok(tray) => Some(Self { tray }),
                Err(e) => {
                    eprintln!(
                        "⚠️ Failed to initialize Linux system tray icon: {}",
                        crate::logging::sanitized_error(e.as_ref())
                    );
                    crate::logging::log_message(
                        "WARN",
                        &format!("Failed to initialize Linux system tray icon: {e}"),
                    );
                    None
                }
            }
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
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
        let tray = super::windows::WindowsTray::new(&rgba, width, height, tray_tx, ctx)
            .map_err(std::io::Error::other)?;
        Ok(Self { tray })
    }

    /// True only while the shell still has a registered notification-area / `StatusNotifier` host.
    /// Rechecked when hiding in case Explorer restarted or the panel host disappeared.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn is_live(&self) -> bool {
        self.tray.is_live()
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    #[allow(clippy::unused_self)]
    pub(crate) fn is_live(&self) -> bool {
        false
    }
}

/// Stores a clone of the `egui::Context` to immediately trigger repaints on OS activation.
pub(crate) fn set_repaint_context(ctx: &eframe::egui::Context) {
    #[cfg(target_os = "macos")]
    super::macos::set_repaint_context(ctx);
    #[cfg(target_os = "windows")]
    super::windows::set_repaint_context(ctx);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = ctx;
}

/// Registers the root viewport's native window handle from `eframe::CreationContext`
/// so platform helpers (e.g. Windows tray wakeup and activation checks) never need to
/// rediscover the main window by title enumeration.
pub(crate) fn register_main_window(cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "macos")]
    super::macos::register_main_window(cc);
    #[cfg(target_os = "windows")]
    super::windows::register_main_window(cc);
    #[cfg(target_os = "linux")]
    super::backend::register_main_window(cc);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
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
        Some(super::backend::is_active())
    }
    #[cfg(target_os = "linux")]
    {
        super::backend::is_active()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Applies native window chrome styling (dark/light title bar, matching backdrop color,
/// and Windows 11 rounded corners) where supported (Windows DWM and macOS `NSWindow`).
pub(crate) fn set_title_bar_dark_mode(is_dark: bool) {
    #[cfg(target_os = "windows")]
    {
        super::windows::set_title_bar_dark_mode(is_dark);
    }
    #[cfg(target_os = "macos")]
    {
        super::macos::set_title_bar_dark_mode(is_dark);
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
        super::macos::system_accent_color()
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::system_accent_color()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Displays a native OS error dialog on startup failure where supported (Windows `MessageBoxW`).
pub(crate) fn show_startup_error_dialog(message: &str) {
    #[cfg(target_os = "windows")]
    super::windows::show_error_dialog(message);
    #[cfg(not(target_os = "windows"))]
    let _ = message;
}

#[cfg_attr(
    not(any(all(target_os = "windows", not(debug_assertions)), test)),
    allow(dead_code)
)]
pub(super) fn format_panic_error_dialog_message(
    summary: &str,
    log_path: Option<&std::path::Path>,
) -> String {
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
    super::windows::show_error_dialog(&format_panic_error_dialog_message(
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
        let _ = super::windows::activate_existing_instance(pid);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = super::backend::activate_existing_instance(pid);
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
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
pub(super) const fn default_wgpu_backends() -> eframe::wgpu::Backends {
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

/// Hides the entire application at the OS level (macOS `[NSApp hide:]`).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn hide_application() {
    #[cfg(target_os = "macos")]
    super::macos::hide_app();
}

/// Applies the platform-specific window dismissal policy when hiding the UI:
/// - On Windows, minimizes to taskbar if `minimize_to_taskbar` is enabled or if no live tray icon exists;
///   otherwise hides the viewport (`Visible(false)`) cleanly to the system tray.
/// - On macOS, invokes OS-level application hiding (`NSApp.hide`) while keeping the winit viewport
///   marked visible so `eframe` avoids the 100ms invisible-window repaint throttle and can render
///   a fresh Metal frame before unhiding.
/// - On Linux, hides the viewport (`Visible(false)`) when a live `StatusNotifier` tray host is
///   present; otherwise keeps the window mapped so it remains reachable in the taskbar and Alt+Tab.
pub(crate) fn hide_window_viewport(
    ctx: &eframe::egui::Context,
    has_live_tray: bool,
    minimize_to_taskbar: bool,
) {
    #[cfg(target_os = "windows")]
    {
        if super::should_minimize_on_hide(has_live_tray, minimize_to_taskbar) {
            if !has_live_tray && !minimize_to_taskbar {
                crate::logging::log_message(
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
    #[cfg(target_os = "linux")]
    {
        let _ = minimize_to_taskbar;
        if has_live_tray {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Visible(false));
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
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
    super::macos::wake_hidden_window_for_hotkey();
    #[cfg(target_os = "windows")]
    super::windows::wake_hidden_window_for_hotkey();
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
        if super::windows::target_is_elevated() {
            crate::logging::log_message(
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
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    super::backend::order_front_main_window();
}

/// Checks and clears any pending reopen requests triggered by OS events (e.g. Dock icon click, Windows second instance).
#[must_use]
pub(crate) fn take_reopen_requested() -> bool {
    #[cfg(target_os = "macos")]
    {
        super::macos::take_reopen_requested()
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::take_reopen_requested()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Registers OS-level activation and reopen observers (e.g. macOS Dock click, Windows second-instance listener).
pub(crate) fn setup_reopen_observer() {
    #[cfg(target_os = "macos")]
    super::macos::setup_reopen_observer();
    #[cfg(target_os = "windows")]
    super::windows::setup_reopen_observer();
}

/// Removes the OS reopen observer to prevent leaks or deadlocks on app termination.
pub(crate) fn teardown_reopen_observer() {
    #[cfg(target_os = "macos")]
    super::macos::teardown_reopen_observer();
    #[cfg(target_os = "windows")]
    super::windows::teardown_reopen_observer();
}

/// Captures the current frontmost application/window before `CipherClipboard` gains focus.
pub(crate) fn capture_active_window() {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    super::backend::capture_frontmost();
}

/// Cursor position in global screen coordinates (top-left origin, y increasing downward;
/// the primary screen's top-left is `(0, 0)`), or `None` when unavailable (Linux, a
/// headless session, or an FFI failure). Callers fall back to remembered-position behavior.
#[must_use]
pub(crate) fn cursor_screen_point() -> Option<(f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        super::macos::cursor_screen_point()
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::cursor_screen_point()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Visible (work-area) rect of the monitor containing `point`, as
/// `(x, y, width, height)` in the same top-left origin space, or `None` when no monitor
/// contains the point (fail-safe: callers keep remembered-position behavior).
#[must_use]
pub(crate) fn monitor_visible_rect_at(point: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        super::macos::monitor_visible_rect_at(point)
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::monitor_visible_rect_at(point)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = point;
        None
    }
}

/// Moves the main window so its top-left corner lands at `point` (same top-left origin
/// space). No-op on platforms or sessions where cursor placement is unavailable; the
/// window then stays at its remembered position.
pub(crate) fn move_main_window_to_top_left(point: (f64, f64)) {
    #[cfg(target_os = "macos")]
    {
        super::macos::move_main_window_to_top_left(point);
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::move_main_window_to_top_left(point);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = point;
    }
}

/// Current size of the main window in native screen units (points on macOS, physical
/// pixels on Windows) — the same unit space as the cursor/monitor coordinates. `None`
/// when unavailable; cursor placement is then skipped (fail-safe).
#[must_use]
pub(crate) fn main_window_size() -> Option<(f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        super::macos::main_window_size()
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::main_window_size()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Whether cursor-positioned window summoning is supported. Linux (and other
/// platforms) keep the remembered-position behavior — Wayland gives client apps no
/// global cursor position (spec §4).
#[must_use]
pub(crate) const fn supports_cursor_window_placement() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}
