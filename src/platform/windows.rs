#![allow(unsafe_code)]

use std::cell::Cell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, LocalFree, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND,
    LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, IsValidSid,
    TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::SystemServices::SECURITY_MANDATORY_MEDIUM_RID;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, GetCurrentProcessId, GetCurrentThreadId, OpenEventW,
    OpenProcess, OpenProcessToken, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyExW, SendInput, ToUnicodeEx, HKL, INPUT,
    INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK,
    VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
};
use windows_sys::Win32::UI::Shell::{
    DragQueryFileW, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_SETVERSION, NINF_KEY, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICONDATAW_0,
    NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, BringWindowToTop, ChangeWindowMessageFilterEx,
    CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, EnumWindows, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, MessageBoxW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TrackPopupMenuEx,
    TranslateMessage, GWLP_USERDATA, HICON, HMENU, MB_ICONERROR, MB_OK, MF_SEPARATOR, MF_STRING,
    MSG, MSGFLT_ALLOW, PM_NOREMOVE, SM_MENUDROPALIGNMENT, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, WM_APP,
    WM_CANCELMODE, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_NCDESTROY, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::logging::log_message;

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

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_SHOW_TRAY_MENU: u32 = WM_APP + 2;
const TRAY_ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
const TRAY_CMD_SHOW: i32 = 1;
const TRAY_CMD_SETTINGS: i32 = 2;
const TRAY_CMD_QUIT: i32 = 3;
const TRAY_CMD_SHOW_USIZE: usize = 1;
const TRAY_CMD_SETTINGS_USIZE: usize = 2;
const TRAY_CMD_QUIT_USIZE: usize = 3;

struct TrayWindowState {
    tray_tx: std::sync::mpsc::Sender<crate::tray::TrayAction>,
    ctx: eframe::egui::Context,
    hicon: HICON,
    taskbar_created_msg: u32,
    using_v4: Cell<bool>,
    menu_queued: Cell<bool>,
    menu_open: Cell<bool>,
    icon_live: Arc<AtomicBool>,
}

struct CellBoolGuard<'a>(&'a Cell<bool>);

impl Drop for CellBoolGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// Reads the per-window [`TrayWindowState`] pointer from `GWLP_USERDATA`.
///
/// # Safety
/// Must only be called on the `windows-tray` thread for a `WindowsTray` helper HWND whose
/// `GWLP_USERDATA` points to a live `TrayWindowState` owned by `run_tray_thread`.
unsafe fn tray_window_state<'a>(hwnd: HWND) -> Option<&'a TrayWindowState> {
    let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if raw == 0 {
        return None;
    }
    (raw as *const TrayWindowState).as_ref()
}

fn wide_null(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn create_tray_hicon(rgba: &[u8], width: u32, height: u32) -> Result<HICON, String> {
    let w = i32::try_from(width).map_err(|_| "Tray icon width overflow".to_string())?;
    let h = i32::try_from(height).map_err(|_| "Tray icon height overflow".to_string())?;
    let uw = usize::try_from(width).map_err(|_| "Tray icon width overflow".to_string())?;
    let uh = usize::try_from(height).map_err(|_| "Tray icon height overflow".to_string())?;
    let expected_len = uw
        .checked_mul(uh)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Tray icon buffer size overflow".to_string())?;
    if rgba.len() != expected_len {
        return Err(format!(
            "Tray icon RGBA buffer mismatch: expected {expected_len}, got {}",
            rgba.len()
        ));
    }

    let mut bgra = Vec::with_capacity(expected_len);
    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        bgra.extend_from_slice(&[b, g, r, a]);
    }

    // 1bpp AND mask, word-aligned rows, zeroed so Windows uses the 32-bpp alpha channel.
    let row_bytes = uw.div_ceil(16) * 2;
    let and_len = row_bytes
        .checked_mul(uh)
        .ok_or_else(|| "Tray icon mask size overflow".to_string())?;
    let and_mask = vec![0u8; and_len];

    // SAFETY: `and_mask` and `bgra` are live buffers sized for `(w, h)` at 32bpp.
    let hicon = unsafe {
        CreateIcon(
            std::ptr::null_mut(),
            w,
            h,
            1,
            32,
            and_mask.as_ptr(),
            bgra.as_ptr(),
        )
    };
    if hicon.is_null() {
        // SAFETY: `GetLastError` reads the calling thread's last Win32 error code.
        let err = unsafe { GetLastError() };
        return Err(format!("CreateIcon failed for tray icon (err={err})"));
    }
    Ok(hicon)
}

fn create_tray_window() -> Result<HWND, String> {
    let class_name = wide_null("CipherClipboardTrayWindow");
    let window_title = wide_null("CipherClipboardTrayWindow");

    // SAFETY: `GetModuleHandleW(null)` returns this process's HMODULE; `class_name` and
    // `window_title` live across `RegisterClassW` and `CreateWindowExW`. Uses an unshown
    // `0x0` `WS_EX_TOOLWINDOW | WS_POPUP` top-level window (never `ShowWindow` /
    // `WS_EX_LAYERED` / `SetWindowPos`) so it receives `TaskbarCreated` broadcasts and
    // hosts `TrackPopupMenuEx` without stealing pointer hits or Taskbar/Alt+Tab slots.
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        let atom = RegisterClassW(&raw const wc);
        if atom == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(format!(
                "RegisterClassW failed for tray window (err={})",
                GetLastError()
            ));
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(format!(
                "CreateWindowExW failed for tray window (err={})",
                GetLastError()
            ));
        }
        Ok(hwnd)
    }
}

fn build_notify_icon_data(hwnd: HWND, hicon: HICON, flags: u32) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: u32::try_from(std::mem::size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: flags,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: hicon,
        ..Default::default()
    };
    if (flags & NIF_TIP) != 0 {
        let tip = wide_null("CipherClipboard");
        let max_len = nid.szTip.len().saturating_sub(1);
        let copy_len = tip.len().min(max_len);
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
    }
    nid
}

/// # Safety
/// `hwnd` and `hicon` must be live handles owned by this thread.
unsafe fn register_notify_icon(hwnd: HWND, hicon: HICON) -> (bool, bool) {
    let nid = build_notify_icon_data(hwnd, hicon, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);
    if Shell_NotifyIconW(NIM_ADD, &raw const nid) == 0 {
        return (false, false);
    }
    let mut nid_version = build_notify_icon_data(hwnd, std::ptr::null_mut(), 0);
    nid_version.Anonymous = NOTIFYICONDATAW_0 {
        uVersion: NOTIFYICON_VERSION_4,
    };
    let using_v4 = Shell_NotifyIconW(NIM_SETVERSION, &raw const nid_version) != 0;
    (true, using_v4)
}

fn build_tray_popup_menu() -> Result<HMENU, String> {
    // SAFETY: Creates a popup HMENU and populates it with wide null-terminated labels;
    // destroys and frees the HMENU if any `AppendMenuW` call fails.
    unsafe {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return Err(format!("CreatePopupMenu failed (err={})", GetLastError()));
        }

        let show_label = wide_null("Show CipherClipboard");
        let settings_label = wide_null("Settings...");
        let quit_label = wide_null("Quit CipherClipboard");

        let populated = AppendMenuW(hmenu, MF_STRING, TRAY_CMD_SHOW_USIZE, show_label.as_ptr())
            != 0
            && AppendMenuW(
                hmenu,
                MF_STRING,
                TRAY_CMD_SETTINGS_USIZE,
                settings_label.as_ptr(),
            ) != 0
            && AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null()) != 0
            && AppendMenuW(hmenu, MF_STRING, TRAY_CMD_QUIT_USIZE, quit_label.as_ptr()) != 0;

        if populated {
            Ok(hmenu)
        } else {
            let err = GetLastError();
            let _ = DestroyMenu(hmenu);
            Err(format!("AppendMenuW failed for tray menu (err={err})"))
        }
    }
}

fn decode_v4_point(wparam: WPARAM) -> Option<POINT> {
    let low = u16::try_from(wparam & 0xFFFF).ok()?;
    let high = u16::try_from((wparam >> 16) & 0xFFFF).ok()?;
    let x = i32::from(i16::from_ne_bytes(low.to_ne_bytes()));
    let y = i32::from(i16::from_ne_bytes(high.to_ne_bytes()));
    if (x == 0 && y == 0) || (x == -1 && y == -1) {
        None
    } else {
        Some(POINT { x, y })
    }
}

/// # Safety
/// Must run on the `windows-tray` thread owning `hwnd` outside `WM_TRAY_CALLBACK`.
unsafe fn show_tray_popup_menu(
    hwnd: HWND,
    state: &TrayWindowState,
    wparam: WPARAM,
    using_v4: bool,
) {
    if state.menu_open.replace(true) {
        return;
    }
    let _open_guard = CellBoolGuard(&state.menu_open);

    let mut pt = POINT { x: 0, y: 0 };
    if GetCursorPos(&raw mut pt) == 0 {
        let cursor_err = GetLastError();
        if let Some(v4_pt) = using_v4.then(|| decode_v4_point(wparam)).flatten() {
            pt = v4_pt;
        } else {
            log_message(
                "WARN",
                &format!("GetCursorPos failed for tray menu (err={cursor_err})"),
            );
            return;
        }
    }

    let hmenu = match build_tray_popup_menu() {
        Ok(hmenu) => hmenu,
        Err(err) => {
            log_message("WARN", &err);
            return;
        }
    };

    // Preserve the prior non-CipherClipboard foreground window before claiming foreground
    // for the popup menu, so tray-initiated Show + auto-paste can restore focus.
    capture_frontmost();

    // Claim foreground cleanly without `AttachThreadInput` against `explorer.exe`'s XAML
    // overflow thread or showing/positioning an invisible layered window under the cursor.
    let fg_ok = SetForegroundWindow(hwnd) != 0;
    if !fg_ok {
        log_message(
            "WARN",
            &format!(
                "SetForegroundWindow returned 0 for tray menu (err={})",
                GetLastError()
            ),
        );
    }

    let align_flag = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 {
        TPM_RIGHTALIGN
    } else {
        TPM_LEFTALIGN
    };

    let selected = TrackPopupMenuEx(
        hmenu,
        align_flag | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        hwnd,
        std::ptr::null(),
    );
    let menu_err = if selected == 0 { GetLastError() } else { 0 };

    let _ = DestroyMenu(hmenu);
    // Microsoft KB135788: force task-switch completion so subsequent tray clicks behave cleanly.
    let _ = PostMessageW(hwnd, WM_NULL, 0, 0);

    log_message(
        "INFO",
        &format!(
            "Tray popup menu closed (fg_ok={fg_ok}, using_v4={using_v4}, x={}, y={}, selected={selected}, err={menu_err})",
            pt.x, pt.y
        ),
    );

    let action = match selected {
        TRAY_CMD_SHOW => Some(crate::tray::TrayAction::Show),
        TRAY_CMD_SETTINGS => Some(crate::tray::TrayAction::OpenSettings),
        TRAY_CMD_QUIT => Some(crate::tray::TrayAction::Quit),
        _ => None,
    };
    if let Some(action) = action {
        let cached_hwnd = cached_main_window();
        log_message(
            "INFO",
            &format!(
                "Tray action queued for UI thread: {action:?} (main_hwnd_cached={})",
                cached_hwnd.is_some()
            ),
        );
        let _ = state.tray_tx.send(action);
        state.ctx.request_repaint();
        if let Some(main_hwnd) = cached_hwnd {
            // SAFETY: Non-blocking `PostMessageW(WM_APP)` wakes `winit`'s message wait
            // without touching `ShowWindow` or synchronous `SendMessageW`.
            unsafe {
                let _ = PostMessageW(main_hwnd, WM_APP, 0, 0);
            }
        }
    }
}

/// # Safety
/// Invoked by Win32 message dispatch on the `windows-tray` thread for `WindowsTray` helper windows.
unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state = tray_window_state(hwnd);
    if let Some(state) = state {
        if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
            if !state.hicon.is_null() {
                let del_nid = build_notify_icon_data(hwnd, std::ptr::null_mut(), 0);
                let _ = Shell_NotifyIconW(NIM_DELETE, &raw const del_nid);
                let (live, using_v4) = register_notify_icon(hwnd, state.hicon);
                state.icon_live.store(live, Ordering::Release);
                state.using_v4.set(using_v4);
            }
            return 0;
        }
    }

    match msg {
        WM_TRAY_CALLBACK => {
            let Some(state) = state else {
                return 0;
            };
            let event = u32::try_from(lparam & 0xFFFF).unwrap_or(0);
            let using_v4 = state.using_v4.get();

            let open_menu =
                (using_v4 && event == WM_CONTEXTMENU) || (!using_v4 && event == WM_RBUTTONUP);
            if open_menu {
                // Defer `TrackPopupMenuEx` via `PostMessageW` so `WM_TRAY_CALLBACK` returns 0
                // immediately to `explorer.exe` (preventing Windows 11 overflow flyout deadlocks).
                if !state.menu_open.get()
                    && !state.menu_queued.replace(true)
                    && PostMessageW(hwnd, WM_SHOW_TRAY_MENU, wparam, isize::from(using_v4)) == 0
                {
                    state.menu_queued.set(false);
                    log_message(
                        "WARN",
                        &format!(
                            "PostMessageW(WM_SHOW_TRAY_MENU) failed (err={})",
                            GetLastError()
                        ),
                    );
                }
                return 0;
            }

            let show_window = (using_v4
                && (event == NIN_SELECT || event == NIN_KEYSELECT || event == WM_LBUTTONDBLCLK))
                || (!using_v4 && (event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK));
            if show_window {
                capture_frontmost();
                let cached_hwnd = cached_main_window();
                log_message(
                    "INFO",
                    &format!(
                        "Tray left-click queued Show for UI thread (main_hwnd_cached={})",
                        cached_hwnd.is_some()
                    ),
                );
                let _ = state.tray_tx.send(crate::tray::TrayAction::Show);
                state.ctx.request_repaint();
                if let Some(main_hwnd) = cached_hwnd {
                    let _ = PostMessageW(main_hwnd, WM_APP, 0, 0);
                }
                return 0;
            }
            0
        }
        WM_SHOW_TRAY_MENU => {
            if let Some(state) = state {
                state.menu_queued.set(false);
                show_tray_popup_menu(hwnd, state, wparam, lparam != 0);
            }
            0
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if let Some(state) = state {
                state.icon_live.store(false, Ordering::Release);
            }
            let nid = build_notify_icon_data(hwnd, std::ptr::null_mut(), 0);
            let _ = Shell_NotifyIconW(NIM_DELETE, &raw const nid);
            PostQuitMessage(0);
            0
        }
        WM_NCDESTROY => {
            // Detach `GWLP_USERDATA` before the window finishes tearing down; `run_tray_thread`
            // owns and drops the `Box<TrayWindowState>` once `DestroyWindow` returns.
            let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

type TrayInitResult = Result<(isize, Arc<AtomicBool>), String>;

fn run_tray_thread(
    rgba: &[u8],
    width: u32,
    height: u32,
    tray_tx: std::sync::mpsc::Sender<crate::tray::TrayAction>,
    ctx: eframe::egui::Context,
    init_tx: &std::sync::mpsc::SyncSender<TrayInitResult>,
) {
    let hicon = match create_tray_hicon(rgba, width, height) {
        Ok(hicon) => hicon,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let hwnd = match create_tray_window() {
        Ok(hwnd) => hwnd,
        Err(err) => {
            // SAFETY: `hicon` was created on this thread and is unused after failure.
            unsafe {
                let _ = DestroyIcon(hicon);
            }
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let taskbar_created_name = wide_null("TaskbarCreated");
    // SAFETY: `taskbar_created_name` is null-terminated; `hwnd` is owned by this thread.
    let taskbar_created_msg = unsafe {
        let taskbar_msg = RegisterWindowMessageW(taskbar_created_name.as_ptr());
        if taskbar_msg != 0 {
            let _ =
                ChangeWindowMessageFilterEx(hwnd, taskbar_msg, MSGFLT_ALLOW, std::ptr::null_mut());
        }
        let _ =
            ChangeWindowMessageFilterEx(hwnd, WM_TRAY_CALLBACK, MSGFLT_ALLOW, std::ptr::null_mut());
        taskbar_msg
    };

    let icon_live = Arc::new(AtomicBool::new(false));
    let state = Box::new(TrayWindowState {
        tray_tx,
        ctx,
        hicon,
        taskbar_created_msg,
        using_v4: Cell::new(false),
        menu_queued: Cell::new(false),
        menu_open: Cell::new(false),
        icon_live: Arc::clone(&icon_live),
    });
    // SAFETY: `state` stays pinned at a stable heap address on this stack frame until after
    // `DestroyWindow(hwnd)` finishes (which detaches `GWLP_USERDATA` in `WM_NCDESTROY`).
    unsafe {
        let _ = SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            std::ptr::from_ref(state.as_ref()) as isize,
        );
    }

    let mut registered = false;
    let mut using_v4 = false;
    for attempt in 0..5 {
        // SAFETY: `hwnd` and `hicon` are valid handles created on this thread.
        let (ok, v4) = unsafe { register_notify_icon(hwnd, hicon) };
        if ok {
            registered = true;
            using_v4 = v4;
            break;
        }
        if attempt < 4 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    if !registered {
        state.icon_live.store(false, Ordering::Release);
        // SAFETY: Cleans up thread-owned `hwnd` and `hicon` before dropping `state`.
        unsafe {
            let _ = DestroyWindow(hwnd);
            let _ = DestroyIcon(hicon);
        }
        drop(state);
        let _ = init_tx.send(Err(
            "Shell_NotifyIconW(NIM_ADD) failed (Windows shell not ready)".to_string(),
        ));
        return;
    }

    state.using_v4.set(using_v4);
    state.icon_live.store(true, Ordering::Release);
    log_message(
        "INFO",
        &format!("Windows tray icon registered on dedicated thread (using_v4={using_v4})"),
    );

    let _ = init_tx.send(Ok((hwnd as isize, icon_live)));

    // SAFETY: Standard Win32 message pump for the tray helper window owned by this thread.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            let _ = TranslateMessage(&raw const msg);
            let _ = DispatchMessageW(&raw const msg);
        }
    }

    state.icon_live.store(false, Ordering::Release);

    // SAFETY: Ensures notification icon, helper HWND, and HICON are cleaned up on the owning
    // thread before `state` is dropped.
    unsafe {
        let nid = build_notify_icon_data(hwnd, std::ptr::null_mut(), 0);
        let _ = Shell_NotifyIconW(NIM_DELETE, &raw const nid);
        if IsWindow(hwnd) != 0 {
            let _ = DestroyWindow(hwnd);
        }
        let _ = DestroyIcon(hicon);
    }
    drop(state);
}

/// Native Win32 notification-area icon and context-menu host (`NOTIFYICON_VERSION_4`)
/// running on its own dedicated `windows-tray` message-pump thread.
#[derive(Debug)]
pub(crate) struct WindowsTray {
    hwnd: isize,
    icon_live: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl WindowsTray {
    pub(crate) fn new(
        rgba: &[u8],
        width: u32,
        height: u32,
        tray_tx: std::sync::mpsc::Sender<crate::tray::TrayAction>,
        ctx: eframe::egui::Context,
    ) -> Result<Self, String> {
        // Fallback seed if `register_main_window` was not called before tray init (e.g. unit tests).
        if cached_main_window().is_none() {
            let _ = find_main_window();
        }

        let rgba_owned = rgba.to_vec();
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<TrayInitResult>(1);
        let handle = std::thread::Builder::new()
            .name("windows-tray".to_string())
            .spawn(move || {
                run_tray_thread(&rgba_owned, width, height, tray_tx, ctx, &init_tx);
            })
            .map_err(|e| format!("Failed to spawn windows-tray thread: {e}"))?;

        match init_rx.recv() {
            Ok(Ok((hwnd, icon_live))) => Ok(Self {
                hwnd,
                icon_live,
                thread: Some(handle),
            }),
            Ok(Err(err)) => {
                if handle.join().is_err() {
                    log_message("ERROR", "windows-tray thread panicked during init failure");
                }
                Err(err)
            }
            Err(_) => {
                if handle.join().is_err() {
                    log_message(
                        "ERROR",
                        "windows-tray thread panicked before startup completed",
                    );
                }
                Err("Windows tray thread exited unexpectedly during initialization".to_string())
            }
        }
    }

    pub(crate) fn is_live(&self) -> bool {
        if self.hwnd == 0 || !self.icon_live.load(Ordering::Acquire) {
            return false;
        }
        // SAFETY: `IsWindow` safely validates whether `self.hwnd` is still an active HWND.
        unsafe { IsWindow(self.hwnd as HWND) != 0 }
    }
}

impl Drop for WindowsTray {
    fn drop(&mut self) {
        self.icon_live.store(false, Ordering::Release);

        if self.hwnd != 0 {
            let hwnd = self.hwnd as HWND;
            // SAFETY: `hwnd` is owned by `windows-tray`; cancel any active popup menu modal
            // loop and post `WM_CLOSE` so `GetMessageW` exits cleanly for `join()`.
            unsafe {
                let _ = PostMessageW(hwnd, WM_CANCELMODE, 0, 0);
                if PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0 {
                    let nid = build_notify_icon_data(hwnd, std::ptr::null_mut(), 0);
                    let _ = Shell_NotifyIconW(NIM_DELETE, &raw const nid);
                }
            }
            self.hwnd = 0;
        }

        if let Some(handle) = self.thread.take() {
            if handle.join().is_err() {
                log_message("ERROR", "windows-tray thread panicked during shutdown");
            }
        }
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

    if let Ok(mut lock) = REOPEN_SHUTDOWN.lock() {
        *lock = Some(shutdown_event as usize);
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
        if let Ok(mut lock) = REOPEN_THREAD.lock() {
            *lock = Some(handle);
        }
    } else {
        // SAFETY: Both handles were checked non-null above.
        unsafe {
            CloseHandle(reopen_event);
            CloseHandle(shutdown_event);
        }
    }
}

pub(super) fn teardown_reopen_observer() {
    let shutdown_handle = REOPEN_SHUTDOWN.lock().ok().and_then(|mut lock| lock.take());
    if let Some(raw) = shutdown_handle {
        let handle = raw as HANDLE;
        // SAFETY: handle is a live manual-reset event.
        unsafe {
            SetEvent(handle);
        }
    }

    let thread = REOPEN_THREAD.lock().ok().and_then(|mut lock| lock.take());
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
    // pointer without creating an aliasing reference. Stale HWNDs fail safely in User32 calls.
    unsafe {
        EnumWindows(
            Some(enum_instance_window_proc),
            std::ptr::addr_of_mut!(ctx) as LPARAM,
        );
        if ctx.found.is_null() {
            false
        } else {
            if ctx.found_pid != 0 {
                let _ = AllowSetForegroundWindow(ctx.found_pid);
                if signal_reopen_event(ctx.found_pid) {
                    return true;
                }
            }
            // Fallback only when reopen IPC could not be signaled.
            if IsIconic(ctx.found) != 0 {
                ShowWindow(ctx.found, SW_RESTORE);
            } else {
                ShowWindow(ctx.found, SW_SHOW);
            }
            BringWindowToTop(ctx.found);
            SetForegroundWindow(ctx.found);
            true
        }
    }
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
    (modifiers.contains(global_hotkey::hotkey::Modifiers::CONTROL) && vk_is_down(VK_CONTROL))
        || (modifiers.contains(global_hotkey::hotkey::Modifiers::SHIFT) && vk_is_down(VK_SHIFT))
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
        if release_modifiers.contains(global_hotkey::hotkey::Modifiers::CONTROL)
            && vk_is_down(VK_CONTROL)
        {
            inputs.push(key_event(VK_CONTROL, scan_for(VK_CONTROL), KEYEVENTF_KEYUP));
        }

        let ctrl_scan = scan_for(VK_CONTROL);
        let v_scan = scan_for(VK_V);
        inputs.push(key_event(VK_CONTROL, ctrl_scan, 0));
        inputs.push(key_event(VK_V, v_scan, 0));
        inputs.push(key_event(VK_V, v_scan, KEYEVENTF_KEYUP));
        inputs.push(key_event(VK_CONTROL, ctrl_scan, KEYEVENTF_KEYUP));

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

fn cached_clipboard_format(cache: &AtomicU32, name: &str) -> u32 {
    let id = cache.load(Ordering::Relaxed);
    if id != 0 {
        return id;
    }
    let wide: Vec<u16> = OsStr::new(name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated and alive for the call; `RegisterClipboardFormatW` returns 0 on failure, which the caller handles.
    let registered = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
    if registered != 0 {
        cache.store(registered, Ordering::Relaxed);
    }
    registered
}

fn is_clipboard_history_excluded(history_id: u32) -> bool {
    // SAFETY: The clipboard is opened successfully, the data handle is non-null and large enough, the locked pointer is checked before dereference, and both the lock and clipboard are released.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let hmem = GetClipboardData(history_id);
        let mut excluded = false;
        if !hmem.is_null() && GlobalSize(hmem) >= std::mem::size_of::<u32>() {
            let ptr = GlobalLock(hmem).cast::<u32>();
            if !ptr.is_null() {
                excluded = *ptr == 0;
                let _ = GlobalUnlock(hmem);
            }
        }
        let _ = CloseClipboard();
        excluded
    }
}

const CF_HDROP: u32 = 15;
const MAX_WINDOWS_PATH_UTF16_LEN: usize = 32_768;

pub(super) fn clipboard_change_token() -> Option<u64> {
    // SAFETY: `GetClipboardSequenceNumber` takes no pointers and only reads a Win32 counter.
    let seq = unsafe { GetClipboardSequenceNumber() };
    (seq != 0).then(|| u64::from(seq))
}

pub(super) fn read_clipboard_files() -> super::ClipboardFilesRead {
    // SAFETY: `IsClipboardFormatAvailable` only queries the global clipboard format table.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) } == 0 {
        return super::ClipboardFilesRead::NotAvailable;
    }

    // SAFETY: `OpenClipboard` is checked; `DragQueryFileW` buffers are sized to the reported
    // length + 1 (bounded by `MAX_WINDOWS_PATH_UTF16_LEN`); `CloseClipboard` always runs.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return super::ClipboardFilesRead::Occupied;
        }
        let result = read_cf_hdrop_while_open();
        let _ = CloseClipboard();
        result
    }
}

/// # Safety
/// Caller must hold the Win32 clipboard open via `OpenClipboard`.
unsafe fn read_cf_hdrop_while_open() -> super::ClipboardFilesRead {
    let hdrop: HDROP = GetClipboardData(CF_HDROP);
    if hdrop.is_null() {
        return super::ClipboardFilesRead::Rejected;
    }

    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
    if count == 0 || (count as usize) > crate::files::MAX_FILE_REFS {
        return super::ClipboardFilesRead::Rejected;
    }

    let mut urls = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let char_len = DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0) as usize;
        if char_len == 0 || char_len > MAX_WINDOWS_PATH_UTF16_LEN {
            return super::ClipboardFilesRead::Rejected;
        }
        let mut buf = vec![0u16; char_len + 1];
        let written = DragQueryFileW(
            hdrop,
            idx,
            buf.as_mut_ptr(),
            u32::try_from(buf.len()).unwrap_or(u32::MAX),
        ) as usize;
        if written == 0 || written > char_len {
            return super::ClipboardFilesRead::Rejected;
        }
        let Ok(path) = String::from_utf16(&buf[..written]) else {
            return super::ClipboardFilesRead::Rejected;
        };
        let Ok(url) = crate::files::windows_path_to_file_url(&path) else {
            return super::ClipboardFilesRead::Rejected;
        };
        urls.push(url);
    }

    if crate::files::serialize_file_urls(&urls).is_err() {
        return super::ClipboardFilesRead::Rejected;
    }
    super::ClipboardFilesRead::Files(urls)
}

pub(super) fn write_clipboard_files(file_urls: &[String]) -> Result<(), String> {
    if crate::files::serialize_file_urls(file_urls).is_err() {
        return Err("File reference list is invalid or exceeds size limits.".to_string());
    }

    let mut paths = Vec::with_capacity(file_urls.len());
    for raw in file_urls {
        let path = crate::files::file_url_to_windows_path(raw)
            .map_err(|_| "File reference cannot be represented as a Windows path.".to_string())?;
        paths.push(path);
    }
    let payload = crate::files::build_windows_cf_hdrop_bytes(&paths)
        .map_err(|_| "Failed to encode Windows file list payload.".to_string())?;

    // SAFETY: `OpenClipboard` is retried and checked; `GlobalAlloc`/`GlobalLock`/`GlobalUnlock`
    // are checked; `hmem` is freed if `SetClipboardData` fails; `CloseClipboard` always runs.
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !opened {
            return Err("System clipboard is currently busy.".to_string());
        }

        let write_result = write_cf_hdrop_while_open(&payload);
        let _ = CloseClipboard();
        write_result
    }
}

/// # Safety
/// Caller must hold the Win32 clipboard open via `OpenClipboard`.
unsafe fn write_cf_hdrop_while_open(payload: &[u8]) -> Result<(), String> {
    if EmptyClipboard() == 0 {
        return Err("Failed to clear Windows clipboard.".to_string());
    }

    let hmem = GlobalAlloc(GMEM_MOVEABLE, payload.len());
    if hmem.is_null() {
        return Err("Failed to allocate clipboard memory.".to_string());
    }

    let ptr = GlobalLock(hmem);
    if ptr.is_null() {
        let _ = GlobalFree(hmem);
        return Err("Failed to lock clipboard memory.".to_string());
    }

    std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr.cast::<u8>(), payload.len());
    let _ = GlobalUnlock(hmem);

    if SetClipboardData(CF_HDROP, hmem).is_null() {
        let _ = GlobalFree(hmem);
        return Err("Failed to write file references to Windows clipboard.".to_string());
    }
    Ok(())
}

pub(super) fn is_clipboard_concealed() -> bool {
    static EXCLUDE_FMT: AtomicU32 = AtomicU32::new(0);
    static IGNORE_FMT: AtomicU32 = AtomicU32::new(0);
    static HISTORY_FMT: AtomicU32 = AtomicU32::new(0);

    let exclude_id =
        cached_clipboard_format(&EXCLUDE_FMT, super::WINDOWS_CONCEALED_DETECT_FORMATS[0]);
    // SAFETY: The format atom was registered earlier in this call (0 is guarded); `IsClipboardFormatAvailable` only reads a global format table.
    let exclude_available =
        exclude_id != 0 && unsafe { IsClipboardFormatAvailable(exclude_id) } != 0;
    if exclude_available {
        return true;
    }

    let ignore_id =
        cached_clipboard_format(&IGNORE_FMT, super::WINDOWS_CONCEALED_DETECT_FORMATS[1]);
    // SAFETY: The format atom was registered earlier in this call (0 is guarded); `IsClipboardFormatAvailable` only reads a global format table.
    let ignore_available = ignore_id != 0 && unsafe { IsClipboardFormatAvailable(ignore_id) } != 0;
    if ignore_available {
        return true;
    }

    // Windows 10/11 Clipboard History API: apps set CanIncludeInClipboardHistory = DWORD(0)
    // to mark sensitive items as excluded from clipboard history.
    let history_id =
        cached_clipboard_format(&HISTORY_FMT, super::WINDOWS_CONCEALED_DETECT_FORMATS[2]);
    // SAFETY: The format atom was registered earlier in this call (0 is guarded); `IsClipboardFormatAvailable` only reads a global format table.
    let history_excluded = history_id != 0
        && unsafe { IsClipboardFormatAvailable(history_id) } != 0
        && is_clipboard_history_excluded(history_id);

    super::windows_concealed_detected(exclude_available, ignore_available, history_excluded)
}

pub(super) fn is_clipboard_excel() -> bool {
    static XML_SPREADSHEET_FMT: AtomicU32 = AtomicU32::new(0);
    static BIFF12_FMT: AtomicU32 = AtomicU32::new(0);
    static BIFF8_FMT: AtomicU32 = AtomicU32::new(0);

    let formats = [
        (&XML_SPREADSHEET_FMT, super::WINDOWS_EXCEL_DETECT_FORMATS[0]),
        (&BIFF12_FMT, super::WINDOWS_EXCEL_DETECT_FORMATS[1]),
        (&BIFF8_FMT, super::WINDOWS_EXCEL_DETECT_FORMATS[2]),
    ];
    for (cache, name) in formats {
        let fmt_id = cached_clipboard_format(cache, name);
        // SAFETY: `fmt_id != 0` was registered earlier; `IsClipboardFormatAvailable` only reads the global format table.
        if fmt_id != 0 && unsafe { IsClipboardFormatAvailable(fmt_id) } != 0 {
            return true;
        }
    }
    false
}

/// Appends Windows privacy clipboard formats without clearing the text just written:
/// - `ExcludeClipboardContentFromMonitorProcessing` (prevents clipboard monitors)
/// - `CanIncludeInClipboardHistory` = 0 (blocks Win+V local history)
/// - `CanUploadClipboardContentToCloud` = 0 (blocks Windows Cloud Clipboard sync)
pub(super) fn mark_clipboard_concealed() {
    static EXCLUDE_FMT: AtomicU32 = AtomicU32::new(0);
    static HISTORY_FMT: AtomicU32 = AtomicU32::new(0);
    static CLOUD_FMT: AtomicU32 = AtomicU32::new(0);

    /// Registers a zero DWORD clipboard format, reusing a cached format ID.
    ///
    /// # Safety
    /// The caller must hold the clipboard open; allocation, locking, and
    /// `SetClipboardData` are checked and any unowned global is freed.
    unsafe fn set_zero_dword_format(cache: &AtomicU32, name: &str) {
        let fmt = cached_clipboard_format(cache, name);
        if fmt == 0 {
            return;
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<u32>());
        if hmem.is_null() {
            return;
        }
        let ptr = GlobalLock(hmem).cast::<u32>();
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return;
        }
        *ptr = 0;
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(fmt, hmem).is_null() {
            let _ = GlobalFree(hmem);
        }
    }

    // SAFETY: `OpenClipboard` is checked, zero-DWORD helpers run only while the clipboard is open, and `CloseClipboard` always runs.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return;
        }
        set_zero_dword_format(&EXCLUDE_FMT, super::WINDOWS_CONCEALED_EMIT_FORMATS[0]);
        set_zero_dword_format(&HISTORY_FMT, super::WINDOWS_CONCEALED_EMIT_FORMATS[1]);
        set_zero_dword_format(&CLOUD_FMT, super::WINDOWS_CONCEALED_EMIT_FORMATS[2]);
        let _ = CloseClipboard();
    }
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

    let Some(target_hwnd) = find_main_window() else {
        return;
    };

    // SAFETY: The HWND came from enumeration, the value is a live local i32, and the pointer/size passed to `DwmSetWindowAttribute` match that storage.
    unsafe {
        let value: i32 = i32::from(is_dark);
        let attr = DWMWA_USE_IMMERSIVE_DARK_MODE.cast_unsigned();
        if DwmSetWindowAttribute(
            target_hwnd,
            attr,
            std::ptr::addr_of!(value).cast::<std::ffi::c_void>(),
            4,
        ) != 0
        {
            let _ = DwmSetWindowAttribute(
                target_hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1,
                std::ptr::addr_of!(value).cast::<std::ffi::c_void>(),
                4,
            );
        }
    }
}

const DPAPI_ENTROPY: &[u8] = b"CipherClipboard-DPAPI-v1";

/// Encrypts `plaintext` with DPAPI using the application entropy.
///
/// # Errors
/// Returns an [`std::io::Error`] if the input is too large for DPAPI or `CryptProtectData` fails.
pub(crate) fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    let in_len = u32::try_from(plaintext.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let entropy_len = u32::try_from(DPAPI_ENTROPY.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_len,
        pbData: plaintext.as_ptr().cast_mut(),
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_len,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    // SAFETY: `pDataIn` and `pEntropy` are input-only per the DPAPI contract; the `.cast_mut()` calls only satisfy `CRYPT_INTEGER_BLOB`'s `*mut u8` field type and are never written through. Both input slices live for the whole call with checked lengths, output is initialized null, and the out-blob buffer is owned by us until `LocalFree`.
    let ok = unsafe {
        CryptProtectData(
            &raw const in_blob,
            std::ptr::null(),
            &raw const entropy_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(std::io::Error::last_os_error());
    }

    let out_len = usize::try_from(out_blob.cbData).unwrap_or(0);
    // SAFETY: The output pointer was checked non-null and `out_len` comes from `cbData`; the bytes are copied before the owned buffer is freed once.
    let ciphertext = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_len);
        let copied = slice.to_vec();
        let _ = LocalFree(out_blob.pbData.cast::<std::ffi::c_void>());
        copied
    };
    Ok(ciphertext)
}

/// Decrypts DPAPI ciphertext produced by [`dpapi_protect`].
///
/// # Errors
/// Returns an [`std::io::Error`] if the input is too large for DPAPI, `CryptUnprotectData`
/// fails, or the ciphertext was not produced with the application entropy.
pub(crate) fn dpapi_unprotect(
    ciphertext: &[u8],
) -> Result<zeroize::Zeroizing<Vec<u8>>, std::io::Error> {
    use zeroize::Zeroize;

    let in_len = u32::try_from(ciphertext.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let entropy_len = u32::try_from(DPAPI_ENTROPY.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_len,
        pbData: ciphertext.as_ptr().cast_mut(),
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_len,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    // SAFETY: `pDataIn` and `pEntropy` are input-only per the DPAPI contract; the `.cast_mut()` calls only satisfy `CRYPT_INTEGER_BLOB`'s `*mut u8` field type and are never written through. Both input slices live for the whole call with checked lengths, output is initialized null, and the plaintext buffer is owned by us until `LocalFree`.
    let ok = unsafe {
        CryptUnprotectData(
            &raw const in_blob,
            std::ptr::null_mut(),
            &raw const entropy_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(std::io::Error::last_os_error());
    }

    let out_len = usize::try_from(out_blob.cbData).unwrap_or(0);
    // SAFETY: The output pointer was checked non-null and `out_len` comes from `cbData`; bytes are copied into `Zeroizing`, zeroed, then the owned buffer is freed once.
    let plaintext = unsafe {
        let slice = std::slice::from_raw_parts_mut(out_blob.pbData, out_len);
        let copied = zeroize::Zeroizing::new(slice.to_vec());
        slice.zeroize();
        let _ = LocalFree(out_blob.pbData.cast::<std::ffi::c_void>());
        copied
    };
    Ok(plaintext)
}

static OCR_SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(super) fn supports_image_ocr() -> bool {
    *OCR_SUPPORTED.get_or_init(|| OcrEngine::TryCreateFromUserProfileLanguages().is_ok())
}

pub(super) fn extract_text_from_png(png_bytes: &[u8]) -> Result<String, String> {
    if png_bytes.is_empty() {
        return Err("Image payload is empty".to_string());
    }

    let (width, height, mut bgra) =
        crate::media::png_to_rgba(png_bytes).map_err(|e| format!("Failed to decode PNG: {e}"))?;

    let (chunks, _) = bgra.as_chunks_mut::<4>();
    for pixel in chunks {
        pixel.swap(0, 2);
    }

    let width_i32 =
        i32::try_from(width).map_err(|_| "Image width exceeds integer limit".to_string())?;
    let height_i32 =
        i32::try_from(height).map_err(|_| "Image height exceeds integer limit".to_string())?;

    let writer =
        DataWriter::new().map_err(|e| format!("Failed to create Windows DataWriter: {e}"))?;
    writer
        .WriteBytes(&bgra)
        .map_err(|e| format!("Failed to write image buffer: {e}"))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|e| format!("Failed to detach image buffer: {e}"))?;

    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width_i32,
        height_i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| format!("Failed to create SoftwareBitmap: {e}"))?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|e| format!("No OCR language pack installed for user profile: {e}"))?;

    let op = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("Failed to start OCR operation: {e}"))?;

    let result = op
        .join()
        .map_err(|e| format!("OCR recognition failed: {e}"))?;

    let text = result
        .Text()
        .map_err(|e| format!("Failed to retrieve OCR text: {e}"))?
        .to_string();

    Ok(text.replace("\r\n", "\n"))
}

// ---------------------------------------------------------------------------
// Outbound native drag-and-drop (OLE DoDragDrop + multi-format IDataObject)
// ---------------------------------------------------------------------------

#[allow(clippy::ref_as_ptr, clippy::inline_always)]
mod drag_out {
    use std::cell::{Cell, OnceCell};
    use std::ffi::OsStr;
    use std::mem::ManuallyDrop;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use windows::core::{implement, Error, Ref, Result as WinResult, BOOL, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{
        GlobalFree, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
        DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED, E_NOTIMPL, E_OUTOFMEMORY, E_UNEXPECTED, HGLOBAL,
        S_FALSE, S_OK,
    };
    use windows::Win32::System::Com::{
        IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumFORMATETC_Impl,
        IEnumSTATDATA, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0,
        TYMED_HGLOBAL, TYMED_ISTREAM,
    };
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, CF_DIB,
        CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::{
        SHCreateMemStream, FD_FILESIZE, FILEDESCRIPTORW, FILEGROUPDESCRIPTORW,
    };

    use super::super::{DragError, DragOutcome, DragPayload, DragPayloadKind};

    static NATIVE_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
    static NATIVE_DRAG_ENDED: AtomicBool = AtomicBool::new(false);

    struct ActiveDragGuard;
    impl Drop for ActiveDragGuard {
        fn drop(&mut self) {
            NATIVE_DRAG_ACTIVE.store(false, Ordering::Release);
            NATIVE_DRAG_ENDED.store(true, Ordering::Release);
        }
    }

    pub(super) fn is_native_drag_active() -> bool {
        NATIVE_DRAG_ACTIVE.load(Ordering::Acquire)
    }

    pub(super) fn take_native_drag_ended() -> bool {
        NATIVE_DRAG_ENDED.swap(false, Ordering::AcqRel)
    }

    fn cached_format(cache: &AtomicU32, name: &str) -> u16 {
        let cached = cache.load(Ordering::Relaxed);
        if cached != 0 {
            return u16::try_from(cached).unwrap_or(0);
        }
        let wide: Vec<u16> = OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a valid null-terminated UTF-16 string.
        let id = unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) };
        if id != 0 {
            cache.store(id, Ordering::Relaxed);
        }
        u16::try_from(id).unwrap_or(0)
    }

    fn cf_file_descriptor_w() -> u16 {
        static FMT: AtomicU32 = AtomicU32::new(0);
        cached_format(&FMT, "FileGroupDescriptorW")
    }

    fn cf_file_contents() -> u16 {
        static FMT: AtomicU32 = AtomicU32::new(0);
        cached_format(&FMT, "FileContents")
    }

    fn cf_inet_url_w() -> u16 {
        static FMT: AtomicU32 = AtomicU32::new(0);
        cached_format(&FMT, "UniformResourceLocatorW")
    }

    fn cf_png() -> u16 {
        static FMT: AtomicU32 = AtomicU32::new(0);
        cached_format(&FMT, "PNG")
    }

    fn alloc_hglobal(bytes: &[u8]) -> WinResult<HGLOBAL> {
        // SAFETY: `GlobalAlloc` + `GlobalLock` + `copy_nonoverlapping` + `GlobalUnlock`
        // copies `bytes` into a freshly allocated moveable global handle.
        unsafe {
            let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let ptr = GlobalLock(hglobal);
            if ptr.is_null() {
                let _ = GlobalFree(Some(hglobal));
                return Err(Error::from(E_OUTOFMEMORY));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
            let _ = GlobalUnlock(hglobal);
            Ok(hglobal)
        }
    }

    fn utf16_nul_bytes(text: &str) -> Vec<u8> {
        let wide: Vec<u16> = OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut out = Vec::with_capacity(wide.len() * 2);
        for unit in wide {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    fn build_file_group_descriptor_hglobal(filename: &str, file_size: u64) -> WinResult<HGLOBAL> {
        let mut fgd = FILEGROUPDESCRIPTORW {
            cItems: 1,
            fgd: [FILEDESCRIPTORW::default(); 1],
        };
        let desc = &mut fgd.fgd[0];
        desc.dwFlags = u32::try_from(FD_FILESIZE.0).unwrap_or(0);
        desc.nFileSizeHigh = u32::try_from(file_size >> 32).unwrap_or(0);
        desc.nFileSizeLow = u32::try_from(file_size & 0xFFFF_FFFF).unwrap_or(0);

        let mut name_buf = [0_u16; 260];
        let max_chars = name_buf.len().saturating_sub(1);
        for (idx, unit) in OsStr::new(filename)
            .encode_wide()
            .take(max_chars)
            .enumerate()
        {
            name_buf[idx] = unit;
        }
        desc.cFileName = name_buf;

        let size = std::mem::size_of::<FILEGROUPDESCRIPTORW>();
        // SAFETY: `FILEGROUPDESCRIPTORW` is a plain-old-data C struct initialized via `Default`.
        let bytes = unsafe { std::slice::from_raw_parts((&raw const fgd).cast::<u8>(), size) };
        alloc_hglobal(bytes)
    }

    fn make_formatetc(cf: u16, tymed: u32, lindex: i32) -> FORMATETC {
        FORMATETC {
            cfFormat: cf,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex,
            tymed,
        }
    }

    #[implement(IEnumFORMATETC)]
    struct CipherFormatEnumerator {
        formats: Vec<FORMATETC>,
        index: Cell<usize>,
    }

    impl IEnumFORMATETC_Impl for CipherFormatEnumerator_Impl {
        fn Next(&self, celt: u32, rgelt: *mut FORMATETC, pceltfetched: *mut u32) -> HRESULT {
            if rgelt.is_null() {
                return E_UNEXPECTED;
            }
            let requested = usize::try_from(celt).unwrap_or(0);
            let mut fetched = 0_usize;
            let mut cur = self.index.get();

            while fetched < requested && cur < self.formats.len() {
                // SAFETY: Caller guarantees `rgelt` points to at least `celt` `FORMATETC` slots.
                unsafe {
                    rgelt.add(fetched).write(self.formats[cur]);
                }
                fetched += 1;
                cur += 1;
            }
            self.index.set(cur);

            if !pceltfetched.is_null() {
                // SAFETY: Caller passed a valid out-pointer.
                unsafe {
                    *pceltfetched = u32::try_from(fetched).unwrap_or(0);
                }
            }
            if fetched == requested {
                S_OK
            } else {
                S_FALSE
            }
        }

        fn Skip(&self, celt: u32) -> WinResult<()> {
            let skip = usize::try_from(celt).unwrap_or(0);
            let next = self.index.get().saturating_add(skip);
            if next <= self.formats.len() {
                self.index.set(next);
                Ok(())
            } else {
                self.index.set(self.formats.len());
                Err(Error::from(S_FALSE))
            }
        }

        fn Reset(&self) -> WinResult<()> {
            self.index.set(0);
            Ok(())
        }

        fn Clone(&self) -> WinResult<IEnumFORMATETC> {
            Ok(CipherFormatEnumerator {
                formats: self.formats.clone(),
                index: Cell::new(self.index.get()),
            }
            .into())
        }
    }

    #[implement(IDataObject)]
    pub(super) struct CipherDataObject {
        payload: DragPayload,
        dib_bytes: OnceCell<Option<Vec<u8>>>,
        formats: Vec<FORMATETC>,
        cf_fgd: u16,
        cf_contents: u16,
        cf_url: u16,
        cf_png: u16,
    }

    impl CipherDataObject {
        pub(super) fn new(payload: DragPayload) -> Self {
            let cf_fgd = cf_file_descriptor_w();
            let cf_contents = cf_file_contents();
            let cf_url = cf_inet_url_w();
            let cf_png = cf_png();

            let hglobal_tymed = u32::try_from(TYMED_HGLOBAL.0).unwrap_or(1);
            let istream_tymed = u32::try_from(TYMED_ISTREAM.0).unwrap_or(4);

            // Advertise in-memory paste formats FIRST, followed by lazy virtual-file formats.
            let mut formats = Vec::new();
            match payload.kind {
                DragPayloadKind::Url => {
                    if cf_url != 0 && payload.url.is_some() {
                        formats.push(make_formatetc(cf_url, hglobal_tymed, -1));
                    }
                    if payload.text.is_some() {
                        formats.push(make_formatetc(CF_UNICODETEXT.0, hglobal_tymed, -1));
                    }
                }
                DragPayloadKind::Text => {
                    if payload.text.is_some() {
                        formats.push(make_formatetc(CF_UNICODETEXT.0, hglobal_tymed, -1));
                    }
                }
                DragPayloadKind::Image => {
                    if payload.png_bytes.is_some() {
                        if cf_png != 0 {
                            formats.push(make_formatetc(cf_png, hglobal_tymed, -1));
                        }
                        formats.push(make_formatetc(CF_DIB.0, hglobal_tymed, -1));
                    }
                }
            }
            if cf_fgd != 0 && cf_contents != 0 {
                formats.push(make_formatetc(cf_fgd, hglobal_tymed, -1));
                formats.push(make_formatetc(cf_contents, istream_tymed, 0));
            }

            Self {
                payload,
                dib_bytes: OnceCell::new(),
                formats,
                cf_fgd,
                cf_contents,
                cf_url,
                cf_png,
            }
        }

        fn matches_format(&self, req: &FORMATETC) -> Result<&FORMATETC, HRESULT> {
            if (req.dwAspect & DVASPECT_CONTENT.0) == 0 {
                return Err(DV_E_FORMATETC);
            }
            for fmt in &self.formats {
                if fmt.cfFormat == req.cfFormat {
                    if fmt.cfFormat == self.cf_contents && req.lindex != 0 && req.lindex != -1 {
                        return Err(DV_E_LINDEX);
                    }
                    if (req.tymed & fmt.tymed) == 0 {
                        return Err(DV_E_TYMED);
                    }
                    return Ok(fmt);
                }
            }
            Err(DV_E_FORMATETC)
        }
    }

    impl IDataObject_Impl for CipherDataObject_Impl {
        fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
            if pformatetcin.is_null() {
                return Err(Error::from(DV_E_FORMATETC));
            }
            // SAFETY: Validated non-null input pointer from COM caller.
            let req = unsafe { *pformatetcin };
            self.matches_format(&req).map_err(Error::from)?;

            let hglobal_tymed = u32::try_from(TYMED_HGLOBAL.0).unwrap_or(1);
            let istream_tymed = u32::try_from(TYMED_ISTREAM.0).unwrap_or(4);

            if req.cfFormat == CF_UNICODETEXT.0 {
                let text = self
                    .payload
                    .text
                    .as_deref()
                    .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
                let hglobal = alloc_hglobal(&utf16_nul_bytes(text))?;
                return Ok(STGMEDIUM {
                    tymed: hglobal_tymed,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }

            if self.cf_url != 0 && req.cfFormat == self.cf_url {
                let url = self
                    .payload
                    .url
                    .as_deref()
                    .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
                let hglobal = alloc_hglobal(&utf16_nul_bytes(url))?;
                return Ok(STGMEDIUM {
                    tymed: hglobal_tymed,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }

            if self.cf_png != 0 && req.cfFormat == self.cf_png {
                let png = self
                    .payload
                    .png_bytes
                    .as_deref()
                    .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
                let hglobal = alloc_hglobal(png)?;
                return Ok(STGMEDIUM {
                    tymed: hglobal_tymed,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }

            if req.cfFormat == CF_DIB.0 {
                let dib = self
                    .dib_bytes
                    .get_or_init(|| {
                        let png = self.payload.png_bytes.as_deref()?;
                        let (w, h, rgba) = crate::media::png_to_rgba(png).ok()?;
                        super::super::rgba_to_cf_dib(w, h, &rgba).ok()
                    })
                    .as_deref()
                    .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
                let hglobal = alloc_hglobal(dib)?;
                return Ok(STGMEDIUM {
                    tymed: hglobal_tymed,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }

            if self.cf_fgd != 0 && req.cfFormat == self.cf_fgd {
                let file_size = u64::try_from(self.payload.file_bytes.len()).unwrap_or(0);
                let hglobal = build_file_group_descriptor_hglobal(
                    &self.payload.suggested_filename,
                    file_size,
                )?;
                return Ok(STGMEDIUM {
                    tymed: hglobal_tymed,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }

            if self.cf_contents != 0 && req.cfFormat == self.cf_contents {
                // SAFETY: `SHCreateMemStream` copies the slice into a COM-managed memory stream.
                let stream = unsafe { SHCreateMemStream(Some(&self.payload.file_bytes)) }
                    .ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
                return Ok(STGMEDIUM {
                    tymed: istream_tymed,
                    u: STGMEDIUM_0 {
                        pstm: ManuallyDrop::new(Some(stream)),
                    },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            }

            Err(Error::from(DV_E_FORMATETC))
        }

        fn GetDataHere(
            &self,
            _pformatetc: *const FORMATETC,
            _pmedium: *mut STGMEDIUM,
        ) -> WinResult<()> {
            Err(Error::from(E_NOTIMPL))
        }

        fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
            if pformatetc.is_null() {
                return DV_E_FORMATETC;
            }
            // SAFETY: Validated non-null input pointer from COM caller.
            let req = unsafe { *pformatetc };
            match self.matches_format(&req) {
                Ok(_) => S_OK,
                Err(hr) => hr,
            }
        }

        fn GetCanonicalFormatEtc(
            &self,
            _pformatectin: *const FORMATETC,
            pformatetcout: *mut FORMATETC,
        ) -> HRESULT {
            if !pformatetcout.is_null() {
                // SAFETY: Caller passed a valid out-pointer.
                unsafe {
                    (*pformatetcout).ptd = std::ptr::null_mut();
                }
            }
            windows::Win32::Foundation::DATA_S_SAMEFORMATETC
        }

        fn SetData(
            &self,
            _pformatetc: *const FORMATETC,
            _pmedium: *const STGMEDIUM,
            _frelease: BOOL,
        ) -> WinResult<()> {
            Err(Error::from(E_NOTIMPL))
        }

        fn EnumFormatEtc(&self, dwdirection: u32) -> WinResult<IEnumFORMATETC> {
            let get_dir = u32::try_from(DATADIR_GET.0).unwrap_or(1);
            if dwdirection != get_dir {
                return Err(Error::from(E_NOTIMPL));
            }
            Ok(CipherFormatEnumerator {
                formats: self.formats.clone(),
                index: Cell::new(0),
            }
            .into())
        }

        fn DAdvise(
            &self,
            _pformatetc: *const FORMATETC,
            _advf: u32,
            _padvsink: Ref<'_, IAdviseSink>,
        ) -> WinResult<u32> {
            Err(Error::from(E_NOTIMPL))
        }

        fn DUnadvise(&self, _dwconnection: u32) -> WinResult<()> {
            Err(Error::from(E_NOTIMPL))
        }

        fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
            Err(Error::from(E_NOTIMPL))
        }
    }

    #[implement(IDropSource)]
    struct CipherDropSource;

    impl IDropSource_Impl for CipherDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            fescapepressed: BOOL,
            grfkeystate: MODIFIERKEYS_FLAGS,
        ) -> HRESULT {
            if fescapepressed.as_bool() {
                return DRAGDROP_S_CANCEL;
            }
            if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
                return DRAGDROP_S_DROP;
            }
            S_OK
        }

        fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    pub(super) fn start_native_drag(
        payload: DragPayload,
        _pointer_pos: eframe::egui::Pos2,
    ) -> Result<DragOutcome, DragError> {
        // SAFETY: `OleInitialize` / `DoDragDrop` / `OleUninitialize` run on the UI thread.
        unsafe {
            let ole_init_ok = OleInitialize(None).is_ok();

            let data_object: IDataObject = CipherDataObject::new(payload).into();
            let drop_source: IDropSource = CipherDropSource.into();
            let mut effect = DROPEFFECT_NONE;

            NATIVE_DRAG_ACTIVE.store(true, Ordering::Release);
            let active_guard = ActiveDragGuard;
            let hr = DoDragDrop(&data_object, &drop_source, DROPEFFECT_COPY, &raw mut effect);
            drop(active_guard);

            if ole_init_ok {
                OleUninitialize();
            }

            // `DoDragDrop` consumes `WM_LBUTTONUP` in its modal loop; notify our main
            // window so `winit`/`egui` cleanly releases primary pointer state.
            if let Some(hwnd) = super::cached_main_window() {
                let _ = super::PostMessageW(hwnd, super::WM_CANCELMODE, 0, 0);
                let _ = super::PostMessageW(hwnd, super::WM_LBUTTONUP, 0, 0);
            }

            if hr == DRAGDROP_S_DROP {
                Ok(DragOutcome::Completed)
            } else if hr == DRAGDROP_S_CANCEL {
                Ok(DragOutcome::Cancelled)
            } else {
                Err(DragError::Platform(format!(
                    "Windows OLE DoDragDrop failed (HRESULT 0x{:08X})",
                    hr.0
                )))
            }
        }
    }
}

pub(super) fn is_native_drag_active() -> bool {
    drag_out::is_native_drag_active()
}

pub(super) fn take_native_drag_ended() -> bool {
    drag_out::take_native_drag_ended()
}

pub(super) fn start_native_drag(
    payload: super::DragPayload,
    pointer_pos: eframe::egui::Pos2,
) -> Result<super::DragOutcome, super::DragError> {
    drag_out::start_native_drag(payload, pointer_pos)
}

#[cfg(test)]
mod tests {
    use super::{
        build_tray_popup_menu, cached_main_window, create_tray_hicon, create_tray_window,
        decode_v4_point, should_query_external_instance_window,
        should_query_same_thread_window_title, store_main_window, DestroyIcon, DestroyMenu,
        DestroyWindow, IsWindow, WindowsTray, MAIN_HWND,
    };
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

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
        };
        let data_object: IDataObject = super::drag_out::CipherDataObject::new(payload).into();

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
        };
        let url_obj: IDataObject = super::drag_out::CipherDataObject::new(url_payload).into();

        let png = crate::media::rgba_to_png(2, 2, &[255; 16]).unwrap();
        let img_payload = super::super::DragPayload {
            kind: super::super::DragPayloadKind::Image,
            suggested_filename: "clipboard-image-20261201-204509.png".to_string(),
            file_bytes: png.clone(),
            text: None,
            url: None,
            png_bytes: Some(png),
        };
        let img_obj: IDataObject = super::drag_out::CipherDataObject::new(img_payload).into();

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
