//! Windows clipboard format detection, concealed markers, Excel detection, and `CF_HDROP` I/O.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

const CF_TEXT: u32 = 1;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const CF_UNICODETEXT: u32 = 13;
const OPEN_CLIPBOARD_RETRIES: usize = 15;
const OPEN_CLIPBOARD_RETRY_DELAY_MS: u64 = 15;
static RTF_CLIPBOARD_FORMAT: AtomicU32 = AtomicU32::new(0);
static HTML_CLIPBOARD_FORMAT: AtomicU32 = AtomicU32::new(0);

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
    let owner = super::cached_main_window()
        .or_else(super::find_main_window)
        .unwrap_or(std::ptr::null_mut());
    // SAFETY: The clipboard is opened successfully, the data handle is non-null and large enough, the locked pointer is checked before dereference, and both the lock and clipboard are released.
    unsafe {
        if OpenClipboard(owner) == 0 {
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

pub(in crate::platform) fn clipboard_change_token() -> Option<u64> {
    // SAFETY: `GetClipboardSequenceNumber` takes no pointers and only reads a Win32 counter.
    let seq = unsafe { GetClipboardSequenceNumber() };
    (seq != 0).then(|| u64::from(seq))
}

fn resolve_clipboard_owner_hwnd() -> Result<HWND, String> {
    if let Some(hwnd) = super::cached_main_window().or_else(super::find_main_window) {
        return Ok(hwnd);
    }
    crate::logging::log_message(
        "WARN",
        "Windows clipboard write skipped: main window HWND is unavailable",
    );
    Err("The application window is unavailable for clipboard writing.".to_string())
}

/// Opens the Win32 clipboard associated with our registered main window, retrying
/// across brief RDP / clipboard-listener contention (~225ms total).
///
/// # Safety
/// On `Ok(())`, the caller owns the Win32 clipboard lock and must call `CloseClipboard()`.
unsafe fn open_clipboard_with_owner(op: &str) -> Result<(), String> {
    let hwnd = resolve_clipboard_owner_hwnd()?;
    for _ in 0..OPEN_CLIPBOARD_RETRIES {
        if OpenClipboard(hwnd) != 0 {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(
            OPEN_CLIPBOARD_RETRY_DELAY_MS,
        ));
    }
    let err = GetLastError();
    crate::logging::log_message(
        "WARN",
        &format!(
            "OpenClipboard failed during {op} after {OPEN_CLIPBOARD_RETRIES} retries (Win32 error {err})"
        ),
    );
    Err("System clipboard is currently busy.".to_string())
}

/// Reads `CF_UNICODETEXT` from the Windows clipboard using our registered main window
/// as the requesting `HWND` so delayed-rendering providers (such as RDP `mstsc.exe`)
/// see a real `GetOpenClipboardWindow()` during `WM_RENDERFORMAT`.
pub(in crate::platform) fn read_clipboard_text() -> crate::platform::ClipboardTextRead {
    // SAFETY: `IsClipboardFormatAvailable` only queries the global clipboard format table.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
        return crate::platform::ClipboardTextRead::NotAvailable;
    }

    let owner = super::cached_main_window()
        .or_else(super::find_main_window)
        .unwrap_or(std::ptr::null_mut());

    // SAFETY: `OpenClipboard` is checked; `GlobalSize` and `GlobalLock` are checked before
    // reading; `GlobalUnlock` and `CloseClipboard` always run.
    unsafe {
        if OpenClipboard(owner) == 0 {
            let code = GetLastError();
            crate::logging::log_message(
                "INFO",
                &format!(
                    "OpenClipboard failed during read_clipboard_text (owner_null={}, Win32 error {code}); retrying",
                    owner.is_null()
                ),
            );
            return crate::platform::ClipboardTextRead::Occupied;
        }
        let result = read_cf_unicodetext_while_open();
        let _ = CloseClipboard();
        result
    }
}

/// # Safety
/// Caller must hold the Win32 clipboard open via `OpenClipboard`.
unsafe fn read_cf_unicodetext_while_open() -> crate::platform::ClipboardTextRead {
    let hmem = GetClipboardData(CF_UNICODETEXT);
    if hmem.is_null() {
        let code = GetLastError();
        crate::logging::log_message(
            "WARN",
            &format!(
                "GetClipboardData(CF_UNICODETEXT) returned null while format was advertised (Win32 error {code}); retrying"
            ),
        );
        return crate::platform::ClipboardTextRead::Occupied;
    }

    let byte_len = GlobalSize(hmem);
    if byte_len < std::mem::size_of::<u16>() {
        crate::logging::log_message(
            "INFO",
            &format!("CF_UNICODETEXT GlobalSize too small ({byte_len} bytes)"),
        );
        return crate::platform::ClipboardTextRead::NotAvailable;
    }
    let max_bytes = crate::monitor::MAX_TEXT_LENGTH
        .saturating_mul(std::mem::size_of::<u16>())
        .saturating_add(std::mem::size_of::<u16>());
    if byte_len > max_bytes {
        crate::logging::log_message(
            "INFO",
            &format!("CF_UNICODETEXT GlobalSize exceeded cap ({byte_len} > {max_bytes} bytes)"),
        );
        return crate::platform::ClipboardTextRead::NotAvailable;
    }

    let ptr = GlobalLock(hmem).cast::<u8>();
    if ptr.is_null() {
        let code = GetLastError();
        crate::logging::log_message(
            "WARN",
            &format!("GlobalLock(CF_UNICODETEXT) failed (Win32 error {code}); retrying"),
        );
        return crate::platform::ClipboardTextRead::Occupied;
    }

    let raw_bytes = std::slice::from_raw_parts(ptr, byte_len);
    let (pairs, _) = raw_bytes.as_chunks::<2>();
    let mut utf16 = Vec::with_capacity(pairs.len().min(4096));
    for &[lo, hi] in pairs {
        let unit = u16::from_le_bytes([lo, hi]);
        if unit == 0 {
            break;
        }
        utf16.push(unit);
    }
    let _ = GlobalUnlock(hmem);

    // Same open-clipboard snapshot: capture RTF/HTML representations verbatim so a
    // later copy can re-publish them. Each format degrades independently.
    let rtf_id = cached_clipboard_format(&RTF_CLIPBOARD_FORMAT, "Rich Text Format");
    let html_id = cached_clipboard_format(&HTML_CLIPBOARD_FORMAT, "HTML Format");
    let formats = crate::platform::ClipboardFormats {
        rtf: read_registered_format_while_open(rtf_id),
        html: read_registered_format_while_open(html_id),
    };

    crate::platform::ClipboardTextRead::Text {
        text: String::from_utf16_lossy(&utf16),
        formats,
    }
}

/// Copies one registered clipboard format's bytes while the clipboard is open,
/// enforcing the formatted-bytes cap from `GlobalSize` before locking.
///
/// # Safety
/// Caller must hold the Win32 clipboard open via `OpenClipboard`.
unsafe fn read_registered_format_while_open(format_id: u32) -> Option<Vec<u8>> {
    if format_id == 0 {
        return None;
    }
    let hmem = GetClipboardData(format_id);
    if hmem.is_null() {
        return None;
    }
    let byte_len = GlobalSize(hmem);
    if byte_len == 0 {
        return None;
    }
    if byte_len > crate::platform::MAX_FORMATTED_BYTES {
        crate::logging::log_message(
            "INFO",
            &format!(
                "Clipboard format {format_id} GlobalSize exceeded cap ({byte_len} bytes); skipping formatted capture"
            ),
        );
        return None;
    }
    let ptr = GlobalLock(hmem).cast::<u8>();
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `byte_len` came from `GlobalSize` on this locked handle and was
    // cap-checked above; the slice is copied out before unlocking.
    let bytes = std::slice::from_raw_parts(ptr, byte_len).to_vec();
    let _ = GlobalUnlock(hmem);
    Some(bytes)
}

/// Logs a single metadata-only snapshot (owner PID, total format count, and standard format
/// availability flags — never clipboard contents) when a clipboard update yields no captured item.
pub(in crate::platform) fn log_clipboard_unhandled_diagnostics(change_token: Option<u64>) {
    static PNG_FMT: AtomicU32 = AtomicU32::new(0);
    let png_id = cached_clipboard_format(&PNG_FMT, "PNG");

    // SAFETY: Only read-only Win32 clipboard metadata queries are called without opening the clipboard.
    let (
        fmt_count,
        owner_present,
        owner_pid,
        has_utext,
        has_ansi,
        has_dib,
        has_dibv5,
        has_hdrop,
        has_png,
    ) = unsafe {
        let count = CountClipboardFormats();
        let owner = GetClipboardOwner();
        let mut pid = 0u32;
        if !owner.is_null() {
            let _ = GetWindowThreadProcessId(owner, &raw mut pid);
        }
        (
            count,
            !owner.is_null(),
            pid,
            IsClipboardFormatAvailable(CF_UNICODETEXT) != 0,
            IsClipboardFormatAvailable(CF_TEXT) != 0,
            IsClipboardFormatAvailable(CF_DIB) != 0,
            IsClipboardFormatAvailable(CF_DIBV5) != 0,
            IsClipboardFormatAvailable(CF_HDROP) != 0,
            png_id != 0 && IsClipboardFormatAvailable(png_id) != 0,
        )
    };

    crate::logging::log_message(
        "INFO",
        &format!(
            "Clipboard unhandled seq={change_token:?} formats={fmt_count} owner={owner_present} owner_pid={owner_pid} utext={has_utext} ansi={has_ansi} dib={has_dib} dibv5={has_dibv5} png={has_png} hdrop={has_hdrop}"
        ),
    );
}

/// Writes Unicode text using the app's real window as clipboard owner.
///
/// `arboard`'s Windows backend opens the clipboard without an owner HWND. RDP
/// clipboard redirection can miss those updates, so this path associates the
/// clipboard with our registered main window instead.
pub(in crate::platform) fn write_clipboard_text(text: &str) -> Result<(), String> {
    let payload = zeroize::Zeroizing::new(
        text.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>(),
    );
    let byte_len = payload
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| "Clipboard text is too large.".to_string())?;

    // Allocate and populate before opening the clipboard, minimizing how long
    // we hold the system-wide clipboard lock.
    // SAFETY: The allocation size is checked, the movable global-memory handle
    // is locked before writing, and it is freed unless ownership transfers.
    let hmem = unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            return Err("Failed to allocate Windows clipboard memory.".to_string());
        }
        let ptr = GlobalLock(hmem).cast::<u16>();
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err("Failed to lock Windows clipboard memory.".to_string());
        }
        std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr, payload.len());
        let _ = GlobalUnlock(hmem);
        hmem
    };

    // SAFETY: `open_clipboard_with_owner` binds a validated live HWND owned by this app;
    // the clipboard is always closed after a successful open; and `hmem` is freed on
    // every failure before ownership transfers to the OS.
    unsafe {
        if let Err(err) = open_clipboard_with_owner("write_clipboard_text") {
            let _ = GlobalFree(hmem);
            return Err(err);
        }

        let write_result = if EmptyClipboard() == 0 {
            let code = GetLastError();
            crate::logging::log_message(
                "WARN",
                &format!("EmptyClipboard failed during text write (Win32 error {code})"),
            );
            Err("Failed to clear Windows clipboard.".to_string())
        } else if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
            let code = GetLastError();
            crate::logging::log_message(
                "WARN",
                &format!("SetClipboardData(CF_UNICODETEXT) failed (Win32 error {code})"),
            );
            Err("Failed to write text to Windows clipboard.".to_string())
        } else {
            Ok(())
        };
        let _ = CloseClipboard();
        if write_result.is_err() {
            let _ = GlobalFree(hmem);
        }
        write_result
    }
}

/// Publishes plain text plus RTF/HTML representations in one clipboard session,
/// using the app's real window as owner (same rationale as [`write_clipboard_text`]).
/// Allocations are populated before opening the clipboard; on failure the caller
/// (`clipboard_ops`) falls back to a plain-only rewrite.
pub(in crate::platform) fn write_clipboard_text_formatted(
    text: &str,
    formats: &crate::platform::ClipboardFormats,
) -> Result<(), String> {
    let rtf_id = cached_clipboard_format(&RTF_CLIPBOARD_FORMAT, "Rich Text Format");
    let html_id = cached_clipboard_format(&HTML_CLIPBOARD_FORMAT, "HTML Format");

    let text_payload = zeroize::Zeroizing::new(
        text.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>(),
    );
    let text_bytes: &[u8] = unsafe {
        std::slice::from_raw_parts(
            text_payload.as_ptr().cast::<u8>(),
            text_payload.len() * std::mem::size_of::<u16>(),
        )
    };

    // SAFETY: `alloc_clipboard_global` copies bytes into fresh GMEM_MOVEABLE
    // blocks; ownership transfers only on successful `SetClipboardData` below.
    unsafe {
        let text_hmem = alloc_clipboard_global(text_bytes)?;
        let rtf_hmem = alloc_optional_clipboard_format(formats.rtf.as_ref(), rtf_id, &[text_hmem])?;
        let mut prior_blocks = vec![text_hmem];
        if let Some(h) = rtf_hmem {
            prior_blocks.push(h);
        }
        let html_hmem =
            alloc_optional_clipboard_format(formats.html.as_ref(), html_id, &prior_blocks)?;

        publish_formatted_clipboard(text_hmem, rtf_hmem, html_hmem, rtf_id, html_id)
    }
}

/// Frees each non-null clipboard block in `blocks`.
///
/// # Safety
/// Each `Some` entry must be an `HGLOBAL` from [`alloc_clipboard_global`] that the
/// caller still owns and has not already freed or transferred via `SetClipboardData`.
unsafe fn free_clipboard_blocks(blocks: &[Option<*mut std::ffi::c_void>]) {
    for block in blocks {
        if let Some(h) = block {
            // SAFETY: forwarded by the caller contract above.
            unsafe {
                let _ = GlobalFree(*h);
            }
        }
    }
}

/// Allocates an optional clipboard block for `bytes` when present and `format_id` is
/// registered; on allocation failure, frees `prior_blocks` before returning the error.
///
/// # Safety
/// `prior_blocks` entries must satisfy the [`free_clipboard_blocks`] contract.
unsafe fn alloc_optional_clipboard_format(
    bytes: Option<&Vec<u8>>,
    format_id: u32,
    prior_blocks: &[*mut std::ffi::c_void],
) -> Result<Option<*mut std::ffi::c_void>, String> {
    let Some(bytes) = bytes.filter(|_| format_id != 0) else {
        return Ok(None);
    };
    // SAFETY: forwarded by the caller contract above.
    match unsafe { alloc_clipboard_global(bytes) } {
        Ok(h) => Ok(Some(h)),
        Err(e) => {
            for h in prior_blocks {
                if !h.is_null() {
                    // SAFETY: forwarded by the caller contract above.
                    unsafe {
                        let _ = GlobalFree(*h);
                    }
                }
            }
            Err(e)
        }
    }
}

/// Opens the clipboard, publishes text plus any RTF/HTML blocks, closes it, and frees
/// every block that was not transferred to the OS.
///
/// # Safety
/// Each block must be an owned `HGLOBAL` from [`alloc_clipboard_global`] (or `None`),
/// not yet freed or transferred.
#[allow(
    clippy::too_many_arguments,
    reason = "publishes the three pre-allocated clipboard blocks with their format IDs"
)]
unsafe fn publish_formatted_clipboard(
    text_hmem: *mut std::ffi::c_void,
    rtf_hmem: Option<*mut std::ffi::c_void>,
    html_hmem: Option<*mut std::ffi::c_void>,
    rtf_id: u32,
    html_id: u32,
) -> Result<(), String> {
    // SAFETY: forwarded by the caller contract above.
    unsafe {
        let all_blocks = [Some(text_hmem), rtf_hmem, html_hmem];
        if let Err(err) = open_clipboard_with_owner("write_clipboard_text_formatted") {
            free_clipboard_blocks(&all_blocks);
            return Err(err);
        }

        let mut result = Ok(());
        let mut transferred: Vec<*mut std::ffi::c_void> = Vec::new();
        if EmptyClipboard() == 0 {
            let code = GetLastError();
            crate::logging::log_message(
                "WARN",
                &format!("EmptyClipboard failed during formatted write (Win32 error {code})"),
            );
            result = Err("Failed to clear Windows clipboard.".to_string());
        } else {
            let mut publish = |format: u32, hmem: *mut std::ffi::c_void| {
                if result.is_ok() {
                    if SetClipboardData(format, hmem).is_null() {
                        let code = GetLastError();
                        crate::logging::log_message(
                            "WARN",
                            &format!(
                                "SetClipboardData({format}) failed during formatted write (Win32 error {code})"
                            ),
                        );
                        result =
                            Err("Failed to write formatted text to Windows clipboard.".to_string());
                    } else {
                        transferred.push(hmem);
                    }
                }
            };
            publish(CF_UNICODETEXT, text_hmem);
            if let Some(h) = rtf_hmem {
                publish(rtf_id, h);
            }
            if let Some(h) = html_hmem {
                publish(html_id, h);
            }
        }
        let _ = CloseClipboard();
        for h in all_blocks.into_iter().flatten() {
            if !transferred.contains(&h) {
                let _ = GlobalFree(h);
            }
        }
        result
    }
}

/// Clears the clipboard using the app's window as owner so redirection clients
/// observe the empty clipboard state too.
pub(in crate::platform) fn clear_clipboard() -> Result<(), String> {
    // SAFETY: `open_clipboard_with_owner` binds a validated live HWND owned by this app,
    // and `CloseClipboard` always runs after a successful open.
    unsafe {
        open_clipboard_with_owner("clear_clipboard")?;

        let clear_result = if EmptyClipboard() == 0 {
            let code = GetLastError();
            crate::logging::log_message(
                "WARN",
                &format!("EmptyClipboard failed during clear_clipboard (Win32 error {code})"),
            );
            Err("Failed to clear Windows clipboard.".to_string())
        } else {
            Ok(())
        };
        let _ = CloseClipboard();
        clear_result
    }
}

/// Allocates a `GMEM_MOVEABLE` global memory block and copies `bytes` into it.
///
/// # Safety
/// Returns a valid unlocked `HGLOBAL` owned by the caller until `SetClipboardData`
/// succeeds or `GlobalFree` is called.
unsafe fn alloc_clipboard_global(bytes: &[u8]) -> Result<*mut std::ffi::c_void, String> {
    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if hmem.is_null() {
        return Err("Failed to allocate Windows clipboard memory.".to_string());
    }
    let ptr = GlobalLock(hmem);
    if ptr.is_null() {
        let _ = GlobalFree(hmem);
        return Err("Failed to lock Windows clipboard memory.".to_string());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
    let _ = GlobalUnlock(hmem);
    Ok(hmem)
}

/// Writes an RGBA image using the app's registered main window as clipboard owner,
/// publishing both the registered `"PNG"` format and alpha-capable `CF_DIBV5`
/// in a single clipboard lock.
pub(in crate::platform) fn write_clipboard_image(
    width: usize,
    height: usize,
    rgba: &[u8],
    png_bytes: Option<&[u8]>,
) -> Result<(), String> {
    static PNG_FMT: AtomicU32 = AtomicU32::new(0);

    let dibv5 = crate::platform::rgba_to_cf_dibv5(width, height, rgba)
        .map_err(|e| format!("Failed to encode DIBV5 for clipboard: {e}"))?;
    let owned_png = if png_bytes.is_none() {
        crate::media::rgba_to_png(width, height, rgba).ok()
    } else {
        None
    };
    let png_slice = png_bytes.or(owned_png.as_deref());
    let png_fmt = png_slice.map_or(0, |_| cached_clipboard_format(&PNG_FMT, "PNG"));

    // Pre-allocate global buffers before acquiring the system clipboard lock.
    // SAFETY: Each handle is checked and freed on every error path before ownership transfers.
    let (dibv5_hmem, png_hmem) = unsafe {
        let dibv5_hmem = alloc_clipboard_global(&dibv5)?;
        let png_hmem = png_slice
            .filter(|_| png_fmt != 0)
            .and_then(|png| alloc_clipboard_global(png).ok());
        (dibv5_hmem, png_hmem)
    };

    // SAFETY: `open_clipboard_with_owner` binds our main window HWND; `CloseClipboard` always
    // runs on success; every global handle is freed unless `SetClipboardData` takes ownership.
    unsafe {
        if let Err(err) = open_clipboard_with_owner("write_clipboard_image") {
            let _ = GlobalFree(dibv5_hmem);
            if let Some(h) = png_hmem {
                let _ = GlobalFree(h);
            }
            return Err(err);
        }

        let write_result = if EmptyClipboard() == 0 {
            let code = GetLastError();
            crate::logging::log_message(
                "WARN",
                &format!("EmptyClipboard failed during image write (Win32 error {code})"),
            );
            let _ = GlobalFree(dibv5_hmem);
            if let Some(h) = png_hmem {
                let _ = GlobalFree(h);
            }
            Err("Failed to clear Windows clipboard.".to_string())
        } else {
            if let Some(h) = png_hmem {
                if SetClipboardData(png_fmt, h).is_null() {
                    let code = GetLastError();
                    crate::logging::log_message(
                        "WARN",
                        &format!("SetClipboardData(PNG) failed (Win32 error {code})"),
                    );
                    let _ = GlobalFree(h);
                }
            }
            if SetClipboardData(CF_DIBV5, dibv5_hmem).is_null() {
                let code = GetLastError();
                crate::logging::log_message(
                    "WARN",
                    &format!("SetClipboardData(CF_DIBV5) failed (Win32 error {code})"),
                );
                let _ = GlobalFree(dibv5_hmem);
                Err("Failed to write image to Windows clipboard.".to_string())
            } else {
                Ok(())
            }
        };
        let _ = CloseClipboard();
        write_result
    }
}

pub(in crate::platform) fn read_clipboard_files() -> crate::platform::ClipboardFilesRead {
    // SAFETY: `IsClipboardFormatAvailable` only queries the global clipboard format table.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) } == 0 {
        return crate::platform::ClipboardFilesRead::NotAvailable;
    }

    // SAFETY: `OpenClipboard` is checked; `DragQueryFileW` buffers are sized to the reported
    // length + 1 (bounded by `MAX_WINDOWS_PATH_UTF16_LEN`); `CloseClipboard` always runs.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return crate::platform::ClipboardFilesRead::Occupied;
        }
        let result = read_cf_hdrop_while_open();
        let _ = CloseClipboard();
        result
    }
}

/// # Safety
/// Caller must hold the Win32 clipboard open via `OpenClipboard`.
unsafe fn read_cf_hdrop_while_open() -> crate::platform::ClipboardFilesRead {
    let hdrop: HDROP = GetClipboardData(CF_HDROP);
    if hdrop.is_null() {
        return crate::platform::ClipboardFilesRead::Rejected;
    }

    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
    let Ok(count_len) = usize::try_from(count) else {
        return crate::platform::ClipboardFilesRead::Rejected;
    };
    if count == 0 || count_len > crate::files::MAX_FILE_REFS {
        return crate::platform::ClipboardFilesRead::Rejected;
    }

    let mut urls = Vec::with_capacity(count_len);
    for idx in 0..count {
        let raw_len = DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0);
        let Ok(char_len) = usize::try_from(raw_len) else {
            return crate::platform::ClipboardFilesRead::Rejected;
        };
        if char_len == 0 || char_len > MAX_WINDOWS_PATH_UTF16_LEN {
            return crate::platform::ClipboardFilesRead::Rejected;
        }
        let mut buf = vec![0u16; char_len + 1];
        let written = DragQueryFileW(
            hdrop,
            idx,
            buf.as_mut_ptr(),
            u32::try_from(buf.len()).unwrap_or(u32::MAX),
        );
        let Ok(written) = usize::try_from(written) else {
            return crate::platform::ClipboardFilesRead::Rejected;
        };
        if written == 0 || written > char_len {
            return crate::platform::ClipboardFilesRead::Rejected;
        }
        let Ok(path) = String::from_utf16(&buf[..written]) else {
            return crate::platform::ClipboardFilesRead::Rejected;
        };
        let Ok(url) = crate::files::windows_path_to_file_url(&path) else {
            return crate::platform::ClipboardFilesRead::Rejected;
        };
        urls.push(url);
    }

    if crate::files::serialize_file_urls(&urls).is_err() {
        return crate::platform::ClipboardFilesRead::Rejected;
    }
    crate::platform::ClipboardFilesRead::Files(urls)
}

pub(in crate::platform) fn write_clipboard_files(file_urls: &[String]) -> Result<(), String> {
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

    // SAFETY: `open_clipboard_with_owner` binds a validated live HWND owned by this app;
    // `GlobalAlloc`/`GlobalLock`/`GlobalUnlock` are checked; `hmem` is freed if `SetClipboardData`
    // fails; `CloseClipboard` always runs.
    unsafe {
        open_clipboard_with_owner("write_clipboard_files")?;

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

/// Returns the executable basename (e.g. `mstsc.exe`) of the current Win32 clipboard owner,
/// or `None` if there is no owner or the process image name cannot be queried.
fn clipboard_owner_exe_name() -> Option<String> {
    // SAFETY: `GetClipboardOwner` returns a nullable HWND checked before passing to
    // `GetWindowThreadProcessId` with a valid out-pointer to `pid`.
    let pid = unsafe {
        let owner = GetClipboardOwner();
        if owner.is_null() {
            return None;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(owner, &raw mut pid);
        pid
    };
    if pid == 0 {
        return None;
    }
    let full_path = process_image_path(pid)?;
    crate::platform::extract_exe_basename(&full_path).map(str::to_string)
}

/// Returns the full image path of `pid`, or `None` if the process cannot be queried.
fn process_image_path(pid: u32) -> Option<String> {
    // SAFETY: `OpenProcess` returns a handle that is null-checked, `buf` is a valid
    // out-buffer of `len` wide chars, and `CloseHandle` always runs on a non-null handle.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len: u32 = 1024;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &raw mut len);
        let _ = CloseHandle(handle);
        if ok == 0 || len == 0 {
            return None;
        }
        let count = usize::try_from(len).ok()?.min(buf.len());
        Some(String::from_utf16_lossy(&buf[..count]))
    }
}

/// Returns the title of `hwnd`, or `None` when empty/unavailable.
fn window_title(hwnd: HWND) -> Option<String> {
    // SAFETY: `buf` is a valid out-buffer of 512 wide chars; the returned length is
    // clamped to the buffer before slicing.
    unsafe {
        let mut buf = [0u16; 512];
        let buf_len = i32::try_from(buf.len()).ok()?;
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf_len);
        if len <= 0 {
            return None;
        }
        let count = usize::try_from(len).ok()?.min(buf.len());
        let title = String::from_utf16_lossy(&buf[..count]);
        (!title.trim().is_empty()).then_some(title)
    }
}

/// Host processes that stand in for UWP apps; their window title is the better name.
fn is_uwp_host_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "applicationframehost.exe"
            | "shellexperiencehost.exe"
            | "systemsettings.exe"
            | "searchui.exe"
            | "startmenuexperiencehost.exe"
    )
}

/// Builds a [`crate::platform::SourceApp`] from a process id and the window to use
/// for a title fallback.
fn source_app_from_pid(pid: u32, title_hwnd: HWND) -> Option<crate::platform::SourceApp> {
    if pid == 0 {
        return None;
    }
    let path = process_image_path(pid)?;
    let base = crate::platform::extract_exe_basename(&path)?.to_string();
    let id = base.to_ascii_lowercase();
    let name = if is_uwp_host_exe(&id) {
        window_title(title_hwnd).unwrap_or_else(|| base.clone())
    } else {
        base
    };
    Some(crate::platform::SourceApp { name, id })
}

/// Best-effort source application for the current clipboard content.
///
/// Prefers the Win32 clipboard owner (`GetClipboardOwner`), which is accurate even
/// if the user already switched apps; falls back to the foreground window. Returns
/// `None` when neither can be resolved.
pub(in crate::platform) fn clipboard_source_app() -> Option<crate::platform::SourceApp> {
    // SAFETY: `GetClipboardOwner`/`GetForegroundWindow` results are null-checked and
    // `GetWindowThreadProcessId` writes to a live local out-pointer.
    unsafe {
        let owner = GetClipboardOwner();
        if !owner.is_null() {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(owner, &raw mut pid);
            if pid != 0 {
                if let Some(app) = source_app_from_pid(pid, owner) {
                    return Some(app);
                }
            }
        }
        let fg = GetForegroundWindow();
        if !fg.is_null() {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(fg, &raw mut pid);
            if pid != 0 {
                return source_app_from_pid(pid, fg);
            }
        }
    }
    None
}

pub(in crate::platform) fn check_clipboard_concealed(
    allow_rdp_concealed: bool,
) -> crate::platform::ConcealedCheck {
    static EXCLUDE_FMT: AtomicU32 = AtomicU32::new(0);
    static IGNORE_FMT: AtomicU32 = AtomicU32::new(0);
    static HISTORY_FMT: AtomicU32 = AtomicU32::new(0);

    let exclude_id = cached_clipboard_format(
        &EXCLUDE_FMT,
        crate::platform::WINDOWS_CONCEALED_DETECT_FORMATS[0],
    );
    // SAFETY: The format atom was registered earlier in this call (0 is guarded); `IsClipboardFormatAvailable` only reads a global format table.
    let exclude_available =
        exclude_id != 0 && unsafe { IsClipboardFormatAvailable(exclude_id) } != 0;

    let ignore_id = cached_clipboard_format(
        &IGNORE_FMT,
        crate::platform::WINDOWS_CONCEALED_DETECT_FORMATS[1],
    );
    // SAFETY: The format atom was registered earlier in this call (0 is guarded); `IsClipboardFormatAvailable` only reads a global format table.
    let ignore_available = ignore_id != 0 && unsafe { IsClipboardFormatAvailable(ignore_id) } != 0;

    // Windows 10/11 Clipboard History API: apps set CanIncludeInClipboardHistory = DWORD(0)
    // to mark sensitive items as excluded from clipboard history.
    let history_id = cached_clipboard_format(
        &HISTORY_FMT,
        crate::platform::WINDOWS_CONCEALED_DETECT_FORMATS[2],
    );
    // SAFETY: The format atom was registered earlier in this call (0 is guarded); `IsClipboardFormatAvailable` only reads a global format table.
    let history_excluded = history_id != 0
        && unsafe { IsClipboardFormatAvailable(history_id) } != 0
        && is_clipboard_history_excluded(history_id);

    let markers = crate::platform::WindowsConcealedMarkers {
        exclude: exclude_available,
        ignore: ignore_available,
        history_zero: history_excluded,
    };
    if !crate::platform::windows_concealed_detected(
        markers.exclude,
        markers.ignore,
        markers.history_zero,
    ) {
        return crate::platform::ConcealedCheck::NotConcealed;
    }

    let owner_exe = clipboard_owner_exe_name();
    crate::platform::windows_concealed_decision(markers, owner_exe.as_deref(), allow_rdp_concealed)
}

pub(in crate::platform) fn is_clipboard_excel() -> bool {
    static XML_SPREADSHEET_FMT: AtomicU32 = AtomicU32::new(0);
    static BIFF12_FMT: AtomicU32 = AtomicU32::new(0);
    static BIFF8_FMT: AtomicU32 = AtomicU32::new(0);

    let formats = [
        (
            &XML_SPREADSHEET_FMT,
            crate::platform::WINDOWS_EXCEL_DETECT_FORMATS[0],
        ),
        (
            &BIFF12_FMT,
            crate::platform::WINDOWS_EXCEL_DETECT_FORMATS[1],
        ),
        (&BIFF8_FMT, crate::platform::WINDOWS_EXCEL_DETECT_FORMATS[2]),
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
pub(in crate::platform) fn mark_clipboard_concealed() {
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

    // SAFETY: `open_clipboard_with_owner` binds our main window HWND, zero-DWORD helpers run only
    // while the clipboard is open, and `CloseClipboard` always runs.
    unsafe {
        if open_clipboard_with_owner("mark_clipboard_concealed").is_err() {
            return;
        }
        set_zero_dword_format(
            &EXCLUDE_FMT,
            crate::platform::WINDOWS_CONCEALED_EMIT_FORMATS[0],
        );
        set_zero_dword_format(
            &HISTORY_FMT,
            crate::platform::WINDOWS_CONCEALED_EMIT_FORMATS[1],
        );
        set_zero_dword_format(
            &CLOUD_FMT,
            crate::platform::WINDOWS_CONCEALED_EMIT_FORMATS[2],
        );
        let _ = CloseClipboard();
    }
}
