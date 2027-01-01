// Inherited by the Windows FFI backend submodules (`autostart`, `clipboard`, `dpapi`, `drag`, `tray`).
// Pure-safe Windows submodules (such as `ocr`) explicitly opt back into `#![deny(unsafe_code)]`.
#![allow(unsafe_code)]

mod autostart;
mod clipboard;
mod dpapi;
mod drag;
mod ocr;
mod tray;

pub(super) use autostart::{autostart_status, set_autostart};
pub(super) use clipboard::{
    check_clipboard_concealed, clear_clipboard, clipboard_change_token, clipboard_source_app,
    is_clipboard_excel, log_clipboard_unhandled_diagnostics, mark_clipboard_concealed,
    read_clipboard_files, read_clipboard_text, write_clipboard_files, write_clipboard_image,
    write_clipboard_text, write_clipboard_text_formatted,
};
pub(crate) use dpapi::{dpapi_protect, dpapi_unprotect};
pub(super) use ocr::{extract_text_from_png, supports_image_ocr};
pub(crate) use tray::WindowsTray;

use crate::logging::log_message;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, IsValidSid,
    TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows_sys::Win32::System::SystemServices::SECURITY_MANDATORY_MEDIUM_RID;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, GetCurrentProcessId, GetCurrentThreadId, OpenEventW,
    OpenProcess, OpenProcessToken, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyExW, SendInput, ToUnicodeEx, VkKeyScanExW,
    HKL, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_CHAR,
    MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetCursorPos, GetForegroundWindow,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    MessageBoxW, PeekMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync,
    MB_ICONERROR, MB_OK, MSG, PM_NOREMOVE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
    SW_SHOW, SW_SHOWNOACTIVATE,
};

#[derive(Clone, Copy)]
struct CapturedWindow {
    hwnd: isize,
    pid: u32,
}

static PREVIOUS_WINDOW: Mutex<Option<CapturedWindow>> = Mutex::new(None);

fn load_previous_window() -> Option<CapturedWindow> {
    *PREVIOUS_WINDOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn store_previous_window(hwnd: isize, pid: u32) {
    *PREVIOUS_WINDOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(CapturedWindow { hwnd, pid });
}

fn clear_previous_window_if_matches(stale_hwnd: isize) {
    let mut guard = PREVIOUS_WINDOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_some_and(|w| w.hwnd == stale_hwnd) {
        *guard = None;
    }
}

/// Resolves the keyboard layout (HKL) for the thread whose layout the user is
/// currently typing with, preferring the foreground window's thread (or the
/// captured target window when our own window is foreground) over our UI thread.
///
/// # Safety
/// Call only on Windows after the Win32 subsystem is initialized. The returned
/// `HKL` is a borrowed OS handle; callers must not retain it across layout changes.
unsafe fn target_keyboard_layout() -> HKL {
    let current_pid = GetCurrentProcessId();
    let fg = GetForegroundWindow();
    let mut fg_pid = 0u32;
    let fg_thread = if fg.is_null() {
        0
    } else {
        GetWindowThreadProcessId(fg, &raw mut fg_pid)
    };

    let target_thread = if fg_thread != 0 && fg_pid != current_pid {
        fg_thread
    } else if let Some(prev) = load_previous_window() {
        let hwnd = prev.hwnd as HWND;
        if IsWindow(hwnd) != 0 {
            GetWindowThreadProcessId(hwnd, std::ptr::null_mut())
        } else {
            0
        }
    } else {
        0
    };

    let hkl = if target_thread != 0 {
        GetKeyboardLayout(target_thread)
    } else {
        std::ptr::null_mut()
    };
    if hkl.is_null() {
        GetKeyboardLayout(0)
    } else {
        hkl
    }
}

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

fn store_main_window(raw_hwnd: isize) {
    if raw_hwnd != 0 {
        MAIN_HWND.store(raw_hwnd, Ordering::Release);
    }
}

pub(super) fn register_main_window(cc: &eframe::CreationContext<'_>) {
    if let Ok(handle) = cc.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            store_main_window(win32.hwnd.get());
        }
    }
}

#[must_use]
const fn should_query_same_thread_window_title(
    window_pid: u32,
    expected_pid: u32,
    window_thread_id: u32,
    expected_thread_id: u32,
) -> bool {
    window_pid != 0
        && window_pid == expected_pid
        && window_thread_id != 0
        && window_thread_id == expected_thread_id
}

#[must_use]
const fn should_query_external_instance_window(
    pid: u32,
    current_pid: u32,
    expected_pid: Option<u32>,
) -> bool {
    if pid == 0 || pid == current_pid {
        return false;
    }
    match expected_pid {
        Some(expected) => pid == expected,
        None => true,
    }
}

fn cached_main_window() -> Option<HWND> {
    let raw = MAIN_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    let hwnd = raw as HWND;
    // SAFETY: `IsWindow` queries User32 handle validity without sending any window message.
    if unsafe { IsWindow(hwnd) != 0 } {
        Some(hwnd)
    } else {
        let _ = MAIN_HWND.compare_exchange(raw, 0, Ordering::AcqRel, Ordering::Acquire);
        None
    }
}

fn find_main_window() -> Option<HWND> {
    struct MainWindowSearch {
        current_pid: u32,
        current_tid: u32,
        found: HWND,
    }

    // SAFETY: `EnumWindows` invokes this synchronously on the calling thread; `lparam` points
    // to the caller's live stack `MainWindowSearch`. Filtering `tid == current_tid` ensures
    // `GetWindowTextW` never issues a blocking intra-process cross-thread `WM_GETTEXT`.
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut MainWindowSearch);
        let mut pid: u32 = 0;
        let tid = GetWindowThreadProcessId(hwnd, &raw mut pid);
        if should_query_same_thread_window_title(pid, ctx.current_pid, tid, ctx.current_tid) {
            let mut buf = [0u16; 64];
            let len = GetWindowTextW(
                hwnd,
                buf.as_mut_ptr(),
                i32::try_from(buf.len()).unwrap_or(0),
            );
            if let Ok(len_usize) = usize::try_from(len) {
                if len_usize > 0 {
                    let title = String::from_utf16_lossy(&buf[..len_usize]);
                    if title == "CipherClipboard" {
                        ctx.found = hwnd;
                        return 0; // stop enumeration
                    }
                }
            }
        }
        1
    }

    if let Some(hwnd) = cached_main_window() {
        return Some(hwnd);
    }

    // SAFETY: `GetCurrentProcessId` / `GetCurrentThreadId` are always safe; `enum_proc` is a valid
    // `extern "system"` callback and `search` stays alive on the stack for the synchronous call.
    let mut search = unsafe {
        MainWindowSearch {
            current_pid: GetCurrentProcessId(),
            current_tid: GetCurrentThreadId(),
            found: std::ptr::null_mut(),
        }
    };
    // SAFETY: `search` is live and uniquely borrowed for the duration of `EnumWindows`.
    unsafe {
        EnumWindows(Some(enum_proc), std::ptr::addr_of_mut!(search) as LPARAM);
    }
    if search.found.is_null() {
        None
    } else {
        MAIN_HWND.store(search.found as isize, Ordering::Release);
        Some(search.found)
    }
}

pub(super) fn order_front_main_window() {
    let Some(target_hwnd) = find_main_window() else {
        return;
    };

    // SAFETY: The HWND came from enumeration; window managers reject stale handles without dereferencing them, local PID out-pointers are valid, and any input attachment is detached.
    unsafe {
        if IsIconic(target_hwnd) != 0 {
            ShowWindow(target_hwnd, SW_RESTORE);
        } else {
            ShowWindow(target_hwnd, SW_SHOW);
        }

        let fg_hwnd = GetForegroundWindow();
        let cur_thread = GetCurrentThreadId();
        let fg_thread = if fg_hwnd.is_null() {
            0
        } else {
            let mut fg_pid: u32 = 0;
            GetWindowThreadProcessId(fg_hwnd, &raw mut fg_pid)
        };

        let attached = fg_thread != 0
            && fg_thread != cur_thread
            && AttachThreadInput(cur_thread, fg_thread, 1) != 0;

        BringWindowToTop(target_hwnd);
        SetForegroundWindow(target_hwnd);

        if attached {
            let _ = AttachThreadInput(cur_thread, fg_thread, 0);
        }
    }
}

/// Converts a screen coordinate to `i32` pixels, rounding first and falling back to
/// `0` for non-finite or out-of-range values (fail-safe placement).
#[allow(
    clippy::cast_possible_truncation,
    reason = "range-checked against i32 bounds immediately above the cast"
)]
fn f64_to_i32_pixel(value: f64) -> i32 {
    let rounded = value.round();
    if rounded.is_finite() && rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX) {
        rounded as i32
    } else {
        0
    }
}

/// Cursor position in global virtual-screen coordinates (top-left origin, y increasing
/// downward; physical pixels), or `None` when the query fails.
pub(super) fn cursor_screen_point() -> Option<(f64, f64)> {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: `point` is a live, initialized `POINT` out-parameter; `GetCursorPos` only writes to it.
    let ok = unsafe { GetCursorPos(&raw mut point) };
    if ok == 0 {
        return None;
    }
    Some((f64::from(point.x), f64::from(point.y)))
}

/// Visible (work-area) rect of the monitor nearest to `point`, as `(x, y, width, height)`
/// in virtual-screen pixels. `None` when no monitor is found or the info query fails
/// (fail-safe: callers keep remembered-position behavior).
pub(super) fn monitor_visible_rect_at(point: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    let pt = POINT {
        x: f64_to_i32_pixel(point.0),
        y: f64_to_i32_pixel(point.1),
    };
    // SAFETY: `pt` is a live, initialized `POINT`; `MonitorFromPoint` only reads it.
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    if hmon.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(0),
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dwFlags: 0,
    };
    // SAFETY: `info` is live with `cbSize` set per the API contract; `GetMonitorInfoW` only writes to it.
    let ok = unsafe { GetMonitorInfoW(hmon, &raw mut info) };
    if ok == 0 {
        return None;
    }
    let work = info.rcWork;
    Some((
        f64::from(work.left),
        f64::from(work.top),
        f64::from(work.right - work.left),
        f64::from(work.bottom - work.top),
    ))
}

/// Moves the main window so its top-left corner lands at `point` (virtual-screen pixels).
/// Called before the window is shown so it never flashes at the old position. Size,
/// z-order, and focus are untouched (`SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE`);
/// `order_front_main_window()` still performs activation.
pub(super) fn move_main_window_to_top_left(point: (f64, f64)) {
    let Some(hwnd) = find_main_window() else {
        return;
    };
    let x = f64_to_i32_pixel(point.0);
    let y = f64_to_i32_pixel(point.1);
    // SAFETY: The HWND came from our own cached/registered window (revalidated with
    // `IsWindow` in `cached_main_window`); `SetWindowPos` with `SWP_NOSIZE` preserves the
    // current size and `SWP_NOACTIVATE` leaves focus handling to `order_front_main_window`.
    let ok = unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    if ok == 0 {
        log_message("WARN", "move_main_window_to_top_left: SetWindowPos failed");
    }
}

/// Current main-window size in virtual-screen pixels (the facade's Windows unit).
pub(super) fn main_window_size() -> Option<(f64, f64)> {
    let hwnd = find_main_window()?;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` is a live, initialized `RECT` out-parameter; `GetWindowRect` only writes to it.
    let ok = unsafe { GetWindowRect(hwnd, &raw mut rect) };
    if ok == 0 {
        return None;
    }
    Some((
        f64::from(rect.right - rect.left),
        f64::from(rect.bottom - rect.top),
    ))
}

/// Makes the main window visible at the OS level as soon as the Toggle Window hotkey fires,
/// before `eframe` processes the wake-up repaint.
///
/// On Windows, `eframe` throttles repaints for invisible or minimized windows to 100 ms
/// (`INVISIBLE_WINDOW_REPAINT_INTERVAL`) because such windows do not receive
/// `RedrawRequested` events. Restoring/showing the window here flips `IsIconic` /
/// `IsWindowVisible` before the `UserEvent::RequestRepaint` is handled, so the summon is
/// painted without that artificial delay. `order_front_main_window()` on the UI thread
/// still performs the actual foreground activation.
pub(super) fn wake_hidden_window_for_hotkey() {
    let Some(target_hwnd) = cached_main_window() else {
        return;
    };

    // SAFETY: The HWND was cached from our own viewport and revalidated with `IsWindow`;
    // `ShowWindowAsync` only posts the visibility change to the owning thread, so it never
    // blocks the hotkey listener.
    unsafe {
        if IsIconic(target_hwnd) != 0 {
            ShowWindowAsync(target_hwnd, SW_RESTORE);
        } else if IsWindowVisible(target_hwnd) == 0 {
            // Do not steal focus here: `capture_active_window()` already ran and the UI
            // thread performs the guarded `SetForegroundWindow`.
            ShowWindowAsync(target_hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

pub(super) fn is_active() -> bool {
    // SAFETY: `GetForegroundWindow` is null-checked and compared against the main
    // `CipherClipboard` HWND from `find_main_window`, so hidden helper windows
    // (`tray-icon`, hotkey, tray menu host) owned by our process do not trigger
    // unintended focus-reopen wakes.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        find_main_window().is_some_and(|main_hwnd| fg == main_hwnd)
    }
}

pub(super) fn capture_frontmost() {
    // SAFETY: The foreground HWND is null-checked; the PID out-pointer references a live local and is only stored when non-zero and not our process.
    unsafe {
        let hwnd = GetForegroundWindow();
        if !hwnd.is_null() {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &raw mut pid);
            if pid != 0 && pid != GetCurrentProcessId() {
                store_previous_window(hwnd as isize, pid);
            }
        }
    }
}

pub(super) fn restore_focus() {
    let Some(prev) = load_previous_window() else {
        log_message(
            "WARN",
            "Focus restore skipped: no previously captured window",
        );
        return;
    };
    let hwnd_raw = prev.hwnd;

    // SAFETY: The target HWND was validated with `IsWindow`; `MSG` is a live zeroed local, foreground PID out-pointers are valid, and thread input is detached on every path.
    unsafe {
        let target_hwnd = hwnd_raw as HWND;
        if IsWindow(target_hwnd) == 0 {
            clear_previous_window_if_matches(hwnd_raw);
            log_message(
                "WARN",
                "Focus restore skipped: captured target window no longer exists",
            );
            return;
        }

        // A bare worker thread has no message queue and AttachThreadInput fails
        // unless both threads have one. PeekMessage creates it as a side effect.
        let mut msg = std::mem::zeroed::<MSG>();
        let _ = PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);

        let cur_thread = GetCurrentThreadId();
        let fg_hwnd = GetForegroundWindow();
        let fg_thread = if fg_hwnd.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg_hwnd, std::ptr::null_mut())
        };

        // Sharing the foreground thread's input queue relaxes the foreground
        // lock for SetForegroundWindow. Always detach afterwards.
        let attached = fg_thread != 0
            && fg_thread != cur_thread
            && AttachThreadInput(cur_thread, fg_thread, 1) != 0;

        BringWindowToTop(target_hwnd);
        let activated = SetForegroundWindow(target_hwnd) != 0;

        if attached {
            let _ = AttachThreadInput(cur_thread, fg_thread, 0);
        }

        if !activated {
            log_message(
                "WARN",
                &format!(
                    "SetForegroundWindow failed for captured target {hwnd_raw:#x} (attached={attached}, fg_thread={fg_thread}, cur_thread={cur_thread})"
                ),
            );
        }
    }
}

/// Confirms the captured target is in the foreground before synthetic keys are sent.
pub(super) fn is_target_foreground() -> bool {
    let Some(prev) = load_previous_window() else {
        return false;
    };
    // SAFETY: The foreground HWND is null-checked; the PID out-pointer is a live local and the comparison uses only scalar IDs.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        if fg == prev.hwnd as HWND {
            return true;
        }
        // Some apps replace their top-level HWND between capture and paste.
        // Accepting the captured process is still safe: never another app.
        if prev.pid == 0 {
            return false;
        }
        let mut fg_pid: u32 = 0;
        GetWindowThreadProcessId(fg, &raw mut fg_pid);
        fg_pid != 0 && fg_pid == prev.pid
    }
}

static REPAINT_CTX: Mutex<Option<eframe::egui::Context>> = Mutex::new(None);
static REOPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static REOPEN_SHUTDOWN: Mutex<Option<usize>> = Mutex::new(None);
static REOPEN_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

pub(super) fn set_repaint_context(ctx: &eframe::egui::Context) {
    if let Ok(mut lock) = REPAINT_CTX.lock() {
        *lock = Some(ctx.clone());
    }
}

fn request_repaint() {
    if let Ok(lock) = REPAINT_CTX.lock() {
        if let Some(ctx) = lock.as_ref() {
            ctx.request_repaint();
        }
    }
}

pub(super) fn take_reopen_requested() -> bool {
    REOPEN_REQUESTED.swap(false, Ordering::AcqRel)
}

fn reopen_event_name(pid: u32) -> String {
    format!("Local\\CipherClipboard_Reopen_{pid}")
}

pub(super) fn setup_reopen_observer() {
    teardown_reopen_observer();

    // SAFETY: GetCurrentProcessId is side-effect-free.
    let pid = unsafe { GetCurrentProcessId() };
    let event_name = reopen_event_name(pid);
    let name_wide: Vec<u16> = OsStr::new(&event_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: name_wide is null-terminated and live for the call.
    let reopen_event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name_wide.as_ptr()) };
    if reopen_event.is_null() {
        log_message("WARN", "Failed to create Windows reopen event");
        return;
    }

    // SAFETY: Anonymous manual-reset event with null security attributes.
    let shutdown_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if shutdown_event.is_null() {
        // SAFETY: reopen_event was checked non-null above.
        unsafe {
            CloseHandle(reopen_event);
        }
        log_message("WARN", "Failed to create Windows reopen shutdown event");
        return;
    }

    let reopen_raw = reopen_event as usize;
    let shutdown_raw = shutdown_event as usize;

    let handle = std::thread::Builder::new()
        .name("clipboard-windows-reopen".to_string())
        .spawn(move || {
            let handles = [shutdown_raw as HANDLE, reopen_raw as HANDLE];
            loop {
                // SAFETY: handles points to two valid event handles; 0 (FALSE) waits for any object.
                let wait_res = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                if wait_res == WAIT_OBJECT_0 {
                    break;
                } else if wait_res == WAIT_OBJECT_0 + 1 {
                    REOPEN_REQUESTED.store(true, Ordering::SeqCst);
                    request_repaint();
                } else {
                    break;
                }
            }
            // SAFETY: reopen_raw was created in setup_reopen_observer and is owned by this background thread.
            unsafe {
                CloseHandle(reopen_raw as HANDLE);
            }
        });

    if let Ok(handle) = handle {
        *REOPEN_SHUTDOWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(shutdown_raw);
        *REOPEN_THREAD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(handle);
    } else {
        // SAFETY: Both handles were checked non-null above and were never published to statics.
        unsafe {
            CloseHandle(reopen_event);
            CloseHandle(shutdown_event);
        }
        log_message("WARN", "Failed to spawn Windows reopen observer thread");
    }
}

pub(super) fn teardown_reopen_observer() {
    let shutdown_handle = REOPEN_SHUTDOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(raw) = shutdown_handle {
        let handle = raw as HANDLE;
        // SAFETY: handle is a live manual-reset event.
        unsafe {
            SetEvent(handle);
        }
    }

    let thread = REOPEN_THREAD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(handle) = thread {
        let _ = handle.join();
    }

    if let Some(raw) = shutdown_handle {
        let handle = raw as HANDLE;
        // SAFETY: handle is closed once after joining the background thread.
        unsafe {
            CloseHandle(handle);
        }
    }
}

fn signal_reopen_event(pid: u32) -> bool {
    let event_name = reopen_event_name(pid);
    let name_wide: Vec<u16> = OsStr::new(&event_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: name_wide is null-terminated and live for the call.
    let h_event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name_wide.as_ptr()) };
    if h_event.is_null() {
        false
    } else {
        // SAFETY: h_event is non-null and closed immediately after signaling.
        let ok = unsafe { SetEvent(h_event) };
        unsafe {
            CloseHandle(h_event);
        }
        ok != 0
    }
}

struct InstanceSearchCtx {
    current_pid: u32,
    expected_pid: Option<u32>,
    found: HWND,
    found_pid: u32,
}

// SAFETY: `EnumWindows` invokes this callback synchronously on the calling thread, so `lparam`
// is non-null, correctly aligned, and uniquely borrows the caller's live stack-local
// `InstanceSearchCtx` for the duration of the call; no callback state is retained or shared
// across threads. The title buffer is indexed only by the length `GetWindowTextW` reports.
unsafe extern "system" fn enum_instance_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut InstanceSearchCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &raw mut pid);
    if !should_query_external_instance_window(pid, ctx.current_pid, ctx.expected_pid) {
        return 1;
    }
    let mut buf = [0u16; 64];
    let len = GetWindowTextW(
        hwnd,
        buf.as_mut_ptr(),
        i32::try_from(buf.len()).unwrap_or(0),
    );
    if let Ok(len_usize) = usize::try_from(len) {
        if len_usize > 0 {
            let title = String::from_utf16_lossy(&buf[..len_usize]);
            if title == "CipherClipboard" {
                ctx.found = hwnd;
                ctx.found_pid = pid;
                return 0;
            }
        }
    }
    1
}

/// Restores and activates a found window.
fn activate_found_window(ctx: &InstanceSearchCtx) {
    if ctx.found_pid != 0 {
        // SAFETY: `AllowSetForegroundWindow` safely accepts any PID.
        unsafe {
            let _ = AllowSetForegroundWindow(ctx.found_pid);
        }
        if signal_reopen_event(ctx.found_pid) {
            return;
        }
    }
    // Fallback only when reopen IPC could not be signaled.
    // SAFETY: `ctx.found` is a non-null HWND returned by `EnumWindows`; stale HWNDs fail safely
    // in User32 calls.
    unsafe {
        if IsIconic(ctx.found) != 0 {
            ShowWindow(ctx.found, SW_RESTORE);
        } else {
            ShowWindow(ctx.found, SW_SHOW);
        }
        BringWindowToTop(ctx.found);
        SetForegroundWindow(ctx.found);
    }
}

pub(crate) fn activate_existing_instance(expected_pid: Option<u32>) -> bool {
    if let Some(pid) = expected_pid {
        // Grant the primary process permission to focus itself when it handles the reopen
        // signal via `eframe::ViewportCommand`, without mutating its Win32 show state externally.
        // SAFETY: `AllowSetForegroundWindow` safely accepts any PID.
        unsafe {
            let _ = AllowSetForegroundWindow(pid);
        }
        if signal_reopen_event(pid) {
            return true;
        }
    }

    // SAFETY: `GetCurrentProcessId` is always safe to call.
    let current_pid = unsafe { GetCurrentProcessId() };
    let mut ctx = InstanceSearchCtx {
        current_pid,
        expected_pid,
        found: std::ptr::null_mut(),
        found_pid: 0,
    };
    // SAFETY: `enum_instance_window_proc` is a valid callback whose `lparam` uniquely borrows
    // this stack-local `ctx` for the synchronous `EnumWindows` call; `addr_of_mut!` forms the raw
    // pointer without creating an aliasing reference.
    unsafe {
        EnumWindows(
            Some(enum_instance_window_proc),
            std::ptr::addr_of_mut!(ctx) as LPARAM,
        );
    }
    if ctx.found.is_null() {
        return false;
    }
    activate_found_window(&ctx);
    true
}

pub(crate) fn show_error_dialog(message: &str) {
    let msg_wide: Vec<u16> = OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let title_wide: Vec<u16> = OsStr::new("CipherClipboard Error")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: Both wide buffers are NUL-terminated by `chain(once(0))` and remain alive for the call; a null owner and the fixed flags are valid for `MessageBoxW`.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            msg_wide.as_ptr(),
            title_wide.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Returns `true` only when all four keyboard events were inserted.
pub(super) fn simulate_paste() -> bool {
    const fn key_event(vk: u16, scan: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    // SAFETY: The keyboard layout query is safe Win32; virtual-key scans are checked before use, every `INPUT` field is initialized, and `SendInput`'s count and `cbSize` match the array.
    unsafe {
        // Raw Input / Windows Terminal-style handlers read hardware scan codes
        // and drop events with wScan == 0 even when wVk is set.
        let hkl = target_keyboard_layout();
        let ctrl_scan = u16::try_from(MapVirtualKeyExW(
            u32::from(VK_CONTROL),
            MAPVK_VK_TO_VSC,
            hkl,
        ))
        .unwrap_or(0);
        let v_scan =
            u16::try_from(MapVirtualKeyExW(u32::from(VK_V), MAPVK_VK_TO_VSC, hkl)).unwrap_or(0);

        let inputs = [
            key_event(VK_CONTROL, ctrl_scan, 0),
            key_event(VK_V, v_scan, 0),
            key_event(VK_V, v_scan, KEYEVENTF_KEYUP),
            key_event(VK_CONTROL, ctrl_scan, KEYEVENTF_KEYUP),
        ];

        let inserted = SendInput(
            4,
            inputs.as_ptr(),
            i32::try_from(std::mem::size_of::<INPUT>()).unwrap_or(0),
        );
        let ok = inserted == 4;
        if !ok {
            log_message(
                "WARN",
                &format!(
                    "SendInput inserted {inserted}/4 events for auto-paste (possible UIPI block)"
                ),
            );
        }
        ok
    }
}

fn vk_is_down(vk: u16) -> bool {
    // SAFETY: `GetAsyncKeyState` takes a virtual-key code and returns key state bits.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

pub(super) fn are_modifiers_held(modifiers: global_hotkey::hotkey::Modifiers) -> bool {
    // Do not wait for `CONTROL` to be released: `simulate_paste_foreground` preserves a
    // physically held `Ctrl` key so users can hold `Ctrl` and tap Paste Next repeatedly.
    (modifiers.contains(global_hotkey::hotkey::Modifiers::SHIFT) && vk_is_down(VK_SHIFT))
        || (modifiers.contains(global_hotkey::hotkey::Modifiers::ALT) && vk_is_down(VK_MENU))
        || (modifiers.contains(global_hotkey::hotkey::Modifiers::META)
            && (vk_is_down(VK_LWIN) || vk_is_down(VK_RWIN)))
}

fn foreground_is_elevated() -> bool {
    // SAFETY: Foreground window and PID queries are null/zero checked; integrity_level fails closed.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut fg_pid: u32 = 0;
        let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
        if fg_pid == 0 {
            return false;
        }
        let self_level = integrity_level(GetCurrentProcessId())
            .unwrap_or(SECURITY_MANDATORY_MEDIUM_RID.cast_unsigned());
        super::uipi_should_skip_paste(fg_pid, integrity_level(fg_pid), self_level)
    }
}

pub(super) fn simulate_paste_foreground(
    release_modifiers: global_hotkey::hotkey::Modifiers,
) -> Result<(), &'static str> {
    const fn key_event(vk: u16, scan: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    if foreground_is_elevated() {
        return Err("target elevated");
    }

    // SAFETY: Keyboard layout lookup and SendInput use initialized INPUT structs with matching count and cbSize.
    unsafe {
        let fg = GetForegroundWindow();
        let fg_tid = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        };
        let hkl = GetKeyboardLayout(fg_tid);

        let scan_for = |vk: u16| -> u16 {
            u16::try_from(MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, hkl)).unwrap_or(0)
        };

        let mut inputs: Vec<INPUT> = Vec::with_capacity(9);
        if release_modifiers.contains(global_hotkey::hotkey::Modifiers::ALT) && vk_is_down(VK_MENU)
        {
            inputs.push(key_event(VK_MENU, scan_for(VK_MENU), KEYEVENTF_KEYUP));
        }
        if release_modifiers.contains(global_hotkey::hotkey::Modifiers::SHIFT)
            && vk_is_down(VK_SHIFT)
        {
            inputs.push(key_event(VK_SHIFT, scan_for(VK_SHIFT), KEYEVENTF_KEYUP));
        }
        if release_modifiers.contains(global_hotkey::hotkey::Modifiers::META) {
            if vk_is_down(VK_LWIN) {
                inputs.push(key_event(VK_LWIN, scan_for(VK_LWIN), KEYEVENTF_KEYUP));
            }
            if vk_is_down(VK_RWIN) {
                inputs.push(key_event(VK_RWIN, scan_for(VK_RWIN), KEYEVENTF_KEYUP));
            }
        }
        let v_scan = scan_for(VK_V);
        if vk_is_down(VK_CONTROL) {
            // Ctrl is already physically held by the user (e.g. holding Ctrl while tapping
            // Paste Next repeatedly). Sending a synthetic Ctrl UP would clear Windows' logical
            // Ctrl state while the key is still physically down, breaking the next Ctrl+<key>
            // trigger. Just tap V while Ctrl remains down.
            inputs.push(key_event(VK_V, v_scan, 0));
            inputs.push(key_event(VK_V, v_scan, KEYEVENTF_KEYUP));
        } else {
            let ctrl_scan = scan_for(VK_CONTROL);
            inputs.push(key_event(VK_CONTROL, ctrl_scan, 0));
            inputs.push(key_event(VK_V, v_scan, 0));
            inputs.push(key_event(VK_V, v_scan, KEYEVENTF_KEYUP));
            inputs.push(key_event(VK_CONTROL, ctrl_scan, KEYEVENTF_KEYUP));
        }

        let expected = u32::try_from(inputs.len()).unwrap_or(0);
        let inserted = SendInput(
            expected,
            inputs.as_ptr(),
            i32::try_from(std::mem::size_of::<INPUT>()).unwrap_or(0),
        );
        if inserted == expected {
            Ok(())
        } else {
            log_message(
                "WARN",
                &format!("SendInput inserted {inserted}/{expected} events for Paste Next"),
            );
            Err("paste simulation failed")
        }
    }
}

/// Resolves a punctuation character (e.g. `'\\'`, `'['`, `';'`) against the active
/// Windows keyboard layout via `VkKeyScanExW`.
pub(super) fn resolve_punctuation_key(ch: char) -> super::PunctuationKeyResolution {
    let Ok(code_unit) = u16::try_from(u32::from(ch)) else {
        return super::PunctuationKeyResolution::Default;
    };
    // SAFETY: `target_keyboard_layout()` returns a valid or null HKL; `VkKeyScanExW`
    // is a pure layout lookup when given a non-null HKL and BMP UTF-16 code unit.
    let packed = unsafe {
        let hkl = target_keyboard_layout();
        if hkl.is_null() {
            return super::PunctuationKeyResolution::Default;
        }
        VkKeyScanExW(code_unit, hkl)
    };
    super::decode_windows_vk_key_scan(packed)
}

/// Queries Windows (`MapVirtualKeyExW` with `MAPVK_VK_TO_CHAR`) for the actual unshifted
/// keycap printed by an OEM/punctuation `Code` on the active keyboard layout.
pub(super) fn layout_keycap_label(code: global_hotkey::hotkey::Code) -> Option<String> {
    let (vk, us_default) = super::code_to_windows_oem_vk(code)?;
    // SAFETY: `target_keyboard_layout()` returns a valid or null HKL; `MapVirtualKeyExW`
    // is a pure layout lookup when given a non-null HKL.
    let raw = unsafe {
        let hkl = target_keyboard_layout();
        if hkl.is_null() {
            return None;
        }
        MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl)
    };
    super::decode_windows_vk_to_char(raw, us_default)
}

/// Queries Windows (`VSC -> VK -> CHAR`) for the actual unshifted keycap printed by a
/// hardware scan code on the active keyboard layout.
pub(super) fn layout_scancode_keycap_label(scancode: u32, us_default: char) -> Option<String> {
    // SAFETY: `target_keyboard_layout()` returns a valid or null HKL; both `MapVirtualKeyExW`
    // calls are pure layout lookups when given a non-null HKL.
    let raw = unsafe {
        let hkl = target_keyboard_layout();
        if hkl.is_null() {
            return None;
        }
        let vk = MapVirtualKeyExW(scancode, MAPVK_VSC_TO_VK, hkl);
        if vk == 0 {
            return None;
        }
        MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl)
    };
    super::decode_windows_vk_to_char(raw, us_default)
}

/// Returns `true` when the active target thread's Windows keyboard layout produces `ù`
/// for the physical key in the US `Quote` position (French/Belgian AZERTY layouts).
pub(super) fn quote_key_is_ugrave() -> bool {
    // SAFETY: The layout query is safe Win32; the key-state and output buffers are initialized and sized, and `ToUnicodeEx` output is bounded by `buf.len()` and checked before slicing.
    unsafe {
        let hkl = target_keyboard_layout();
        if hkl.is_null() {
            return false;
        }
        let vk = MapVirtualKeyExW(0x0028, MAPVK_VSC_TO_VK, hkl);
        if vk == 0 {
            return false;
        }
        let key_state = [0u8; 256];
        let mut buf = [0u16; 4];
        let rc = ToUnicodeEx(
            vk,
            0x0028,
            key_state.as_ptr(),
            buf.as_mut_ptr(),
            i32::try_from(buf.len()).unwrap_or(0),
            0,
            hkl,
        );
        if let Ok(rc_usize) = usize::try_from(rc) {
            if rc_usize > 0 {
                let text = String::from_utf16_lossy(&buf[..rc_usize]);
                return text.chars().any(|c| c == 'ù' || c == 'Ù');
            }
        }
        false
    }
}

/// Returns the PID of the captured foreground target, or `0` if unavailable.
///
/// # Safety
/// The captured HWND is validated with `IsWindow` before the PID query; the
/// out-pointer is a live local and only non-self PIDs are returned.
unsafe fn captured_target_pid() -> u32 {
    let Some(prev) = load_previous_window() else {
        return 0;
    };
    let hwnd = prev.hwnd as HWND;
    if IsWindow(hwnd) != 0 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &raw mut pid);
        if pid != 0 && pid != GetCurrentProcessId() {
            return pid;
        }
    }
    if prev.pid != 0 && prev.pid != GetCurrentProcessId() {
        prev.pid
    } else {
        0
    }
}

// TOKEN_MANDATORY_LABEL = SID_AND_ATTRIBUTES followed inline by the SID bytes.
// Allocate a properly aligned 256-byte buffer so GetTokenInformation can store
// both the header and the inline integrity SID without ERROR_INSUFFICIENT_BUFFER.
#[repr(C, align(8))]
struct TokenIntegrityBuf([u8; 256]);

/// Extracts the integrity RID from a validated mandatory-label SID.
///
/// # Safety
/// `label` must be an initialized `TOKEN_MANDATORY_LABEL` returned by
/// `GetTokenInformation`; its SID is validated again here before dereference.
unsafe fn integrity_rid(label: &TOKEN_MANDATORY_LABEL) -> Option<u32> {
    if label.Label.Sid.is_null() || IsValidSid(label.Label.Sid) == 0 {
        return None;
    }
    let count = GetSidSubAuthorityCount(label.Label.Sid);
    if count.is_null() || *count == 0 {
        return None;
    }
    let rid = GetSidSubAuthority(label.Label.Sid, u32::from(*count - 1));
    if rid.is_null() {
        return None;
    }
    Some(*rid)
}

/// Reads the mandatory integrity level of `pid`, or `None` if it cannot be queried.
///
/// # Safety
/// All Win32 handle calls are null-checked and closed; `ret_len` is validated
/// to be at least the `TOKEN_MANDATORY_LABEL` header and no larger than the
/// 8-byte-aligned 256-byte buffer before the cast.
unsafe fn integrity_level(pid: u32) -> Option<u32> {
    if pid == 0 {
        return None;
    }
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return None;
    }
    let mut token: HANDLE = std::ptr::null_mut();
    let opened = OpenProcessToken(proc, TOKEN_QUERY, &raw mut token) != 0 && !token.is_null();
    let mut level = None;
    if opened {
        let mut buf = TokenIntegrityBuf([0u8; 256]);
        let mut ret_len = 0u32;
        let buffer_len = u32::try_from(buf.0.len()).unwrap_or(256);
        let ok = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            buf.0.as_mut_ptr().cast::<std::ffi::c_void>(),
            buffer_len,
            &raw mut ret_len,
        );
        let min_len =
            u32::try_from(std::mem::size_of::<TOKEN_MANDATORY_LABEL>()).unwrap_or(u32::MAX);
        if ok != 0 && (ret_len < min_len || ret_len > buffer_len) {
            crate::logging::log_message(
                "WARN",
                &format!("Unexpected TOKEN_MANDATORY_LABEL length {ret_len}; skipping UIPI elevation check"),
            );
        }
        if ok != 0 && ret_len >= min_len && ret_len <= buffer_len {
            let info = &*std::ptr::addr_of!(buf).cast::<TOKEN_MANDATORY_LABEL>();
            level = integrity_rid(info);
        }
        let _ = CloseHandle(token);
    }
    let _ = CloseHandle(proc);
    level
}

/// True when the captured target runs at a higher mandatory integrity level
/// than us (normally: it runs as Administrator). UIPI silently discards the
/// injected Ctrl+V across that boundary, so auto-paste must be skipped.
pub(crate) fn target_is_elevated() -> bool {
    // SAFETY: Both helper calls honor their safety contracts and query handles internally; a failed integrity query fails closed.
    unsafe {
        let target_pid = captured_target_pid();
        if target_pid == 0 {
            return false;
        }
        let self_level = integrity_level(GetCurrentProcessId())
            .unwrap_or(SECURITY_MANDATORY_MEDIUM_RID.cast_unsigned());
        // Protected / higher-integrity processes often refuse TOKEN_QUERY.
        // Fail closed: asking the user to paste manually is safer than a
        // silent drop by UIPI.
        super::uipi_should_skip_paste(target_pid, integrity_level(target_pid), self_level)
    }
}

pub(super) fn set_title_bar_dark_mode(is_dark: bool) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1: u32 = 19;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWCP_ROUND: i32 = 2;

    let Some(target_hwnd) = find_main_window() else {
        return;
    };

    let dark_val: i32 = i32::from(is_dark);
    let corner_pref: i32 = DWMWCP_ROUND;
    let caption_color: u32 = if is_dark {
        super::rgb_to_win32_colorref(32, 32, 32)
    } else {
        super::rgb_to_win32_colorref(243, 243, 243)
    };

    // SAFETY: `target_hwnd` came from enumeration, and each value is a live local 4-byte integer
    // whose pointer and size match the `DwmSetWindowAttribute` contract. Unsupported attributes on
    // older Windows versions return an error HRESULT which is safely ignored.
    unsafe {
        let attr = DWMWA_USE_IMMERSIVE_DARK_MODE.cast_unsigned();
        if DwmSetWindowAttribute(
            target_hwnd,
            attr,
            (&raw const dark_val).cast::<std::ffi::c_void>(),
            4,
        ) != 0
        {
            let _ = DwmSetWindowAttribute(
                target_hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1,
                (&raw const dark_val).cast::<std::ffi::c_void>(),
                4,
            );
        }
        let _ = DwmSetWindowAttribute(
            target_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner_pref).cast::<std::ffi::c_void>(),
            4,
        );
        let _ = DwmSetWindowAttribute(
            target_hwnd,
            DWMWA_CAPTION_COLOR,
            (&raw const caption_color).cast::<std::ffi::c_void>(),
            4,
        );
    }
}

/// Reads the live Windows DWM accent color from `HKCU\Software\Microsoft\Windows\DWM\AccentColor`.
pub(super) fn system_accent_color() -> Option<(u8, u8, u8)> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_DWORD, REG_VALUE_TYPE,
    };

    let subkey: Vec<u16> = r"Software\Microsoft\Windows\DWM"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "AccentColor"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `hkey` is a valid out-pointer.
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &raw mut hkey,
        )
    };
    if open_status != ERROR_SUCCESS || hkey.is_null() {
        return None;
    }

    let mut value_type: REG_VALUE_TYPE = 0;
    let mut abgr: u32 = 0;
    let mut data_len: u32 = 4;
    // SAFETY: `hkey` is an open registry handle, `value_name` is NUL-terminated UTF-16,
    // and `abgr` has 4 bytes of writable storage matching `data_len`.
    let query_status = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            std::ptr::null(),
            &raw mut value_type,
            (&raw mut abgr).cast::<u8>(),
            &raw mut data_len,
        )
    };
    // SAFETY: `hkey` was opened by `RegOpenKeyExW` above and is closed exactly once.
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if query_status == ERROR_SUCCESS && value_type == REG_DWORD && data_len == 4 {
        Some(super::parse_dwm_accent_abgr(abgr))
    } else {
        None
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentPackageFamilyName(
        package_family_name_length: *mut u32,
        package_family_name: *mut u16,
    ) -> i32;
}

/// Returns the MSIX `PackageFamilyName` when running as a Microsoft Store /
/// packaged desktop app, or `None` for unpackaged Win32 installations.
pub(super) fn current_package_family_name() -> Option<&'static str> {
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
    const MAX_PACKAGE_FAMILY_NAME_CHARS: u32 = 512;

    static PACKAGE_FAMILY_NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

    PACKAGE_FAMILY_NAME
        .get_or_init(|| {
            let mut len: u32 = 0;
            // SAFETY: Passing a null output pointer queries the required UTF-16
            // buffer length per the `GetCurrentPackageFamilyName` Win32 contract.
            let status = unsafe { GetCurrentPackageFamilyName(&raw mut len, std::ptr::null_mut()) };
            if status != ERROR_INSUFFICIENT_BUFFER
                || len == 0
                || len > MAX_PACKAGE_FAMILY_NAME_CHARS
            {
                return None;
            }
            let cap = usize::try_from(len).ok()?;
            let mut buf = vec![0_u16; cap];
            // SAFETY: `buf` holds `len` UTF-16 code units as requested by Win32.
            let status = unsafe { GetCurrentPackageFamilyName(&raw mut len, buf.as_mut_ptr()) };
            if status != ERROR_SUCCESS {
                return None;
            }
            let written = usize::try_from(len).ok()?.min(buf.len());
            let trimmed = buf[..written]
                .iter()
                .rposition(|&unit| unit != 0)
                .map_or(0, |idx| idx + 1);
            let name = String::from_utf16(&buf[..trimmed]).ok()?;
            (!name.is_empty()).then_some(name)
        })
        .as_deref()
}

pub(super) fn is_native_drag_active() -> bool {
    drag::is_native_drag_active()
}

pub(super) fn take_native_drag_ended() -> bool {
    drag::take_native_drag_ended()
}

pub(super) fn start_native_drag(
    payload: super::DragPayload,
    pointer_pos: eframe::egui::Pos2,
) -> Result<super::DragOutcome, super::DragError> {
    drag::start_native_drag(payload, pointer_pos)
}

#[cfg(test)]
mod tests {
    use super::tray::{
        build_tray_popup_menu, create_tray_hicon, create_tray_window, decode_v4_point, WindowsTray,
    };
    use super::{
        cached_main_window, should_query_external_instance_window,
        should_query_same_thread_window_title, store_main_window, IsWindow, MAIN_HWND,
    };
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DestroyMenu, DestroyWindow};

    #[test]
    fn test_decode_v4_point_handles_signed_coordinates_and_sentinels() {
        assert!(decode_v4_point(0).is_none());
        let all_neg_one = (usize::from(u16::MAX) << 16) | usize::from(u16::MAX);
        assert!(decode_v4_point(all_neg_one).is_none());

        let positive = (0x0438_usize << 16) | 0x0780_usize;
        let pt = decode_v4_point(positive).expect("positive packed coords should decode");
        assert_eq!((pt.x, pt.y), (1920, 1080));

        let neg_x = u16::from_ne_bytes((-200i16).to_ne_bytes());
        let neg_y = u16::from_ne_bytes((-50i16).to_ne_bytes());
        let multi_mon = (usize::from(neg_y) << 16) | usize::from(neg_x);
        let pt = decode_v4_point(multi_mon).expect("negative multi-monitor coords should decode");
        assert_eq!((pt.x, pt.y), (-200, -50));
    }

    #[test]
    fn test_windows_tray_primitives_and_cleanup() {
        let invalid = create_tray_hicon(&[0u8; 4], 16, 16);
        assert!(invalid.is_err());

        let rgba = vec![255u8; 16 * 16 * 4];
        let hicon = create_tray_hicon(&rgba, 16, 16).expect("32bpp tray icon should build");
        assert!(!hicon.is_null());

        let hwnd = create_tray_window().expect("tray helper HWND should build");
        assert!(!hwnd.is_null());
        // SAFETY: `hwnd` was created by `create_tray_window` and is validated before destruction.
        unsafe {
            assert_ne!(IsWindow(hwnd), 0);
        }

        let hmenu = build_tray_popup_menu().expect("tray popup HMENU should build");
        assert!(!hmenu.is_null());

        // SAFETY: Cleans up the Win32 resources created in this test.
        unsafe {
            assert_ne!(DestroyMenu(hmenu), 0);
            assert_ne!(DestroyWindow(hwnd), 0);
            assert_eq!(IsWindow(hwnd), 0);
            assert_ne!(DestroyIcon(hicon), 0);
        }

        // On headless CI runners Explorer may not host a notification area, so `Shell_NotifyIconW`
        // can cleanly return an error; if it succeeds, dropping `WindowsTray` must clean up.
        let (tx, _rx) = std::sync::mpsc::channel();
        let ctx = eframe::egui::Context::default();
        if let Ok(tray) = WindowsTray::new(&rgba, 16, 16, tx, ctx) {
            let live_flag = Arc::clone(&tray.icon_live);
            assert!(tray.is_live());
            drop(tray);
            assert!(!live_flag.load(Ordering::Acquire));
        }
    }

    #[test]
    fn test_window_query_thread_and_process_guards() {
        assert!(should_query_same_thread_window_title(100, 100, 200, 200));
        assert!(!should_query_same_thread_window_title(100, 100, 201, 200));
        assert!(!should_query_same_thread_window_title(101, 100, 200, 200));
        assert!(!should_query_same_thread_window_title(0, 100, 200, 200));
        assert!(!should_query_same_thread_window_title(100, 100, 0, 200));

        assert!(!should_query_external_instance_window(100, 100, None));
        assert!(!should_query_external_instance_window(100, 100, Some(100)));
        assert!(should_query_external_instance_window(200, 100, None));
        assert!(should_query_external_instance_window(200, 100, Some(200)));
        assert!(!should_query_external_instance_window(201, 100, Some(200)));
        assert!(!should_query_external_instance_window(0, 100, None));

        // Storing 0 must never overwrite the cached HWND; unpopulated cache starts empty.
        let before = MAIN_HWND.load(Ordering::Acquire);
        store_main_window(0);
        assert_eq!(MAIN_HWND.load(Ordering::Acquire), before);
        if before == 0 {
            assert!(cached_main_window().is_none());
        }
    }

    #[test]
    fn test_windows_drag_data_object_text_and_virtual_file() {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::S_OK;
        use windows::Win32::System::Com::{
            IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL, TYMED_ISTREAM,
        };
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        use windows::Win32::System::Ole::{ReleaseStgMedium, CF_UNICODETEXT};

        let payload = super::super::DragPayload {
            kind: super::super::DragPayloadKind::Text,
            suggested_filename: "clipboard-text-20261201-204509.txt".to_string(),
            file_bytes: b"hello drag".to_vec(),
            text: Some("hello drag".to_string()),
            url: None,
            png_bytes: None,
            formats: super::super::ClipboardFormats {
                rtf: Some(br"{\rtf1 hello}".to_vec()),
                html: Some(b"<b>hello</b>".to_vec()),
            },
        };
        let data_object: IDataObject = super::drag::CipherDataObject::new(payload).into();

        let hglobal_tymed = u32::try_from(TYMED_HGLOBAL.0).unwrap_or(1);
        let istream_tymed = u32::try_from(TYMED_ISTREAM.0).unwrap_or(4);

        let text_fmt = FORMATETC {
            cfFormat: CF_UNICODETEXT.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: hglobal_tymed,
        };
        // SAFETY: Exercising our own in-process COM `IDataObject` implementation.
        unsafe {
            assert_eq!(data_object.QueryGetData(&raw const text_fmt), S_OK);
            let mut text_medium = data_object.GetData(&raw const text_fmt).unwrap();
            assert_eq!(text_medium.tymed, hglobal_tymed);
            ReleaseStgMedium(&raw mut text_medium);

            for format_name in ["Rich Text Format", "HTML Format"] {
                let wide: Vec<u16> = std::ffi::OsStr::new(format_name)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let cf = u16::try_from(RegisterClipboardFormatW(PCWSTR(wide.as_ptr()))).unwrap();
                let fmt = FORMATETC {
                    cfFormat: cf,
                    ptd: std::ptr::null_mut(),
                    dwAspect: DVASPECT_CONTENT.0,
                    lindex: -1,
                    tymed: hglobal_tymed,
                };
                assert_eq!(data_object.QueryGetData(&raw const fmt), S_OK);
                let mut medium = data_object.GetData(&raw const fmt).unwrap();
                assert_eq!(medium.tymed, hglobal_tymed);
                ReleaseStgMedium(&raw mut medium);
            }

            let contents_wide: Vec<u16> = std::ffi::OsStr::new("FileContents")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let cf_contents =
                u16::try_from(RegisterClipboardFormatW(PCWSTR(contents_wide.as_ptr()))).unwrap();
            let contents_fmt = FORMATETC {
                cfFormat: cf_contents,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: 0,
                tymed: istream_tymed,
            };
            assert_eq!(data_object.QueryGetData(&raw const contents_fmt), S_OK);
            let mut contents_medium = data_object.GetData(&raw const contents_fmt).unwrap();
            assert_eq!(contents_medium.tymed, istream_tymed);
            let stream = contents_medium.u.pstm.as_ref().expect("IStream present");
            let mut buf = [0_u8; 32];
            let mut read_len = 0_u32;
            let _ = stream.Read(
                buf.as_mut_ptr().cast(),
                u32::try_from(buf.len()).unwrap(),
                Some(&raw mut read_len),
            );
            assert_eq!(&buf[..usize::try_from(read_len).unwrap()], b"hello drag");
            ReleaseStgMedium(&raw mut contents_medium);

            let fgd_wide: Vec<u16> = std::ffi::OsStr::new("FileGroupDescriptorW")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let cf_fgd =
                u16::try_from(RegisterClipboardFormatW(PCWSTR(fgd_wide.as_ptr()))).unwrap();
            let fgd_fmt = FORMATETC {
                cfFormat: cf_fgd,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: hglobal_tymed,
            };
            assert_eq!(data_object.QueryGetData(&raw const fgd_fmt), S_OK);
            let mut fgd_medium = data_object.GetData(&raw const fgd_fmt).unwrap();
            assert_eq!(fgd_medium.tymed, hglobal_tymed);
            ReleaseStgMedium(&raw mut fgd_medium);
        }
    }

    #[test]
    fn test_windows_drag_data_object_url_and_lazy_image_dib() {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::S_OK;
        use windows::Win32::System::Com::{
            IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
        };
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        use windows::Win32::System::Ole::{ReleaseStgMedium, CF_DIB, CF_UNICODETEXT};

        let hglobal_tymed = u32::try_from(TYMED_HGLOBAL.0).unwrap_or(1);

        let url_payload = super::super::DragPayload {
            kind: super::super::DragPayloadKind::Url,
            suggested_filename: "clipboard-link-20261201-204509.url".to_string(),
            file_bytes: b"[InternetShortcut]\r\nURL=https://example.com/\r\n".to_vec(),
            text: Some("https://example.com/".to_string()),
            url: Some("https://example.com/".to_string()),
            png_bytes: None,
            formats: super::super::ClipboardFormats::default(),
        };
        let url_obj: IDataObject = super::drag::CipherDataObject::new(url_payload).into();

        let png = crate::media::rgba_to_png(2, 2, &[255; 16]).unwrap();
        let img_payload = super::super::DragPayload {
            kind: super::super::DragPayloadKind::Image,
            suggested_filename: "clipboard-image-20261201-204509.png".to_string(),
            file_bytes: png.clone(),
            text: None,
            url: None,
            png_bytes: Some(png),
            formats: super::super::ClipboardFormats::default(),
        };
        let img_obj: IDataObject = super::drag::CipherDataObject::new(img_payload).into();

        // SAFETY: Exercising our own in-process COM `IDataObject` implementations.
        unsafe {
            let url_wide: Vec<u16> = std::ffi::OsStr::new("UniformResourceLocatorW")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let cf_url =
                u16::try_from(RegisterClipboardFormatW(PCWSTR(url_wide.as_ptr()))).unwrap();
            let url_fmt = FORMATETC {
                cfFormat: cf_url,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: hglobal_tymed,
            };
            let text_fmt = FORMATETC {
                cfFormat: CF_UNICODETEXT.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: hglobal_tymed,
            };
            assert_eq!(url_obj.QueryGetData(&raw const url_fmt), S_OK);
            assert_eq!(url_obj.QueryGetData(&raw const text_fmt), S_OK);
            let mut url_medium = url_obj.GetData(&raw const url_fmt).unwrap();
            assert_eq!(url_medium.tymed, hglobal_tymed);
            ReleaseStgMedium(&raw mut url_medium);

            let png_wide: Vec<u16> = std::ffi::OsStr::new("PNG")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let cf_png =
                u16::try_from(RegisterClipboardFormatW(PCWSTR(png_wide.as_ptr()))).unwrap();
            let png_fmt = FORMATETC {
                cfFormat: cf_png,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: hglobal_tymed,
            };
            let dib_fmt = FORMATETC {
                cfFormat: CF_DIB.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: hglobal_tymed,
            };
            assert_eq!(img_obj.QueryGetData(&raw const png_fmt), S_OK);
            assert_eq!(img_obj.QueryGetData(&raw const dib_fmt), S_OK);
            let mut dib_medium = img_obj.GetData(&raw const dib_fmt).unwrap();
            assert_eq!(dib_medium.tymed, hglobal_tymed);
            ReleaseStgMedium(&raw mut dib_medium);
        }
    }
}
