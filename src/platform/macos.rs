#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::Mutex;

use block2::DynBlock;
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{
    define_class, msg_send, sel, AnyThread, ClassType, DefinedClass, MainThreadMarker,
    MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationDidBecomeActiveNotification,
    NSApplicationDidUnhideNotification, NSDraggingItem, NSEvent, NSEventModifierFlags, NSEventType,
    NSFilePromiseProvider, NSImage, NSPasteboard, NSPasteboardItem, NSRunningApplication, NSScreen,
    NSView, NSWindow, NSWorkspace,
};
use objc2_foundation::{
    ns_string, NSArray, NSData, NSDictionary, NSError, NSNotification, NSNotificationCenter,
    NSNumber, NSOperationQueue, NSPoint, NSProcessInfo, NSRect, NSSize, NSString, NSURL,
};

static PREVIOUS_APP_PID: AtomicI32 = AtomicI32::new(0);
static REPAINT_CTX: Mutex<Option<eframe::egui::Context>> = Mutex::new(None);

/// Locks `mutex`, recovering and reporting poison instead of silently dropping state.
fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>, site: &str) -> std::sync::MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        crate::logging::log_message(
            "WARN",
            &format!("Recovered poisoned mutex at {site} (REPAINT_CTX)"),
        );
        poisoned.into_inner()
    })
}

pub(super) fn set_repaint_context(ctx: &eframe::egui::Context) {
    *lock_or_recover(&REPAINT_CTX, "set_repaint_context") = Some(ctx.clone());
}

fn request_repaint() {
    let lock = lock_or_recover(&REPAINT_CTX, "request_repaint");
    if let Some(ctx) = lock.as_ref() {
        ctx.request_repaint();
    }
}

static REOPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static APP_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Lists existing common Zsh and Bash history files without reading their contents.
pub(crate) fn shell_history_sources() -> Vec<crate::shell_history::HistorySource> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();

    if let Some(zdotdir) = std::env::var_os("ZDOTDIR").map(PathBuf::from) {
        let zdotdir = if zdotdir.is_absolute() {
            zdotdir
        } else {
            home.join(zdotdir)
        };
        add_shell_history_candidate(
            &mut candidates,
            &mut seen,
            zdotdir.join(".zsh_history"),
            crate::shell_history::HistoryFormat::Zsh,
        );
    }

    for path in [
        home.join(".zsh_history"),
        home.join(".zhistory"),
        home.join(".bash_history"),
    ] {
        let format = if path.file_name().is_some_and(|name| name == ".bash_history") {
            crate::shell_history::HistoryFormat::Bash
        } else {
            crate::shell_history::HistoryFormat::Zsh
        };
        add_shell_history_candidate(&mut candidates, &mut seen, path, format);
    }

    candidates
}

fn add_shell_history_candidate(
    candidates: &mut Vec<crate::shell_history::HistorySource>,
    seen: &mut HashSet<PathBuf>,
    path: PathBuf,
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

pub(super) fn take_reopen_requested() -> bool {
    REOPEN_REQUESTED.swap(false, Ordering::AcqRel)
}

pub(super) fn is_active() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let ns_app = NSApplication::sharedApplication(mtm);
    ns_app.isActive() && !ns_app.isHidden()
}

pub(super) fn hide_app() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    APP_HIDDEN.store(true, Ordering::Release);
    let ns_app = NSApplication::sharedApplication(mtm);
    ns_app.hide(None);
}

pub(super) fn order_front_main_window() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    APP_HIDDEN.store(false, Ordering::Release);
    autoreleasepool(|_| {
        let ns_app = NSApplication::sharedApplication(mtm);
        if ns_app.isHidden() {
            ns_app.unhide(None);
        }
        if !ns_app.isActive() {
            #[allow(deprecated)]
            ns_app.activateIgnoringOtherApps(true);
        }

        for window in ns_app.windows() {
            // Skip AppKit's private internal windows (Touch Bar panels,
            // tooltips, popovers, animation proxies) — mutating their
            // visibility/key state corrupts _NSTouchBarFinderObservation KVO.
            if window.canBecomeMainWindow() {
                window.makeKeyAndOrderFront(None);
            }
        }
    });
}

/// Immediately unhides and orders the main window front on the macOS main queue when
/// the app is currently hidden, so `NSWindow.isVisible` becomes `YES` before `eframe`
/// processes `UserEvent::RequestRepaint` (bypassing its 100 ms invisible-window throttle).
pub(super) fn wake_hidden_window_for_hotkey() {
    if APP_HIDDEN.swap(false, Ordering::AcqRel) {
        dispatch2::DispatchQueue::main().exec_async(|| {
            order_front_main_window();
            request_repaint();
        });
    }
}

/// Height (in points) of the primary screen — the y-flip reference between `AppKit`'s
/// bottom-left-origin global screen space and the facade's top-left-origin space.
/// The primary screen's bottom-left frame origin is `(0, 0)` in `AppKit` space.
fn primary_screen_height(mtm: MainThreadMarker) -> Option<f64> {
    autoreleasepool(|_| {
        let screens = NSScreen::screens(mtm);
        for screen in &screens {
            let frame = screen.frame();
            if frame.origin.x == 0.0 && frame.origin.y == 0.0 {
                return Some(frame.size.height);
            }
        }
        screens
            .firstObject()
            .map(|screen| screen.frame().size.height)
    })
}

/// Cursor position in the facade's global screen space (top-left origin, y increasing
/// downward), converted from `AppKit`'s bottom-left-origin space. `None` off the main
/// thread or when no screen geometry is available.
pub(super) fn cursor_screen_point() -> Option<(f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let point = NSEvent::mouseLocation();
        let primary_height = primary_screen_height(mtm)?;
        Some((point.x, primary_height - point.y))
    })
}

/// Visible (work-area) rect of the monitor containing `point`, in the facade's top-left
/// origin space as `(x, y, width, height)`. Containment uses each screen's full frame;
/// the returned rect excludes the menu bar / Dock (`visibleFrame`). `None` when no
/// screen contains the point (fail-safe: callers keep remembered-position behavior).
pub(super) fn monitor_visible_rect_at(point: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let primary_height = primary_screen_height(mtm)?;
        let x = point.0;
        let y = primary_height - point.1; // AppKit bottom-left space.
        let screens = NSScreen::screens(mtm);
        for screen in &screens {
            let frame = screen.frame();
            let contains = x >= frame.origin.x
                && x < frame.origin.x + frame.size.width
                && y >= frame.origin.y
                && y < frame.origin.y + frame.size.height;
            if contains {
                let visible = screen.visibleFrame();
                return Some((
                    visible.origin.x,
                    primary_height - (visible.origin.y + visible.size.height),
                    visible.size.width,
                    visible.size.height,
                ));
            }
        }
        None
    })
}

/// Moves the main window so its top-left corner lands at `point` (facade top-left origin
/// space). Called before the window is shown so it never flashes at the old position.
/// No-op off the main thread, when no screen geometry is available, or when no main
/// window exists.
pub(super) fn move_main_window_to_top_left(point: (f64, f64)) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(primary_height) = primary_screen_height(mtm) else {
        return;
    };
    autoreleasepool(|_| {
        let ns_app = NSApplication::sharedApplication(mtm);
        for window in ns_app.windows() {
            // Same filter as `order_front_main_window`: skip AppKit's private internal
            // windows (Touch Bar panels, tooltips, popovers, animation proxies).
            if !window.canBecomeMainWindow() {
                continue;
            }
            let window_height = window.frame().size.height;
            // Facade top-left origin -> AppKit bottom-left window-frame origin.
            let origin_y = primary_height - (point.1 + window_height);
            window.setFrameOrigin(NSPoint::new(point.0, origin_y));
            window.displayIfNeeded();
            break;
        }
    });
}

/// Current main-window size in points (the facade's macOS screen unit).
pub(super) fn main_window_size() -> Option<(f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let ns_app = NSApplication::sharedApplication(mtm);
        for window in ns_app.windows() {
            // Same filter as `order_front_main_window`: skip AppKit's private windows.
            if window.canBecomeMainWindow() {
                let frame = window.frame();
                return Some((frame.size.width, frame.size.height));
            }
        }
        None
    })
}

define_class!(
    // SAFETY:
    // - `NSObject` has no subclassing requirements.
    // - `ReopenObserver` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CipherReopenObserver"]
    struct ReopenObserver;

    impl ReopenObserver {
        #[unsafe(method(onNotification:))]
        fn on_notification(&self, _notification: &NSNotification) {
            // Defer window ordering to the next egui frame (ClipboardApp::update checks
            // take_reopen_requested()) instead of mutating AppKit windows re-entrantly
            // inside NSNotificationCenter activation/unhide callbacks.
            APP_HIDDEN.store(false, Ordering::Release);
            REOPEN_REQUESTED.store(true, Ordering::Release);
            request_repaint();
        }
    }
);

impl ReopenObserver {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `ReopenObserver` inherits from `NSObject` with unit ivars; `init` is valid.
        unsafe { msg_send![super(this), init] }
    }
}

// Strictly main-thread-only (guarded by `MainThreadMarker`), so a thread_local
// avoids needing unsafe Send/Sync impls or a Mutex.
thread_local! {
    static REOPEN_OBSERVER: RefCell<Option<Retained<ReopenObserver>>> = const {
        RefCell::new(None)
    };
}

pub(super) fn setup_reopen_observer() {
    static INIT: std::sync::Once = std::sync::Once::new();
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    INIT.call_once(|| {
        autoreleasepool(|_| {
            let center = NSNotificationCenter::defaultCenter();
            let observer = ReopenObserver::new(mtm);

            // SAFETY: `observer` responds to `onNotification:` (defined above), stays retained
            // in `REOPEN_OBSERVER` until `teardown_reopen_observer` removes it, and both
            // notification name constants are valid static `NSNotificationName` globals.
            unsafe {
                // Observe NSApplicationDidBecomeActiveNotification (fires on Dock click, Cmd+Tab, app activate)
                center.addObserver_selector_name_object(
                    &observer,
                    sel!(onNotification:),
                    Some(NSApplicationDidBecomeActiveNotification),
                    None,
                );
                // Observe NSApplicationDidUnhideNotification (fires when macOS unhides on Dock click / Cmd+Tab)
                center.addObserver_selector_name_object(
                    &observer,
                    sel!(onNotification:),
                    Some(NSApplicationDidUnhideNotification),
                    None,
                );
            }

            REOPEN_OBSERVER.with(|cell| {
                *cell.borrow_mut() = Some(observer);
            });
        });
    });
}

pub(super) fn teardown_reopen_observer() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let observer = REOPEN_OBSERVER.with(|cell| cell.borrow_mut().take());
    if let Some(observer) = observer {
        autoreleasepool(|_| {
            let center = NSNotificationCenter::defaultCenter();
            // SAFETY: `observer` was registered with `center` in `setup_reopen_observer`
            // and is still alive until dropped at the end of this block.
            unsafe {
                center.removeObserver(&observer);
            }
        });
    }
    // Release the cloned egui::Context held in the global static on shutdown.
    let mut lock = lock_or_recover(&REPAINT_CTX, "teardown_reopen_observer");
    *lock = None;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const std::ffi::c_void) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state_id: i32) -> *mut std::ffi::c_void;
    fn CGEventCreateKeyboardEvent(
        source: *mut std::ffi::c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut std::ffi::c_void;
    fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const std::ffi::c_void);
}

pub(crate) fn is_trusted() -> bool {
    // SAFETY: `AXIsProcessTrusted` takes no pointers and only queries a global permission flag; no object lifetime is involved.
    unsafe { AXIsProcessTrusted() }
}

pub(crate) fn prompt_permission() -> bool {
    autoreleasepool(|_| {
        let key = ns_string!("AXTrustedCheckOptionPrompt");
        let val = NSNumber::numberWithBool(true);
        let dict = NSDictionary::from_slices(&[key], &[&*val]);
        // SAFETY: `dict` is a valid, toll-free-bridged `CFDictionary` kept alive for the call.
        unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&dict).cast::<std::ffi::c_void>()) }
    })
}

pub(crate) fn open_accessibility_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

pub(super) fn capture_frontmost() {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let Some(frontmost) = workspace.frontmostApplication() else {
            return;
        };
        let pid = frontmost.processIdentifier();
        let Ok(our_pid) = i32::try_from(std::process::id()) else {
            return;
        };

        if pid > 0 && pid != our_pid {
            PREVIOUS_APP_PID.store(pid, Ordering::Relaxed);
        }
    });
}

/// Best-effort source application for the current clipboard content.
///
/// macOS exposes no clipboard-owner API on `NSPasteboard`, so the frontmost
/// application at detection time is the proxy. Called from the monitor thread
/// before the app shows its own window.
pub(super) fn clipboard_source_app() -> Option<super::SourceApp> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let frontmost = workspace.frontmostApplication()?;
        let pid = frontmost.processIdentifier();
        if pid <= 0 {
            return None;
        }
        let id = frontmost
            .bundleIdentifier()
            .map_or_else(|| format!("pid:{pid}"), |s| s.to_string());
        let name = frontmost
            .localizedName()
            .map(|s| s.to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| id.clone());
        Some(super::SourceApp { name, id })
    })
}

/// This app's own bundle identifier, used to recognize self-copies.
pub(super) fn own_source_app_id() -> Option<String> {
    autoreleasepool(|_| {
        NSRunningApplication::currentApplication()
            .bundleIdentifier()
            .map(|s| s.to_string())
    })
}

pub(super) fn restore_focus() {
    // Note: hide_app() is already called on the main thread before spawning
    // the restore/paste worker thread. Calling [NSApplication sharedApplication]
    // from a background thread violates AppKit's main-thread contract (SIGTRAP).
    autoreleasepool(|_| {
        let pid = PREVIOUS_APP_PID.load(Ordering::Relaxed);
        if pid > 0 {
            if let Some(target_app) =
                NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            {
                #[allow(deprecated)]
                let _ = target_app
                    .activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
            }
        }
    });
}

pub(super) fn is_target_foreground() -> bool {
    let target_pid = PREVIOUS_APP_PID.load(Ordering::Relaxed);
    if target_pid <= 0 {
        return false;
    }
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let Some(frontmost) = workspace.frontmostApplication() else {
            return false;
        };
        frontmost.processIdentifier() == target_pid
    })
}

pub(super) fn simulate_paste() {
    // macOS ANSI virtual keycode for 'v' is 9
    const KEY_V: u16 = 9;
    // kCGEventFlagMaskCommand = 0x0010_0000
    const MASK_COMMAND: u64 = 0x0010_0000;
    // kCGHIDEventTap = 0 (flows down into session/app; posting to both HID and SESSION double-pastes)
    const TAP_LOCATION_HID: u32 = 0;
    // kCGEventSourceStateCombinedSessionState = 0
    const SOURCE_STATE_COMBINED_SESSION: i32 = 0;

    // SAFETY: All CoreGraphics constants are fixed; event and source handles are null-checked before flags/post/release, and only handles created here are released.
    unsafe {
        let source = CGEventSourceCreate(SOURCE_STATE_COMBINED_SESSION);

        // Press Command+V
        let event_down = CGEventCreateKeyboardEvent(source, KEY_V, true);
        if !event_down.is_null() {
            CGEventSetFlags(event_down, MASK_COMMAND);
            CGEventPost(TAP_LOCATION_HID, event_down);
            CFRelease(event_down);
        }

        // Brief delay between key down and key up to ensure runloop registration
        std::thread::sleep(std::time::Duration::from_millis(15));

        // Release Command+V
        let event_up = CGEventCreateKeyboardEvent(source, KEY_V, false);
        if !event_up.is_null() {
            CGEventSetFlags(event_up, MASK_COMMAND);
            CGEventPost(TAP_LOCATION_HID, event_up);
            CFRelease(event_up);
        }

        if !source.is_null() {
            CFRelease(source);
        }
    }
}

/// On macOS, `CGEventSetFlags(event, MASK_COMMAND)` explicitly overrides physical modifier state,
/// so waiting for physical modifier release is unnecessary and would stall rapid `Cmd+Option+V` presses.
pub(super) const fn are_modifiers_held(_modifiers: global_hotkey::hotkey::Modifiers) -> bool {
    false
}

pub(super) fn simulate_paste_foreground(
    _release_modifiers: global_hotkey::hotkey::Modifiers,
) -> Result<(), &'static str> {
    if !is_trusted() {
        return Err("Accessibility permission missing");
    }
    simulate_paste();
    Ok(())
}

fn general_pasteboard() -> Option<Retained<NSPasteboard>> {
    // SAFETY: `+[NSPasteboard generalPasteboard]` is a standard AppKit class method.
    // Receiving `Option<Retained<_>>` avoids panicking when the pasteboard server is
    // unavailable (e.g. headless/sandboxed test runners or early login sessions).
    unsafe { msg_send![NSPasteboard::class(), generalPasteboard] }
}

pub(super) fn clipboard_change_token() -> Option<u64> {
    autoreleasepool(|_| {
        let pasteboard = general_pasteboard()?;
        let count = pasteboard.changeCount();
        Some((count as i64).cast_unsigned())
    })
}

pub(super) fn is_clipboard_concealed() -> bool {
    autoreleasepool(|_| {
        let Some(pasteboard) = general_pasteboard() else {
            return false;
        };
        let Some(types) = pasteboard.types() else {
            return false;
        };
        let markers = [
            ns_string!("org.nspasteboard.ConcealedType"),
            ns_string!("org.nspasteboard.AutoGeneratedType"),
            ns_string!("org.nspasteboard.TransientType"),
            ns_string!("com.agilebits.onepassword"),
            ns_string!("de.petermaurer.TransientPasteboardType"),
        ];
        for item_type in types {
            if markers.iter().any(|&marker| &*item_type == marker) {
                return true;
            }
        }
        false
    })
}

pub(super) fn is_clipboard_excel() -> bool {
    autoreleasepool(|_| {
        let Some(pasteboard) = general_pasteboard() else {
            return false;
        };
        let Some(types) = pasteboard.types() else {
            return false;
        };
        let markers = [
            ns_string!("com.microsoft.Excel.Biff12"),
            ns_string!("com.microsoft.Excel.Biff8"),
            ns_string!("com.microsoft.Excel.XMLSpreadsheet"),
            ns_string!("org.openxmlformats.spreadsheetml.sheet"),
        ];
        types
            .iter()
            .any(|item_type| markers.iter().any(|&marker| &*item_type == marker))
    })
}

pub(super) fn read_clipboard_files() -> super::ClipboardFilesRead {
    autoreleasepool(|_| {
        let Some(pasteboard) = general_pasteboard() else {
            return super::ClipboardFilesRead::NotAvailable;
        };
        let file_url_type = ns_string!("public.file-url");
        let has_file_urls = pasteboard
            .types()
            .is_some_and(|types| types.iter().any(|t| &*t == file_url_type));
        if !has_file_urls {
            return super::ClipboardFilesRead::NotAvailable;
        }

        // SAFETY: `-[NSPasteboard pasteboardItems]` is a standard AppKit getter returning
        // `NSArray<NSPasteboardItem *> * _Nullable`.
        let items: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![&*pasteboard, pasteboardItems] };
        let Some(items) = items else {
            return super::ClipboardFilesRead::Rejected;
        };

        let mut urls = Vec::new();
        for item in items {
            // SAFETY: `-[NSPasteboardItem stringForType:]` returns `NSString * _Nullable`.
            let raw: Option<Retained<NSString>> =
                unsafe { msg_send![&*item, stringForType: file_url_type] };
            let Some(raw_ns) = raw else {
                continue;
            };
            if urls.len() >= crate::files::MAX_FILE_REFS {
                return super::ClipboardFilesRead::Rejected;
            }
            let Some(ns_url) = NSURL::URLWithString(&raw_ns) else {
                return super::ClipboardFilesRead::Rejected;
            };
            let resolved = if ns_url.isFileReferenceURL() {
                match ns_url.filePathURL() {
                    Some(path_url) => path_url,
                    None => return super::ClipboardFilesRead::Rejected,
                }
            } else {
                ns_url
            };
            let Some(abs) = resolved.absoluteString() else {
                return super::ClipboardFilesRead::Rejected;
            };
            let Ok(canonical) = crate::files::normalize_file_url(&abs.to_string()) else {
                return super::ClipboardFilesRead::Rejected;
            };
            urls.push(canonical);
        }

        if urls.is_empty() || crate::files::serialize_file_urls(&urls).is_err() {
            return super::ClipboardFilesRead::Rejected;
        }
        super::ClipboardFilesRead::Files(urls)
    })
}

pub(super) fn write_clipboard_files(file_urls: &[String]) -> Result<(), String> {
    if crate::files::serialize_file_urls(file_urls).is_err() {
        return Err("File reference list is invalid or exceeds size limits.".to_string());
    }

    autoreleasepool(|_| {
        let pasteboard =
            general_pasteboard().ok_or_else(|| "System pasteboard is unavailable.".to_string())?;

        let mut ns_urls = Vec::with_capacity(file_urls.len());
        for raw in file_urls {
            let ns_str = NSString::from_str(raw);
            let ns_url = NSURL::URLWithString(&ns_str)
                .ok_or_else(|| "Invalid file reference URL.".to_string())?;
            ns_urls.push(ns_url);
        }

        let objects = NSArray::from_retained_slice(&ns_urls);
        pasteboard.clearContents();
        // SAFETY: `objects` is a valid `NSArray<NSURL *>` and `NSURL` conforms to
        // `NSPasteboardWriting`; AppKit writes standard copy-only file URLs.
        let ok: bool = unsafe { msg_send![&*pasteboard, writeObjects: &*objects] };
        if ok {
            Ok(())
        } else {
            Err("Failed to write file references to the macOS pasteboard.".to_string())
        }
    })
}

/// Reads the RTF/HTML representations from the first pasteboard item, enforcing
/// `MAX_FORMATTED_BYTES` from the `NSData` length before copying any bytes out.
/// Payloads are returned verbatim (opaque passthrough; never parsed here).
pub(super) fn read_clipboard_formats() -> super::ClipboardFormats {
    autoreleasepool(|_| {
        let empty = super::ClipboardFormats::default();
        let Some(pasteboard) = general_pasteboard() else {
            return empty;
        };
        // SAFETY: `-[NSPasteboard pasteboardItems]` returns the current snapshot items.
        let items: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![&*pasteboard, pasteboardItems] };
        let Some(items) = items else {
            return empty;
        };
        let Some(item) = items.firstObject() else {
            return empty;
        };

        let read_type = |uti: &NSString| -> Option<Vec<u8>> {
            // SAFETY: `-[NSPasteboardItem dataForType:]` returns `NSData * _Nullable`
            // for the requested type on this snapshot item.
            let data: Option<Retained<NSData>> = unsafe { msg_send![&*item, dataForType: uti] };
            let data = data?;
            // SAFETY: `length`/`bytes` are standard NSData accessors; the returned
            // pointer is valid for `length` bytes while `data` is retained.
            let len: usize = unsafe { msg_send![&*data, length] };
            if len == 0 || len > super::MAX_FORMATTED_BYTES {
                return None;
            }
            let ptr: *const u8 = unsafe { msg_send![&*data, bytes] };
            if ptr.is_null() {
                return None;
            }
            Some(unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec())
        };

        super::ClipboardFormats {
            rtf: read_type(ns_string!("public.rtf")),
            html: read_type(ns_string!("public.html")),
        }
    })
}

/// Publishes plain text plus any RTF/HTML representations as one pasteboard item
/// so receiving apps can pick the richest representation they accept.
pub(super) fn write_clipboard_text_formatted(
    text: &str,
    formats: &super::ClipboardFormats,
) -> Result<(), String> {
    autoreleasepool(|_| {
        let pasteboard =
            general_pasteboard().ok_or_else(|| "System pasteboard is unavailable.".to_string())?;

        // SAFETY: `+[NSPasteboardItem new]` returns an owned item conforming to
        // NSPasteboardWriting; setters below are standard AppKit accessors.
        let item: Retained<NSPasteboardItem> = unsafe { msg_send![NSPasteboardItem::class(), new] };
        let ns_text = NSString::from_str(text);
        item.setString_forType(&ns_text, ns_string!("public.utf8-plain-text"));
        if let Some(rtf) = &formats.rtf {
            let data = NSData::with_bytes(rtf);
            item.setData_forType(&data, ns_string!("public.rtf"));
        }
        if let Some(html) = &formats.html {
            let data = NSData::with_bytes(html);
            item.setData_forType(&data, ns_string!("public.html"));
        }

        pasteboard.clearContents();
        let objects = NSArray::from_retained_slice(&[item]);
        // SAFETY: `objects` is a valid `NSArray<NSPasteboardItem *>` whose items
        // conform to `NSPasteboardWriting`; AppKit publishes all declared types.
        let ok: bool = unsafe { msg_send![&*pasteboard, writeObjects: &*objects] };
        if ok {
            Ok(())
        } else {
            Err("Failed to write formatted text to the macOS pasteboard.".to_string())
        }
    })
}

pub(super) fn mark_clipboard_concealed() {
    autoreleasepool(|_| {
        let Some(pasteboard) = general_pasteboard() else {
            return;
        };
        let empty_data = NSData::new();
        for marker in [
            ns_string!("org.nspasteboard.ConcealedType"),
            ns_string!("org.nspasteboard.TransientType"),
        ] {
            let types = NSArray::from_slice(&[marker]);
            // SAFETY: `types` is a valid non-empty `NSArray<NSPasteboardType>` and owner is `None`.
            unsafe {
                let _ = pasteboard.addTypes_owner(&types, None);
            }
            let _ = pasteboard.setData_forType(Some(&empty_data), marker);
        }
    });
}

#[link(name = "Vision", kind = "framework")]
extern "C" {}

pub(super) fn supports_image_ocr() -> bool {
    // Apple Vision framework is available on macOS 10.15+.
    // Verify required classes are registered in the ObjC runtime.
    AnyClass::get(c"VNImageRequestHandler").is_some()
        && AnyClass::get(c"VNRecognizeTextRequest").is_some()
}

/// Looks up the two Vision classes needed for OCR, keeping the original
/// class-not-found error messages. This only queries the `ObjC` runtime and
/// performs no message sends, so it needs no autorelease pool of its own.
fn ocr_classes() -> Result<(&'static AnyClass, &'static AnyClass), String> {
    let handler_cls = AnyClass::get(c"VNImageRequestHandler")
        .ok_or_else(|| "VNImageRequestHandler class not found".to_string())?;
    let request_cls = AnyClass::get(c"VNRecognizeTextRequest")
        .ok_or_else(|| "VNRecognizeTextRequest class not found".to_string())?;
    Ok((handler_cls, request_cls))
}

/// # Safety
/// All `ObjC` message sends happen inside the caller's autorelease pool, and
/// `handler_cls` / `request_cls` must be `VNImageRequestHandler` and
/// `VNRecognizeTextRequest`.
unsafe fn build_request_handler(
    png_bytes: &[u8],
    handler_cls: &'static AnyClass,
    request_cls: &'static AnyClass,
) -> Result<(Retained<AnyObject>, Retained<AnyObject>), String> {
    let ns_data = NSData::with_bytes(png_bytes);

    let handler_alloc: Allocated<AnyObject> = msg_send![handler_cls, alloc];
    let handler: Option<Retained<AnyObject>> = msg_send![
        handler_alloc,
        initWithData: &*ns_data,
        options: std::ptr::null::<AnyObject>()
    ];
    let handler = handler.ok_or_else(|| "Failed to create VNImageRequestHandler".to_string())?;

    let request_alloc: Allocated<AnyObject> = msg_send![request_cls, alloc];
    let request: Option<Retained<AnyObject>> = msg_send![request_alloc, init];
    let request = request.ok_or_else(|| "Failed to create VNRecognizeTextRequest".to_string())?;

    // VNRequestTextRecognitionLevelAccurate = 1
    let _: () = msg_send![&*request, setRecognitionLevel: 1_isize];
    let _: () = msg_send![&*request, setUsesLanguageCorrection: true];

    // Enable automatic multi-language detection on macOS 13+ (improves French/non-English accents).
    let supports_auto_lang: bool =
        msg_send![&*request, respondsToSelector: sel!(setAutomaticallyDetectsLanguage:)];
    if supports_auto_lang {
        let _: () = msg_send![&*request, setAutomaticallyDetectsLanguage: true];
    }

    // Remove Vision's default ~1/32 minimum text height floor so small UI/table text is not skipped.
    let supports_min_height: bool =
        msg_send![&*request, respondsToSelector: sel!(setMinimumTextHeight:)];
    if supports_min_height {
        let _: () = msg_send![&*request, setMinimumTextHeight: 0.0_f32];
    }

    Ok((handler, request))
}

/// # Safety
/// `handler` must be a `VNImageRequestHandler` and `request` a `VNRecognizeTextRequest`,
/// called inside an active autorelease pool.
unsafe fn perform_ocr_request(handler: &AnyObject, request: &AnyObject) -> Result<String, String> {
    let req_array = NSArray::from_slice(&[request]);
    let res: Result<(), Retained<NSError>> =
        msg_send![handler, performRequests: &*req_array, error: _];
    match res {
        Ok(()) => Ok(recognized_text(request)),
        Err(err) => {
            let msg = err.localizedDescription().to_string();
            if msg.is_empty() {
                Err("Vision text recognition request failed".to_string())
            } else {
                Err(msg)
            }
        }
    }
}

/// Returns the recognized string of an observation's top candidate.
///
/// # Safety
/// `obs` must be a `VNRecognizedTextObservation` inside an active autorelease pool.
unsafe fn first_candidate_text(obs: &AnyObject) -> Option<String> {
    let top_candidates: Option<Retained<NSArray<AnyObject>>> =
        msg_send![obs, topCandidates: 1_usize];
    let cand = top_candidates?.firstObject()?;
    let str_obj: Option<Retained<NSString>> = msg_send![&*cand, string];
    str_obj.map(|s| s.to_string())
}

/// # Safety
/// `request` must be a `VNRecognizeTextRequest` whose results have been populated
/// inside an active autorelease pool.
unsafe fn recognized_text(request: &AnyObject) -> String {
    let results: Option<Retained<NSArray<AnyObject>>> = msg_send![request, results];
    let Some(results) = results else {
        return String::new();
    };
    let mut lines = Vec::with_capacity(results.len());
    for obs in results {
        if let Some(line) = first_candidate_text(&obs) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

pub(super) fn extract_text_from_png(png_bytes: &[u8]) -> Result<String, String> {
    if !supports_image_ocr() {
        return Err("Apple Vision framework is not available on this macOS version".to_string());
    }
    if png_bytes.is_empty() {
        return Err("Image payload is empty".to_string());
    }

    autoreleasepool(|_| {
        let (handler_cls, request_cls) = ocr_classes()?;
        // SAFETY: Both classes were validated by `ocr_classes()`, all Vision message sends
        // run inside this autorelease pool, and `Retained` releases `handler`/`request` on drop.
        unsafe {
            let (handler, request) = build_request_handler(png_bytes, handler_cls, request_cls)?;
            perform_ocr_request(&handler, &request)
        }
    })
}

// ---------------------------------------------------------------------------
// Outbound native drag-and-drop (NSFilePromiseProvider + multi-format pasteboard)
// ---------------------------------------------------------------------------

static NATIVE_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static NATIVE_DRAG_ENDED: AtomicBool = AtomicBool::new(false);
static NEXT_DRAG_ID: AtomicU64 = AtomicU64::new(1);

struct RetainedDragSession {
    id: u64,
    started_at: std::time::Instant,
    _provider: Retained<CipherDragPromiseProvider>,
    _delegate: Retained<CipherDragDelegate>,
}

thread_local! {
    static ACTIVE_DRAG_SESSIONS: RefCell<Vec<RetainedDragSession>> = const {
        RefCell::new(Vec::new())
    };
}

fn prune_drag_sessions(remove_id: Option<u64>) {
    const MAX_RETAINED_SESSIONS: usize = 8;
    const SESSION_TTL: std::time::Duration = std::time::Duration::from_secs(60);

    ACTIVE_DRAG_SESSIONS.with(|cell| {
        let mut sessions = cell.borrow_mut();
        sessions.retain(|s| {
            remove_id.is_none_or(|id| s.id != id) && s.started_at.elapsed() < SESSION_TTL
        });
        if sessions.len() > MAX_RETAINED_SESSIONS {
            let overflow = sessions.len() - MAX_RETAINED_SESSIONS;
            sessions.drain(..overflow);
        }
    });
}

/// No-op on macOS: drag initiation resolves the live main window safely through
/// `NSApplication::sharedApplication().windows()` filtered by `canBecomeMainWindow`,
/// avoiding an unretained raw `NSView` pointer cache.
pub(super) fn register_main_window(_cc: &eframe::CreationContext<'_>) {}

pub(super) fn is_native_drag_active() -> bool {
    NATIVE_DRAG_ACTIVE.load(Ordering::Acquire)
}

pub(super) fn take_native_drag_ended() -> bool {
    NATIVE_DRAG_ENDED.swap(false, Ordering::AcqRel)
}

fn pasteboard_types_for_payload(payload: &super::DragPayload) -> Vec<&'static str> {
    let mut types = match payload.kind {
        super::DragPayloadKind::Url => vec!["public.url", "public.utf8-plain-text"],
        super::DragPayloadKind::Text => vec!["public.utf8-plain-text"],
        super::DragPayloadKind::Image => vec!["public.png"],
    };
    if matches!(
        payload.kind,
        super::DragPayloadKind::Url | super::DragPayloadKind::Text
    ) {
        if payload.formats.rtf.is_some() {
            types.push("public.rtf");
        }
        if payload.formats.html.is_some() {
            types.push("public.html");
        }
    }
    types
}

const fn promise_uti_for_payload(kind: super::DragPayloadKind) -> &'static str {
    match kind {
        super::DragPayloadKind::Url => "com.apple.web-internet-location",
        super::DragPayloadKind::Image => "public.png",
        super::DragPayloadKind::Text => "public.plain-text",
    }
}

struct DragPromiseIvars {
    payload: super::DragPayload,
}

define_class!(
    // SAFETY:
    // - `NSFilePromiseProvider` is designed to be subclassed to add extra pasteboard types.
    // - `CipherDragPromiseProvider` does not implement `Drop`.
    #[unsafe(super(NSFilePromiseProvider))]
    #[thread_kind = AnyThread]
    #[ivars = DragPromiseIvars]
    #[name = "CipherDragPromiseProvider"]
    struct CipherDragPromiseProvider;

    impl CipherDragPromiseProvider {
        #[unsafe(method_id(writableTypesForPasteboard:))]
        fn writable_types_for_pasteboard(
            &self,
            pasteboard: &NSPasteboard,
        ) -> Retained<NSArray<NSString>> {
            // SAFETY: Calling superclass `writableTypesForPasteboard:` on `NSFilePromiseProvider`.
            let super_types: Retained<NSArray<NSString>> =
                unsafe { msg_send![super(self), writableTypesForPasteboard: pasteboard] };

            let mut ordered: Vec<Retained<NSString>> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();

            // Advertise in-memory pasteboard types FIRST so text/image/URL targets prefer them.
            for uti in pasteboard_types_for_payload(&self.ivars().payload) {
                if seen.insert(uti.to_string()) {
                    ordered.push(NSString::from_str(uti));
                }
            }
            for item in super_types {
                let s = item.to_string();
                if seen.insert(s) {
                    ordered.push(item);
                }
            }

            NSArray::from_retained_slice(&ordered)
        }

        #[unsafe(method_id(pasteboardPropertyListForType:))]
        fn pasteboard_property_list_for_type(
            &self,
            pb_type: &NSString,
        ) -> Option<Retained<AnyObject>> {
            let type_str = pb_type.to_string();
            let payload = &self.ivars().payload;

            let in_memory: Option<Retained<AnyObject>> = if type_str == "public.utf8-plain-text" {
                payload
                    .text
                    .as_deref()
                    .map(|text| NSString::from_str(text).into_super().into_super())
            } else if type_str == "public.url" {
                payload.url.as_deref().and_then(|url_str| {
                    let ns_url_str = NSString::from_str(url_str);
                    let ns_url = NSURL::URLWithString(&ns_url_str)?;
                    // SAFETY: `NSURL` conforms to `NSPasteboardWriting`.
                    unsafe { msg_send![&*ns_url, pasteboardPropertyListForType: pb_type] }
                })
            } else if type_str == "public.png" {
                payload
                    .png_bytes
                    .as_deref()
                    .map(|png| NSData::with_bytes(png).into_super().into_super())
            } else if type_str == "public.rtf" {
                payload
                    .formats
                    .rtf
                    .as_deref()
                    .map(|rtf| NSData::with_bytes(rtf).into_super().into_super())
            } else if type_str == "public.html" {
                payload
                    .formats
                    .html
                    .as_deref()
                    .map(|html| NSData::with_bytes(html).into_super().into_super())
            } else {
                None
            };

            if in_memory.is_some() {
                in_memory
            } else {
                // SAFETY: Delegate file-promise pasteboard types to `NSFilePromiseProvider`.
                unsafe { msg_send![super(self), pasteboardPropertyListForType: pb_type] }
            }
        }
    }
);

impl CipherDragPromiseProvider {
    fn new(payload: super::DragPayload, delegate: &CipherDragDelegate) -> Retained<Self> {
        let uti = NSString::from_str(promise_uti_for_payload(payload.kind));
        let this = Self::alloc().set_ivars(DragPromiseIvars { payload });
        // SAFETY: `initWithFileType:delegate:` is the designated initializer of `NSFilePromiseProvider`.
        unsafe { msg_send![super(this), initWithFileType: &*uti, delegate: delegate] }
    }
}

struct DragDelegateIvars {
    session_id: u64,
    filename: String,
    file_bytes: Vec<u8>,
    queue: Retained<NSOperationQueue>,
}

define_class!(
    // SAFETY:
    // - `NSObject` has no subclassing requirements.
    // - `CipherDragDelegate` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = AnyThread]
    #[ivars = DragDelegateIvars]
    #[name = "CipherDragDelegate"]
    struct CipherDragDelegate;

    impl CipherDragDelegate {
        #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
        fn file_name_for_type(
            &self,
            _provider: &AnyObject,
            _file_type: &NSString,
        ) -> Retained<NSString> {
            NSString::from_str(&self.ivars().filename)
        }

        #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
        fn operation_queue_for_provider(
            &self,
            _provider: &AnyObject,
        ) -> Retained<NSOperationQueue> {
            self.ivars().queue.clone()
        }

        #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
        fn write_promise_to_url(
            &self,
            _provider: &AnyObject,
            url: &NSURL,
            completion_handler: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            autoreleasepool(|_| {
                let write_res = url
                    .path()
                    .map(|p| PathBuf::from(p.to_string()))
                    .ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidInput, "no path")
                    })
                    .and_then(|dest| std::fs::write(&dest, &self.ivars().file_bytes));

                if write_res.is_ok() {
                    completion_handler.call((std::ptr::null_mut(),));
                } else {
                    // POSIX EIO = 5
                    // SAFETY: `errorWithDomain:code:userInfo:` is a standard Objective-C
                    // initializer and accepts `None` for `userInfo`. The returned
                    // `Retained<NSError>` keeps the object alive through the
                    // `completion_handler.call` below, so the raw pointer remains valid.
                    let err = unsafe {
                        NSError::errorWithDomain_code_userInfo(
                            ns_string!("NSPOSIXErrorDomain"),
                            5,
                            None,
                        )
                    };
                    completion_handler.call((Retained::as_ptr(&err).cast_mut(),));
                }

                let session_id = self.ivars().session_id;
                dispatch2::DispatchQueue::main().exec_async(move || {
                    prune_drag_sessions(Some(session_id));
                });
            });
        }

        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_operation_mask(&self, _session: &AnyObject, _context: isize) -> usize {
            // NSDragOperationCopy = 1 (copy-only; never move or delete)
            1
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn dragging_session_ended(
            &self,
            _session: &AnyObject,
            _screen_point: NSPoint,
            operation: usize,
        ) {
            NATIVE_DRAG_ACTIVE.store(false, Ordering::Release);
            NATIVE_DRAG_ENDED.store(true, Ordering::Release);

            // If the drag was cancelled (`NSDragOperationNone == 0`), release the session
            // immediately. Otherwise keep the delegate retained until `writePromiseToURL:`
            // completes asynchronously (or ages out for non-file drops).
            let remove_id = (operation == 0).then_some(self.ivars().session_id);
            dispatch2::DispatchQueue::main().exec_async(move || {
                prune_drag_sessions(remove_id);
                request_repaint();
            });
        }
    }
);

impl CipherDragDelegate {
    fn new(session_id: u64, filename: String, file_bytes: Vec<u8>) -> Retained<Self> {
        let queue = NSOperationQueue::new();
        let this = Self::alloc().set_ivars(DragDelegateIvars {
            session_id,
            filename,
            file_bytes,
            queue,
        });
        // SAFETY: `CipherDragDelegate` inherits from `NSObject`; `init` is valid.
        unsafe { msg_send![super(this), init] }
    }
}

/// Resolves the main `NSView` and its owning `NSWindow` on the main thread.
fn resolve_main_view_and_window(
    mtm: MainThreadMarker,
) -> Option<(Retained<NSView>, Retained<NSWindow>)> {
    let ns_app = NSApplication::sharedApplication(mtm);
    for window in ns_app.windows() {
        if window.canBecomeMainWindow() {
            if let Some(view) = window.contentView() {
                return Some((view, window));
            }
        }
    }
    None
}

/// Resolves the current mouse drag `NSEvent`, synthesizing one if `eframe` is running
/// inside a `RedrawRequested` frame where `NSApp.currentEvent` is not a mouse event.
///
/// # Safety
/// Must be called on the main thread inside an active autorelease pool.
unsafe fn resolve_drag_event(
    mtm: MainThreadMarker,
    window: &NSWindow,
) -> Option<Retained<NSEvent>> {
    let ns_app = NSApplication::sharedApplication(mtm);
    if let Some(ev) = ns_app.currentEvent() {
        let ty = ev.r#type();
        if ty == NSEventType::LeftMouseDown || ty == NSEventType::LeftMouseDragged {
            return Some(ev);
        }
    }

    let screen_loc = NSEvent::mouseLocation();
    let window_loc = window.convertPointFromScreen(screen_loc);
    let uptime = NSProcessInfo::processInfo().systemUptime();
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDragged,
        window_loc,
        NSEventModifierFlags::empty(),
        uptime,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )
}

/// Builds a compact `NSImage` drag preview for `payload`.
///
/// # Safety
/// Must be called on the main thread inside an active autorelease pool.
unsafe fn build_drag_preview_image(payload: &super::DragPayload) -> (Retained<NSImage>, NSSize) {
    const MAX_THUMB: f64 = 64.0;
    const BADGE_SIZE: f64 = 32.0;

    if let Some(ref png) = payload.png_bytes {
        if crate::media::png_header_within_bounds(png) {
            let ns_data = NSData::with_bytes(png);
            if let Some(img) = NSImage::initWithData(NSImage::alloc(), &ns_data) {
                let orig = img.size();
                if orig.width > 0.0 && orig.height > 0.0 {
                    let scale = (MAX_THUMB / orig.width)
                        .min(MAX_THUMB / orig.height)
                        .min(1.0);
                    let size = NSSize::new(
                        (orig.width * scale).max(16.0),
                        (orig.height * scale).max(16.0),
                    );
                    img.setSize(size);
                    return (img, size);
                }
            }
        }
    }

    let symbol = match payload.kind {
        super::DragPayloadKind::Url => ns_string!("link"),
        super::DragPayloadKind::Image => ns_string!("photo"),
        super::DragPayloadKind::Text => ns_string!("doc.text"),
    };
    let size = NSSize::new(BADGE_SIZE, BADGE_SIZE);
    if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(symbol, None) {
        img.setSize(size);
        return (img, size);
    }

    let fallback = NSImage::initWithSize(NSImage::alloc(), size);
    (fallback, size)
}

pub(super) fn start_native_drag(
    payload: super::DragPayload,
    pointer_pos: eframe::egui::Pos2,
) -> Result<super::DragOutcome, super::DragError> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Err(super::DragError::WindowUnavailable);
    };

    autoreleasepool(|_| {
        // SAFETY: Guarded by `MainThreadMarker` and wrapped in `autoreleasepool`.
        unsafe {
            let Some((view, window)) = resolve_main_view_and_window(mtm) else {
                return Err(super::DragError::WindowUnavailable);
            };
            let Some(event) = resolve_drag_event(mtm, &window) else {
                return Err(super::DragError::Platform(
                    "Unable to acquire macOS drag event".to_string(),
                ));
            };

            let (preview_img, preview_size) = build_drag_preview_image(&payload);
            let session_id = NEXT_DRAG_ID.fetch_add(1, Ordering::Relaxed);
            let delegate = CipherDragDelegate::new(
                session_id,
                payload.suggested_filename.clone(),
                payload.file_bytes.clone(),
            );
            let provider = CipherDragPromiseProvider::new(payload, &delegate);

            let dragging_item: Option<Retained<NSDraggingItem>> =
                msg_send![NSDraggingItem::alloc(), initWithPasteboardWriter: &*provider];
            let Some(dragging_item) = dragging_item else {
                return Err(super::DragError::Platform(
                    "AppKit returned nil NSDraggingItem".to_string(),
                ));
            };

            let bounds = view.bounds();
            let view_x = f64::mul_add(preview_size.width, -0.5, f64::from(pointer_pos.x));
            let view_y = f64::mul_add(
                preview_size.height,
                -0.5,
                bounds.size.height - f64::from(pointer_pos.y),
            );
            let frame = NSRect::new(NSPoint::new(view_x, view_y), preview_size);
            dragging_item.setDraggingFrame_contents(frame, Some(&preview_img));

            let items = NSArray::from_retained_slice(&[dragging_item]);

            prune_drag_sessions(None);
            NATIVE_DRAG_ACTIVE.store(true, Ordering::Release);
            ACTIVE_DRAG_SESSIONS.with(|cell| {
                cell.borrow_mut().push(RetainedDragSession {
                    id: session_id,
                    started_at: std::time::Instant::now(),
                    _provider: provider,
                    _delegate: delegate.clone(),
                });
            });

            let session: Option<Retained<AnyObject>> = msg_send![
                &*view,
                beginDraggingSessionWithItems: &*items,
                event: &*event,
                source: &*delegate
            ];
            if session.is_none() {
                NATIVE_DRAG_ACTIVE.store(false, Ordering::Release);
                prune_drag_sessions(Some(session_id));
                return Err(super::DragError::Platform(
                    "AppKit declined to start dragging session".to_string(),
                ));
            }

            Ok(super::DragOutcome::Completed)
        }
    })
}

const MACOS_LAUNCH_AGENT_FILENAME: &str = "com.cipherclipboard.app.plist";

fn macos_launch_agent_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|home| {
        home.join("Library")
            .join("LaunchAgents")
            .join(MACOS_LAUNCH_AGENT_FILENAME)
    })
}

pub(super) fn autostart_status() -> super::AutostartStatus {
    match macos_launch_agent_path() {
        Some(path) if path.is_file() => super::AutostartStatus::Enabled,
        Some(_) | None => super::AutostartStatus::Disabled,
    }
}

pub(super) fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = macos_launch_agent_path()
        .ok_or_else(|| "Could not locate your macOS home directory".to_string())?;
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate CipherClipboard executable: {e}"))?;
        let exe_str = exe
            .to_str()
            .ok_or_else(|| "Executable path is not valid UTF-8".to_string())?;
        let plist = super::format_macos_launch_agent_plist(exe_str)?;
        super::write_file_atomically(&path, &plist)
    } else {
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed to remove Login Item plist: {e}")),
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn normalized_channel_to_u8(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Reads the live macOS accent color (`NSColor.controlAccentColor`) converted to sRGB.
pub(super) fn system_accent_color() -> Option<(u8, u8, u8)> {
    let _mtm = MainThreadMarker::new()?;
    autoreleasepool(|_| {
        let color_cls = AnyClass::get(c"NSColor")?;
        let space_cls = AnyClass::get(c"NSColorSpace")?;
        // SAFETY: `NSColor.controlAccentColor` and `NSColorSpace.sRGBColorSpace` are standard
        // AppKit class properties on macOS 10.14+, called on the main thread inside an autoreleasepool.
        let accent: Option<Retained<AnyObject>> =
            unsafe { msg_send![color_cls, controlAccentColor] };
        let accent = accent?;
        // SAFETY: `sRGBColorSpace` returns a singleton `NSColorSpace` instance.
        let srgb: Option<Retained<AnyObject>> = unsafe { msg_send![space_cls, sRGBColorSpace] };
        let srgb = srgb?;
        // SAFETY: Both `accent` and `srgb` are valid retained AppKit objects.
        let converted: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*accent, colorUsingColorSpace: &*srgb] };
        let converted = converted?;
        // SAFETY: `converted` is guaranteed to be in the sRGB color space, so RGB component
        // accessors are valid and return `CGFloat` (`f64` on 64-bit macOS).
        let (r, g, b): (f64, f64, f64) = unsafe {
            (
                msg_send![&*converted, redComponent],
                msg_send![&*converted, greenComponent],
                msg_send![&*converted, blueComponent],
            )
        };
        Some((
            normalized_channel_to_u8(r),
            normalized_channel_to_u8(g),
            normalized_channel_to_u8(b),
        ))
    })
}

/// Syncs main `NSWindow` appearance (`DarkAqua`/`Aqua`) and opaque backing `backgroundColor`
/// to match the active app theme without enabling full window transparency.
pub(super) fn set_title_bar_dark_mode(is_dark: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    autoreleasepool(|_| {
        let appearance_name = if is_dark {
            ns_string!("NSAppearanceNameDarkAqua")
        } else {
            ns_string!("NSAppearanceNameAqua")
        };
        // SAFETY: `NSAppearance.appearanceNamed:` accepts a valid `NSString` and returns a nullable `NSAppearance`.
        let appearance: Option<Retained<AnyObject>> = AnyClass::get(c"NSAppearance")
            .and_then(|cls| unsafe { msg_send![cls, appearanceNamed: appearance_name] });

        let (r, g, b): (f64, f64, f64) = if is_dark {
            (30.0 / 255.0, 30.0 / 255.0, 30.0 / 255.0)
        } else {
            (242.0 / 255.0, 242.0 / 255.0, 247.0 / 255.0)
        };
        // SAFETY: `colorWithSRGBRed:green:blue:alpha:` is a standard `NSColor` factory method taking four `CGFloat`s.
        let bg_color: Option<Retained<AnyObject>> =
            AnyClass::get(c"NSColor").and_then(|cls| unsafe {
                msg_send![cls, colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0_f64]
            });

        let ns_app = NSApplication::sharedApplication(mtm);
        for window in ns_app.windows() {
            if window.canBecomeMainWindow() {
                if let Some(ref app_appearance) = appearance {
                    // SAFETY: `window` is a live main-capable `NSWindow` and `app_appearance` is a valid `NSAppearance`.
                    let _: () = unsafe { msg_send![&*window, setAppearance: &**app_appearance] };
                }
                if let Some(ref color) = bg_color {
                    // SAFETY: `window` is a live main-capable `NSWindow` and `color` is a valid `NSColor`.
                    let _: () = unsafe { msg_send![&*window, setBackgroundColor: &**color] };
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_or_recover_recovers_poisoned_mutex() {
        let mutex = Mutex::new(0_u8);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("intentional poison for poison-recovery test");
        }));
        assert!(result.is_err());
        assert!(mutex.is_poisoned());

        *lock_or_recover(&mutex, "test") = 42;
        assert_eq!(*lock_or_recover(&mutex, "test-assert"), 42);
    }

    fn test_drag_payload(
        kind: super::super::DragPayloadKind,
        formats: super::super::ClipboardFormats,
    ) -> super::super::DragPayload {
        super::super::DragPayload {
            kind,
            suggested_filename: "clipboard-test.txt".to_string(),
            file_bytes: b"hello".to_vec(),
            text: Some("hello".to_string()),
            url: None,
            png_bytes: None,
            formats,
        }
    }

    #[test]
    fn pasteboard_type_ordering_prioritizes_in_memory_formats() {
        let empty = super::super::ClipboardFormats::default();
        assert_eq!(
            pasteboard_types_for_payload(&test_drag_payload(
                super::super::DragPayloadKind::Text,
                empty.clone()
            )),
            vec!["public.utf8-plain-text"]
        );
        assert_eq!(
            pasteboard_types_for_payload(&test_drag_payload(
                super::super::DragPayloadKind::Url,
                empty.clone()
            )),
            vec!["public.url", "public.utf8-plain-text"]
        );
        assert_eq!(
            pasteboard_types_for_payload(&test_drag_payload(
                super::super::DragPayloadKind::Image,
                empty
            )),
            vec!["public.png"]
        );
        let rich = super::super::ClipboardFormats {
            rtf: Some(br"{\rtf1 hi}".to_vec()),
            html: Some(b"<b>hi</b>".to_vec()),
        };
        assert_eq!(
            pasteboard_types_for_payload(&test_drag_payload(
                super::super::DragPayloadKind::Text,
                rich
            )),
            vec!["public.utf8-plain-text", "public.rtf", "public.html"]
        );
        assert_eq!(
            promise_uti_for_payload(super::super::DragPayloadKind::Url),
            "com.apple.web-internet-location"
        );
    }

    #[test]
    fn start_native_drag_off_main_thread_returns_window_unavailable() {
        let payload = super::super::DragPayload {
            kind: super::super::DragPayloadKind::Text,
            suggested_filename: "clipboard-text-20261201-120000.txt".to_string(),
            file_bytes: b"hello".to_vec(),
            text: Some("hello".to_string()),
            url: None,
            png_bytes: None,
            formats: super::super::ClipboardFormats::default(),
        };
        let handle =
            std::thread::spawn(move || start_native_drag(payload, eframe::egui::Pos2::ZERO));
        let result = handle.join().unwrap();
        assert_eq!(result, Err(super::super::DragError::WindowUnavailable));
    }
}
