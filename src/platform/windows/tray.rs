//! Native Win32 system tray icon (`Shell_NotifyIconW`) and popup menu thread.

use super::{cached_main_window, capture_frontmost, find_main_window};
use crate::logging::log_message;
use std::cell::Cell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_SETVERSION, NINF_KEY, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICONDATAW_0, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIcon, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsWindow, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW,
    TrackPopupMenuEx, TranslateMessage, GWLP_USERDATA, HICON, HMENU, MF_SEPARATOR, MF_STRING, MSG,
    MSGFLT_ALLOW, SM_MENUDROPALIGNMENT, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, WM_APP, WM_CANCELMODE, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCDESTROY, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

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

pub(super) fn create_tray_hicon(rgba: &[u8], width: u32, height: u32) -> Result<HICON, String> {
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

pub(super) fn create_tray_window() -> Result<HWND, String> {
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

pub(super) fn build_tray_popup_menu() -> Result<HMENU, String> {
    // SAFETY: Creates a popup HMENU and populates it with wide null-terminated labels;
    // destroys and frees the HMENU if any `AppendMenuW` call fails.
    unsafe {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return Err(format!("CreatePopupMenu failed (err={})", GetLastError()));
        }

        let tray_tr = &crate::i18n::current().tray;
        let show_label = wide_null(&tray_tr.show);
        let settings_label = wide_null(&tray_tr.settings);
        let quit_label = wide_null(&tray_tr.quit);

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

pub(super) fn decode_v4_point(wparam: WPARAM) -> Option<POINT> {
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
    pub(super) icon_live: Arc<AtomicBool>,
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
