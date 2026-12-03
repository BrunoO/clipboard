# Unsafe & FFI Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 2
- **Medium Issues**: 3
- **Low Issues**: 3
- **Total Findings**: 8
- **Estimated Remediation Effort**: 2.5 hours
- **Evidence Commands Run**:
  - `grep -RInE 'unsafe|extern "system"|extern "C"|#\[link|#!?\[allow\(unsafe_code\)' src`
  - `grep -RInE '\bas\b|addr_of|&raw|repr\(|Cell<\*mut|static mut' src/platform`
  - `grep -RInE 'allow\(unsafe_code\)|extern "system"|extern "C"|#\[link' src`
  - Baseline Linux verification (from pre-run `baseline_evidence.txt` at HEAD `16fd0e4`, `rustc 1.100.0` / `clippy 0.1.100`): `cargo fmt -- --check` (exit 0), `cargo check` (exit 0), `cargo clippy --all-targets --all-features -- -D warnings` (exit 0), `cargo test --all-targets` (217 passed, 0 failed).
  - `cargo +nightly miri test`: **Not run** (per review environment constraint; Windows/macOS FFI code is target-gated and requires real OS APIs).

## Unsafe Inventory

Crate-wide containment is enforced in `Cargo.toml:143-144`:
```toml
[lints.rust]
unsafe_code = "deny"
```

`#![allow(unsafe_code)]` appears in exactly two module roots: `src/platform/macos.rs:1` and `src/platform/windows/mod.rs:1` (which covers the recently split `src/platform/windows/{mod,clipboard,dpapi,drag,ocr,tray}.rs` submodules). `src/platform/mod.rs`, `src/platform/fs_security.rs`, `src/platform/linux.rs`, `src/logging.rs`, and all application, UI, database, and crypto modules contain zero `unsafe` code.

| File | Constructs | Purpose | Safe Wrapper / Containment |
|------|------------|---------|----------------------------|
| `src/platform/windows/mod.rs` | `#![allow(unsafe_code)]`, 2 `unsafe extern "system"` callbacks (`enum_proc`, `enum_instance_window_proc`), 3 `unsafe fn` helpers, ~24 `unsafe` blocks (`windows-sys 0.61`) | Focus capture/restore, `EnumWindows`, named reopen event IPC, `SendInput` paste, keyboard layout (`ToUnicodeEx`), UIPI integrity level (`GetTokenInformation`), DWM dark title bar | Exposed only through safe `pub(super)` / `pub(crate)` functions; `MAIN_HWND` and `PREVIOUS_WINDOW` never leak raw `HWND`s outside `platform::windows` |
| `src/platform/windows/clipboard.rs` | 3 `unsafe fn` helpers, 8 `unsafe` blocks (`windows-sys 0.61`) | `RegisterClipboardFormatW`, `GetClipboardSequenceNumber`, concealed/Excel format checks, `CF_HDROP` read/write | Returns safe `ClipboardFilesRead` / `Result<(), String>` / `Option<u64>` / `bool` |
| `src/platform/windows/dpapi.rs` | 4 `unsafe` blocks (`windows-sys 0.61`) | `CryptProtectData` / `CryptUnprotectData` with `CRYPTPROTECT_UI_FORBIDDEN`, `Zeroize`, `LocalFree` | Returns `Result<Vec<u8>, io::Error>` and `Result<Zeroizing<Vec<u8>>, io::Error>` |
| `src/platform/windows/drag.rs` | 9 `unsafe` blocks (`windows 0.62`, `windows-sys 0.61`), `#[implement(IEnumFORMATETC/IDataObject/IDropSource)]` | Outbound OLE `DoDragDrop`, COM `IDataObject` (`CF_UNICODETEXT`, `UniformResourceLocatorW`, `PNG`, `CF_DIB`, `FileGroupDescriptorW`, `FileContents`) | Returns safe `Result<DragOutcome, DragError>`; `ActiveDragGuard` resets drag atomics on drop |
| `src/platform/windows/tray.rs` | 3 `unsafe fn`, 1 `unsafe extern "system"` (`tray_wnd_proc`), 10 `unsafe` blocks (`windows-sys 0.61`) | Dedicated `windows-tray` thread, `Shell_NotifyIconW` (`NOTIFYICON_VERSION_4`), deferred `TrackPopupMenuEx` | Safe `WindowsTray` RAII struct with deterministic `Drop` (`PostMessageW(WM_CLOSE)` + `join()`) |
| `src/platform/windows/ocr.rs` | 0 `unsafe` blocks (inherits `#![allow(unsafe_code)]` from `windows/mod.rs`) | WinRT `Windows.Media.Ocr` offline text extraction via safe `windows 0.62` bindings | 100% safe Rust; see Finding L1 |
| `src/platform/macos.rs` | `#![allow(unsafe_code)]`, 4 `#[link(..., kind = "framework")] extern "C"` blocks (`ApplicationServices`, `CoreGraphics`, `CoreFoundation`, `Vision`), 3 `define_class!` ObjC subclasses, 7 `unsafe fn`, ~15 `unsafe` blocks (`objc2 0.6`, `objc2-app-kit 0.3`, `objc2-foundation 0.3`) | AppKit activation/hide/reopen observer, Accessibility & `CGEventPost` paste, `NSPasteboard` concealed/Excel/files, Apple Vision OCR, `NSFilePromiseProvider` drag-and-drop | Exposed only through safe `pub(super)` / `pub(crate)` functions; `MainThreadMarker` guards AppKit calls |

Note on Win32 library linking: All Windows FFI calls use `windows-sys 0.61` and `windows 0.62` (which link `kernel32`, `advapi32`, `dwmapi`, `crypt32`, `user32`, `shell32`, `ole32`, `shlwapi` via `windows-targets` import libraries); there are no raw manual `extern "system"` import blocks in `src/platform/windows/`.

## Findings

### Critical
No findings in this category.

### High

#### H1. Potential Win32 `HANDLE` Double-Close in `setup_reopen_observer` / `teardown_reopen_observer` on Thread Spawn Failure
1. **Boundary** — `src/platform/windows/mod.rs:439-478` and `src/platform/windows/mod.rs:481-503` (Windows).
2. **Severity** — High.
3. **Evidence** — `src/platform/windows/mod.rs:439-478`:
   ```rust
   if let Ok(mut lock) = REOPEN_SHUTDOWN.lock() {
       *lock = Some(shutdown_event as usize);
   }

   let reopen_raw = reopen_event as usize;
   let shutdown_raw = shutdown_event as usize;

   let handle = std::thread::Builder::new()
       .name("clipboard-windows-reopen".to_string())
       .spawn(move || { ... });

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
   ```
   And `src/platform/windows/mod.rs:481-502`:
   ```rust
   pub(super) fn teardown_reopen_observer() {
       let shutdown_handle = REOPEN_SHUTDOWN.lock().ok().and_then(|mut lock| lock.take());
       if let Some(raw) = shutdown_handle {
           let handle = raw as HANDLE;
           // SAFETY: handle is a live manual-reset event.
           unsafe {
               SetEvent(handle);
           }
       }
       ...
       if let Some(raw) = shutdown_handle {
           let handle = raw as HANDLE;
           // SAFETY: handle is closed once after joining the background thread.
           unsafe {
               CloseHandle(handle);
           }
       }
   }
   ```
4. **Violated or unverified precondition** — Unique handle ownership / lifetime. `REOPEN_SHUTDOWN` is populated with `shutdown_event` *before* `thread::Builder::spawn`. If thread creation fails, `shutdown_event` is closed in the `else` branch while still stored in `REOPEN_SHUTDOWN`. A subsequent `teardown_reopen_observer()` (called on shutdown or re-init) calls `SetEvent` and `CloseHandle` on the already-closed handle.
5. **Impact** — Double-close of a Win32 kernel handle (`STATUS_INVALID_HANDLE` exception under debuggers, or closing an unrelated newly allocated handle if the OS reused the handle value).
6. **Recommendation** — Store `shutdown_event` into `REOPEN_SHUTDOWN` only inside `if let Ok(handle) = handle`, or clear `REOPEN_SHUTDOWN` in the `else` branch before closing `shutdown_event`. Also log a warning if thread spawn fails.
7. **Verification** — Code inspection + `cargo clippy --all-targets --all-features -- -D warnings` on `windows-latest` + unit test for teardown idempotency.

#### H2. Unretained Raw `*mut AnyObject` (`MAIN_NS_VIEW`) Retained via `Retained::retain` Without Liveness Guarantee
1. **Boundary** — `src/platform/macos.rs:722`, `src/platform/macos.rs:744-755`, and `src/platform/macos.rs:986-1002` (macOS).
2. **Severity** — High.
3. **Evidence** — `src/platform/macos.rs:721-722`:
   ```rust
   thread_local! {
       static MAIN_NS_VIEW: Cell<*mut AnyObject> = const { Cell::new(std::ptr::null_mut()) };
   ```
   `src/platform/macos.rs:744-755`:
   ```rust
   pub(super) fn register_main_window(cc: &eframe::CreationContext<'_>) {
       if MainThreadMarker::new().is_none() {
           return;
       }
       if let Ok(handle) = cc.window_handle() {
           if let RawWindowHandle::AppKit(appkit) = handle.as_raw() {
               MAIN_NS_VIEW.with(|cell| {
                   cell.set(appkit.ns_view.as_ptr().cast::<AnyObject>());
               });
           }
       }
   }
   ```
   `src/platform/macos.rs:988-1001`:
   ```rust
   /// # Safety
   /// Must be called on the main thread inside an active autorelease pool.
   unsafe fn resolve_main_view_and_window(
       mtm: MainThreadMarker,
   ) -> Option<(Retained<NSView>, Retained<NSWindow>)> {
       let cached = MAIN_NS_VIEW.with(Cell::get);
       if !cached.is_null() {
           let view_ptr = cached.cast::<NSView>();
           if let Some(view) = Retained::retain(view_ptr) {
               if let Some(window) = view.window() {
                   return Some((view, window));
               }
           }
       }
   ```
4. **Violated or unverified precondition** — Object lifetime / validity. `MAIN_NS_VIEW` stores an unretained raw pointer that is never invalidated on window teardown. `Retained::retain(view_ptr)` requires `view_ptr` to point to a live, non-deallocated Objective-C object; this precondition is neither enforced nor documented in `resolve_main_view_and_window`'s `# Safety` comment.
5. **Impact** — Use-after-free (`objc_retain` on a deallocated `NSView` -> UB / `SIGSEGV`) if the viewport/view is ever recreated or torn down before `start_native_drag` is called.
6. **Recommendation** — Remove `MAIN_NS_VIEW` and rely on the existing safe fallback immediately below (`src/platform/macos.rs:1003-1010`), which queries `NSApplication::sharedApplication(mtm).windows()` filtered by `window.canBecomeMainWindow()` and `window.contentView()`. Alternatively, store `objc2::rc::Weak<NSView>` and clear it in `teardown_reopen_observer()`.
7. **Verification** — `cargo clippy --all-targets --all-features -- -D warnings` on `macos-latest` + manual macOS drag-and-drop smoke test.

### Medium

#### M1. Nullable Objective-C `initWithPasteboardWriter:` Assumed Non-Null Inside Coarse 60-Line `unsafe` Block
1. **Boundary** — `src/platform/macos.rs:1100-1160` (specifically `src/platform/macos.rs:1119-1120`) (macOS).
2. **Severity** — Medium.
3. **Evidence** — `src/platform/macos.rs:1099-1120`:
   ```rust
   // SAFETY: Guarded by `MainThreadMarker` and wrapped in `autoreleasepool`.
   unsafe {
       ...
       let dragging_item: Retained<NSDraggingItem> =
           msg_send![NSDraggingItem::alloc(), initWithPasteboardWriter: &*provider];
   ```
4. **Violated or unverified precondition** — Nullness. Objective-C `init*` initializers are nullable (`instancetype _Nullable`). Binding the return type of `msg_send!` to `Retained<NSDraggingItem>` rather than `Option<Retained<NSDraggingItem>>` causes `objc2` to panic (which aborts the process in release builds with `panic = "abort"`) if AppKit ever returns `nil`. By contrast, `build_request_handler` (`src/platform/macos.rs:620, 628`) properly receives `Option<Retained<AnyObject>>`. Additionally, a single 60-line `unsafe` block wraps safe Rust layout math and five distinct FFI calls under one generic comment.
5. **Impact** — Unrecoverable process abort if `initWithPasteboardWriter:` returns `nil`; reduced auditability of unsafe invariants.
6. **Recommendation** — Receive `Option<Retained<NSDraggingItem>>`, convert `None` to `Err(super::DragError::Platform(...))`, and tighten the `unsafe` blocks to surround only the actual unsafe operations with per-call `// SAFETY:` comments.
7. **Verification** — `cargo clippy --all-targets --all-features -- -D warnings` on `macos-latest`.

#### M2. Missing `// SAFETY:` Comment on `NSError::errorWithDomain_code_userInfo` in File Promise Callback
1. **Boundary** — `src/platform/macos.rs:927-935` (macOS).
2. **Severity** — Medium.
3. **Evidence** — `src/platform/macos.rs:926-935`:
   ```rust
   // POSIX EIO = 5
   let err = unsafe {
       NSError::errorWithDomain_code_userInfo(
           ns_string!("NSPOSIXErrorDomain"),
           5,
           None,
       )
   };
   completion_handler.call((Retained::as_ptr(&err).cast_mut(),));
   ```
4. **Violated or unverified precondition** — Undocumented safety contract (violates the project's `// SAFETY:` comment rule). `objc2-foundation` marks `errorWithDomain_code_userInfo` `unsafe` because any `userInfo` dictionary entries must satisfy domain-specific Objective-C value type invariants.
5. **Impact** — Auditability gap; future edits passing a `userInfo` dictionary could silently violate AppKit/Foundation contracts.
6. **Recommendation** — Add a `// SAFETY:` comment stating that `userInfo` is `None` (no unchecked dictionary entries) and that `err` stays alive across the synchronous `completion_handler.call(...)` invocation.
7. **Verification** — Code review + `cargo clippy` on `macos-latest`.

#### M3. Direct Field Assignment Through COM `[out]` Pointer in `GetCanonicalFormatEtc`
1. **Boundary** — `src/platform/windows/drag.rs:419-431` (Windows).
2. **Severity** — Medium.
3. **Evidence** — `src/platform/windows/drag.rs:419-431`:
   ```rust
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
   ```
4. **Violated or unverified precondition** — Initialization / `[out]` pointer write discipline. Per COM's `IDataObject::GetCanonicalFormatEtc` specification, `pformatetcout` is an `[out]` parameter that may point to uninitialized `FORMATETC` storage. While `*mut DVTARGETDEVICE` has no drop glue and Rust place-assignment does not create `&mut FORMATETC`, using `(&raw mut (*pformatetcout).ptd).write(std::ptr::null_mut())` makes uninitialized-memory safety explicit and adheres to `SECURITY_LESSONS.md` §4 (`&raw mut`).
5. **Impact** — Fragile against future refactors and inconsistent with project uninit-pointer guidelines; no immediate UB on `Copy` raw pointer fields.
6. **Recommendation** — Replace `(*pformatetcout).ptd = std::ptr::null_mut();` with `(&raw mut (*pformatetcout).ptd).write(std::ptr::null_mut());` and document the COM `[out]` invariant in the `// SAFETY:` comment.
7. **Verification** — `cargo clippy --all-targets --all-features -- -D warnings` on `windows-latest`.

### Low

#### L1. `#![allow(unsafe_code)]` in `src/platform/windows/mod.rs` Unnecessarily Covers 100%-Safe `src/platform/windows/ocr.rs`
1. **Boundary** — `src/platform/windows/mod.rs:1, 6` and `src/platform/windows/ocr.rs:1-71` (Windows).
2. **Severity** — Low.
3. **Evidence** — `src/platform/windows/mod.rs:1-7`:
   ```rust
   #![allow(unsafe_code)]

   mod clipboard;
   mod dpapi;
   mod drag;
   mod ocr;
   mod tray;
   ```
   `src/platform/windows/ocr.rs` contains 0 `unsafe` blocks (verified by `grep` and full file inspection).
4. **Violated or unverified precondition** — Minimal `unsafe` containment (`docs/MULTIPLATFORM_LESSONS.md` §1).
5. **Impact** — Any future `unsafe` added to `ocr.rs` would bypass the crate-wide `unsafe_code = "deny"` lint.
6. **Recommendation** — Add `#![deny(unsafe_code)]` at the top of `src/platform/windows/ocr.rs`.
7. **Verification** — `cargo clippy --all-targets --all-features -- -D warnings` on `windows-latest`.

#### L2. Unchecked `as usize` Casts on `u32` in `read_cf_hdrop_while_open`
1. **Boundary** — `src/platform/windows/clipboard.rs:89, 93, 95, 105` (Windows).
2. **Severity** — Low.
3. **Evidence** — `src/platform/windows/clipboard.rs:88-105`:
   ```rust
   let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
   if count == 0 || (count as usize) > crate::files::MAX_FILE_REFS {
       return crate::platform::ClipboardFilesRead::Rejected;
   }

   let mut urls = Vec::with_capacity(count as usize);
   for idx in 0..count {
       let char_len = DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0) as usize;
   ```
4. **Violated or unverified precondition** — Checked integer conversion convention (`AGENTS.md`, `docs/SECURITY_LESSONS.md` §4). Safe on 32/64-bit Windows (`usize >= 32` bits), so no truncation occurs on supported targets, but inconsistent with `usize::try_from` used in `dpapi.rs` and `tray.rs`.
5. **Impact** — Consistency / lint hygiene only.
6. **Recommendation** — Use `usize::try_from(count)` and `usize::try_from(char_len)` / `usize::try_from(written)` (rejecting on conversion failure).
7. **Verification** — `cargo clippy --all-targets --all-features -- -D warnings` on `windows-latest`.

#### L3. `is_active()` and `hide_app()` on macOS Omit `autoreleasepool`
1. **Boundary** — `src/platform/macos.rs:121-136` (macOS).
2. **Severity** — Low.
3. **Evidence** — `src/platform/macos.rs:121-136`:
   ```rust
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
   ```
4. **Violated or unverified precondition** — `AGENTS.md` / `docs/SECURITY_LESSONS.md` §4 convention ("wrap ObjC calls in `autoreleasepool`"). Both functions are guarded by `MainThreadMarker::new()` and return primitives, so they do not leak inside the AppKit main runloop, making this a defense-in-depth consistency gap rather than an active leak.
5. **Impact** — Negligible in normal GUI runs; minor inconsistency with `order_front_main_window` (`src/platform/macos.rs:143`).
6. **Recommendation** — Wrap both bodies in `autoreleasepool(|_| ...)`.
7. **Verification** — `cargo clippy --all-targets --all-features -- -D warnings` on `macos-latest`.

## Quick Wins
1. **Fix `REOPEN_SHUTDOWN` double-close** (`src/platform/windows/mod.rs:439-478`): Move the `REOPEN_SHUTDOWN` store inside `if let Ok(handle) = handle` (5-line edit, eliminates High FFI handle bug).
2. **Remove `MAIN_NS_VIEW` unretained raw pointer** (`src/platform/macos.rs:722, 744-755, 993-1001`): Use the existing safe `ns_app.windows()` + `canBecomeMainWindow()` lookup directly (eliminates High UAF risk).
3. **Add `#![deny(unsafe_code)]` to `src/platform/windows/ocr.rs`** (1-line edit, locks down 100%-safe WinRT module).
4. **Handle nullable `initWithPasteboardWriter:` & add `// SAFETY:` on `NSError`** (`src/platform/macos.rs:927, 1119`).

## Recommended Actions
1. **Immediate (High):** Fix H1 (`setup_reopen_observer` handle ownership on spawn failure) and H2 (replace `MAIN_NS_VIEW` raw pointer with `ns_app.windows()` lookup or `Weak<NSView>`).
2. **Short-term (Medium):** Fix M1 (`Option<Retained<NSDraggingItem>>` + narrow `unsafe` scope), M2 (`// SAFETY:` comment on `NSError`), and M3 (`&raw mut` write in `GetCanonicalFormatEtc`).
3. **Cleanup (Low):** Apply L1 (`#![deny(unsafe_code)]` in `ocr.rs`), L2 (`usize::try_from` in `clipboard.rs`), and L3 (`autoreleasepool` in `is_active`/`hide_app`).

## Coverage
- **1. Containment**: Reviewed `Cargo.toml`, `src/platform/mod.rs`, `src/platform/fs_security.rs`, `src/platform/linux.rs`, `src/platform/macos.rs`, and all 6 files under `src/platform/windows/`. Crate-wide `unsafe_code = "deny"` is respected everywhere; 1 Low finding (`L1` for `ocr.rs`).
- **2. Unsafe Contract Quality**: Reviewed all `unsafe fn`, `unsafe extern "system"`, and `unsafe` blocks across Windows and macOS modules. Findings: `H1`, `H2`, `M1`, `M2`.
- **3. Raw Pointers and Layout**: Verified `TokenIntegrityBuf` (`#[repr(C, align(8))]`, 256 bytes, `src/platform/windows/mod.rs:868-869`), `FILEGROUPDESCRIPTORW` byte-slice serialization (`src/platform/windows/drag.rs:139-142`), `&raw mut`/`&raw const` usage, and integer conversions. Findings: `M3`, `L2`.
- **4. Mac AppKit / Objective-C**: Verified `MainThreadMarker::new()` guards, `canBecomeMainWindow` filtering (`src/platform/macos.rs:157, 1005`), deferred `NSNotificationCenter` reopen (`src/platform/macos.rs:187-194`), `thread_local!` observer storage (`RefCell<Option<Retained<ReopenObserver>>>`), and `autoreleasepool` usage. Findings: `H2`, `M1`, `M2`, `L3`.
- **5. Windows FFI**: Verified `windows-sys` / `windows` bindings, DPAPI zeroization before `LocalFree` (`src/platform/windows/dpapi.rs:106-112`) and `CRYPTPROTECT_UI_FORBIDDEN`, `icacls.exe` resolution from `%SystemRoot%\System32` with `CREATE_NO_WINDOW` (`src/platform/fs_security.rs:231-302`), UIPI fail-closed check on `PREVIOUS_WINDOW` (`src/platform/windows/mod.rs:846-954`), `AttachThreadInput` balanced attach/detach (`src/platform/windows/mod.rs:258-267, 336-345`), and `WindowsTray` deferred menu tracking (`src/platform/windows/tray.rs:402-419`). Findings: `H1`, `M3`, `L1`, `L2`.
- **6. Linux X11 (safe backend)**: Reviewed `src/platform/linux.rs` (100% safe `x11rb`). Verified per-thread `X11Session` with interned atoms, 5s reconnect backoff on pure Wayland (`X11_RECONNECT_BACKOFF`), `SelectionNotify` filtering (`ev.requestor != win` at line 437), and `QuoteHotkeyFallback` idle blocking (`rx.recv()`) + clean `ungrab_all` on shutdown/disconnect. **No findings in this category.**
- **7. Threading and Reentrancy**: Verified `WindowsTray` (`GWLP_USERDATA` detached in `WM_NCDESTROY`, `Box<TrayWindowState>` dropped after `DestroyWindow`, `Drop` joins thread), `find_main_window` same-thread `GetWindowTextW` guard (`src/platform/windows/mod.rs:135-145, 191`), and macOS `NSNotificationCenter` non-reentrant callback. Finding: `H1` (thread spawn failure cleanup).
- **8. Tooling**: Linux `cargo clippy --all-targets --all-features -- -D warnings` passed (exit 0 in `baseline_evidence.txt`). Miri not run (host constraint + OS FFI dependencies); Windows and macOS target-gated clippy passes are enforced in GitHub Actions CI.
