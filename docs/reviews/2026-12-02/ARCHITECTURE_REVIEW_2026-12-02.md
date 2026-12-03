# Architecture Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 8 (0 Critical, 0 High, 6 Medium, 2 Low)
- **Estimated Remediation Effort**: 10–15 hours
- **Evidence Commands Run**:
  - Baseline evidence read from `baseline_evidence.txt` (HEAD `16fd0e4`, `rustc 1.100.0`, `cargo 1.100.0`): `wc -l`, `cargo fmt -- --check` (exit 0), `cargo check` (exit 0), `cargo clippy --all-targets --all-features -- -D warnings` (exit 0), `cargo test --all-targets` (217 passed, 0 failed, 0 ignored), `cargo tree --duplicates`.
  - Direct inspection commands:
    - `find src -maxdepth 3 -name '*.rs' -print | sort`
    - `git ls-files Cargo.lock`
    - `grep -RInE 'cargo (build|test|check|clippy|bundle)' .github/workflows`
    - `grep -RInE 'thread::Builder|thread::spawn|Arc<|Mutex<|RwLock<|Rc<|RefCell<|thread_local!|impl eframe::App|fn logic\(|fn ui\(|unsafe ' src`
    - `grep -RInE 'cfg!\(|#\[cfg_attr\(' src | grep -v 'src/platform/'`
    - `grep -rn 'get_filtered_indices' src/app/`
    - Python scan of `pub ` items across `src/**/*.rs`.

---

## Architecture Summary (Observed Modules & Edges)

`cipherclipboard` is a single binary-only Cargo package (`Cargo.toml:1-15`, `[[bin]] name = "CipherClipboard"`, `edition = "2021"`, `rust-version = "1.95"`). `Cargo.lock` is committed and both `.github/workflows/ci.yml` and `.github/workflows/release.yml` invoke Cargo with `--locked`. Crate-wide lints enforce `unsafe_code = "deny"`, `unreachable_pub = "warn"`, and `missing_debug_implementations = "warn"` (`Cargo.toml:143-146`), resulting in zero `pub` items anywhere in `src/`.

### Observed Module Map (`src/main.rs:3-23`)
- **Entry & Wiring**: `main` (`src/main.rs`) — panic hook, single-instance lock (`instance`), key resolution (`crypto`), DB open + pending restore (`db`), `AppSettings::load` (`settings`), channel setup, and `eframe::run_native`.
- **UI & Application State**: `app` (`src/app/{mod,card_menu,card_view,chrome_view,dialogs,generator_view,history_view,keyboard,paste_stack,settings_view,shell_history_import,window_state}.rs`), `theme`, `icons`, `tray`.
- **Persistence & Crypto**: `db` (`src/db/{mod,tests}.rs`), `crypto`, `settings`, `media`, `logging`.
- **Background Capture & Hotkeys**: `monitor`, `hotkey`, `instance`.
- **Domain Classifiers & Transforms**: `secret`, `code`, `color`, `files`, `password`, `shell_history`, `transform` (`src/transform/{mod,ai,cleanup,excel,text,tests}.rs`), `script` (sandboxed Rhai).
- **Platform Abstraction**: `platform` (`src/platform/{mod,fs_security,linux,macos}.rs`, `src/platform/windows/{mod,clipboard,dpapi,drag,ocr,tray}.rs`).

### Observed End-to-End Data & Control Flow
```mermaid
flowchart LR
    M["monitor (clipboard-monitor thread)"] -->|"is_clipboard_concealed / read_clipboard_files"| P["platform::*"]
    M -->|"insert_with_excel / insert_image / insert_files"| DB["db::Database (Arc<DatabaseInner>)"]
    DB -->|"classify_text_kind (outside Mutex)"| C["secret / color / code"]
    M -->|"notify_tx.try_send(()) + ctx.request_repaint()"| APP["app::ClipboardApp::logic()"]
    HK["hotkey (hotkey-listener thread)"] -->|"hotkey_tx / paste_next_tx + request_repaint()"| APP
    TRAY["tray (windows-tray thread)"] -->|"tray_tx + request_repaint()"| APP
    APP -->|"refresh_items() / get_image_data()"| DB
    APP -->|"restore_focus_and_paste / submit_paste_next"| PW["platform paste workers"]
```

### Observed Thread Topology
| Thread Name | Spawn Site | Channel / Blocking Primitive | Shutdown / Join |
|---|---|---|---|
| `clipboard-monitor` | `src/monitor.rs:26` | `mpsc::Receiver::recv_timeout(200ms)` + `Disconnected` exit | Joined in `AppServices::shutdown()` (`src/app/mod.rs:223-226`) |
| `hotkey-listener` | `src/hotkey.rs:140` | `crossbeam_channel::select!` (0 idle wakeups) | Joined in `HotkeyService::shutdown()` (`src/hotkey.rs:243-252`) |
| `x11-quote-hotkey` (Linux) | `src/platform/linux.rs:496` | `recv()` when idle / `recv_timeout(50ms)` when active | Joined in `QuoteHotkeyFallback::shutdown()` |
| `focus-paste-worker` | `src/platform/mod.rs:1220` | `mpsc::Receiver::recv()` / `recv_timeout` | Joined in `platform::shutdown_paste_worker()` (`src/app/mod.rs:2096`) |
| `paste-next-worker` | `src/platform/mod.rs:1473` | `mpsc::Receiver::recv()` | Joined in `platform::shutdown_paste_worker()` (`src/platform/mod.rs:1238-1240`) |
| `windows-tray` (Windows) | `src/platform/windows/tray.rs:623` | Win32 `GetMessageW` loop | Joined in `WindowsTray::drop()` (`src/platform/windows/tray.rs:663-686`) |
| `clipboard-windows-reopen` (Windows) | `src/platform/windows/mod.rs:446` | `WaitForMultipleObjects` | Joined in `teardown_reopen_observer()` (`src/platform/windows/mod.rs:481-503`) |
| `image-ocr-worker-{id}` | `src/app/mod.rs:1329` | One-shot `mpsc::Sender::send` | **Detached (not joined)** — see Finding #4 |
| `smoke-quit` (debug only) | `src/main.rs:295` | `thread::sleep` + `tray_tx.send(Quit)` | Debug-only CI smoke hook |

---

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### 1. Non-leaf orchestrator modules (`src/platform/mod.rs` and `src/app/mod.rs`) exceed thin-facade boundaries
- **Area**: `src/platform/mod.rs` (2,341 LOC), `src/app/mod.rs` (2,531 LOC)
- **Severity**: Medium
- **Evidence**:
  - `src/platform/mod.rs` is required by `docs/MULTIPLATFORM_LESSONS.md:9` and `architecture-review.md:17` to act as a thin, 100% safe facade, yet it directly implements:
    - Windows shell-history filesystem scanning (`discover_windows_shell_history_sources`, `src/platform/mod.rs:64-146`),
    - Two complete background worker state machines (`PasteWorker` at lines 1177–1231, `OsPasteNextExecutor` + `PasteNextWorker` at lines 1310–1488),
    - Native drag payload encoders (`build_macos_webloc`, `build_windows_url_shortcut`, `build_drag_payload`, `rgba_to_cf_dib`, lines 1581–1842),
    - 475 lines of inline tests (lines 1867–2342).
  - `src/app/mod.rs` (2,531 LOC) similarly retains `ImageTextureCache`, `FilterCounts`, `AppServices`, backup/restore flows, clipboard read/write helpers, OCR spawning, Paste Stack dispatch, `eframe::App`, and 414 lines of tests.
- **Architectural impact**: Blurs the boundary between OS dispatch facade and stateful worker/serialization subsystems, increasing merge contention and making the dependency graph inside `platform` and `app` harder to audit.
- **Recommendation**: Split `src/platform/mod.rs` into thin dispatch `mod.rs` + `paste_worker.rs` + `drag.rs` + `tests.rs` (keeping all 100% safe Rust), and extract `src/app/clipboard_ops.rs` and `src/app/tests.rs` from `src/app/mod.rs`.
- **Migration risk**: Low — internal `pub(crate)` / `pub(super)` re-exports keep all external call sites unchanged.

#### 2. `#![allow(unsafe_code)]` on `src/platform/windows/mod.rs` weakens `unsafe` isolation for `windows/ocr.rs`
- **Area**: `src/platform/windows/` (`mod.rs`, `ocr.rs`)
- **Severity**: Medium
- **Evidence**:
  - `src/platform/windows/mod.rs:1-6`:
    ```rust
    #![allow(unsafe_code)]

    mod clipboard;
    mod dpapi;
    mod drag;
    mod ocr;
    ```
  - `src/platform/windows/ocr.rs:1-71` uses safe WinRT bindings (`OcrEngine`, `SoftwareBitmap`, `DataWriter`) with zero `unsafe` blocks.
- **Architectural impact**: Because inner `#![allow(unsafe_code)]` inherits down the module tree, `windows/ocr.rs` (and any future safe Windows submodule) silently loses compiler enforcement of `unsafe_code = "deny"`, weakening the security boundary documented in `docs/SECURITY_LESSONS.md:36`.
- **Recommendation**: Add `#![deny(unsafe_code)]` at the top of `src/platform/windows/ocr.rs` (or move `#![allow(unsafe_code)]` into only the submodules that actually invoke Win32/COM FFI).
- **Migration risk**: None — `windows/ocr.rs` already contains zero `unsafe` code.

#### 3. Platform-conditional `#[cfg_attr]` leaks across the `src/platform/` boundary
- **Area**: `src/app/mod.rs`, `src/media.rs`
- **Severity**: Medium
- **Evidence**:
  - `src/app/mod.rs:209-210`:
    ```rust
        #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
        pub(crate) tray_service: Option<TrayService>,
    ```
  - `src/media.rs:99-101`:
    ```rust
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    #[must_use]
    pub(crate) fn png_header_within_bounds(png_bytes: &[u8]) -> bool {
    ```
- **Architectural impact**: Leaks OS knowledge (`target_os = "windows"` / `"macos"`) into application and media modules, breaking the platform-isolation invariant in `AGENTS.md` and `docs/MULTIPLATFORM_LESSONS.md:10`.
- **Recommendation**: Have `media::png_to_rgba` reuse `png_header_within_bounds` (removing the macOS-only `#[cfg_attr]` in `src/media.rs`), and remove the Windows-only `#[cfg_attr]` on `AppServices::tray_service` by keeping `TrayService` uniformly queried/held across platforms.
- **Migration risk**: None — behavior is identical on all three OS targets.

#### 4. Detached per-action OCR threads violate serialized worker ownership and shutdown-join invariants
- **Area**: `src/app/mod.rs` (`start_image_ocr`, `handle_ocr_results`)
- **Severity**: Medium
- **Evidence**:
  - `src/app/mod.rs:1326-1342`:
    ```rust
            let ocr_tx = self.services.ocr_tx.clone();
            let ctx_clone = ctx.clone();
            let thread_name = format!("image-ocr-worker-{id}");
            let spawn_res = std::thread::Builder::new()
                .name(thread_name)
                .spawn(move || {
                    let res = crate::platform::extract_text_from_png(&png_bytes)
                        .map(|text| (id, text))
                        .map_err(|err| (id, err));
                    let _ = ocr_tx.send(res);
                    ctx_clone.request_repaint();
                });

            if let Err(e) = spawn_res {
                crate::logging::log_message("ERROR", &format!("Failed to spawn OCR worker: {e}"));
                self.show_error_toast(&format!("{} Failed to start OCR: {e}", icons::WARNING));
            }
    ```
  - `AppServices` (`src/app/mod.rs:203-228`) holds `ocr_rx` and `ocr_tx` (created as an unbounded `mpsc::channel()` at `src/main.rs:160`), but stores no `JoinHandle` and performs no concurrency limit or shutdown join for OCR workers.
- **Architectural impact**: Rapidly triggering OCR on multiple images spawns unbounded detached OS threads that race on completion order when `handle_ocr_results` (`src/app/mod.rs:1345-1365`) writes extracted text to the clipboard, and in-flight Vision/WinRT OCR calls are not joined during `ClipboardApp::shutdown_resources()` (`src/app/mod.rs:2093-2098`). This diverges from the serialized worker + owned `JoinHandle` pattern enforced for `focus-paste-worker` and `paste-next-worker` (`docs/CONCURRENCY_AND_PERF_LESSONS.md:10-11`).
- **Recommendation**: Replace per-click thread spawning with a single lazy or `AppServices`-owned `image-ocr-worker` thread reading from a bounded channel (and joined in `AppServices::shutdown()`), or track/coalesce active OCR jobs with a single worker slot.
- **Migration risk**: Low — sequential OCR execution prevents out-of-order clipboard overwrites; ensure shutdown doesn't block UI exit indefinitely if a Vision/WinRT call is mid-flight.

#### 5. `Database::export_backup` holds the SQLite `Mutex` across subprocess ACL hardening and atomic file rename
- **Area**: `src/db/mod.rs` (`export_backup`)
- **Severity**: Medium
- **Evidence**:
  - `src/db/mod.rs:1496-1516`:
    ```rust
                let src_conn = self.lock_conn();
                let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)
                    .map_err(|e| format!("Failed to initialize backup: {e}"))?;
                backup
                    .run_to_completion(
                        100,
                        std::time::Duration::ZERO,
                        None::<fn(rusqlite::backup::Progress)>,
                    )
                    .map_err(|e| format!("Failed to export backup: {e}"))?;
                drop(backup);
                drop(dst_conn);

                if crate::platform::fs_security::set_restricted_permissions(&tmp_path) {
                    return Err("Failed to set restrictive permissions on backup file".to_string());
                }

                crate::platform::fs_security::replace_file_atomically(&tmp_path, dest)
                    .map_err(|e| format!("Failed to finalize backup file: {e}"))?;
                Ok(())
            })();
    ```
- **Architectural impact**: `src_conn` (`MutexGuard<Connection>`) is not dropped until the closure exits at line 1516, holding the global SQLite connection lock across `set_restricted_permissions(&tmp_path)` (which spawns `icacls.exe` on Windows) and `replace_file_atomically`. This unnecessarily stalls the background clipboard monitor and UI queries (`docs/CONCURRENCY_AND_PERF_LESSONS.md:18`).
- **Recommendation**: Add `drop(src_conn);` immediately after `drop(backup);` (line 1506).
- **Migration risk**: None — `src_conn` is never referenced after `drop(backup)`.

#### 6. `ClipboardApp::get_filtered_indices()` allocates and scans all items up to 3 times per visible frame
- **Area**: `src/app/mod.rs`, `src/app/chrome_view.rs`, `src/app/history_view.rs`
- **Severity**: Medium
- **Evidence**:
  - `src/app/mod.rs:1909-1934` allocates a fresh `Vec<usize>` scanning `self.items` (up to `MAX_LOADED_HISTORY_ROWS = 25_000`, line 233) and invokes `item.embedded_colors()` when `ContentFilter::Colors` is active:
    ```rust
        fn get_filtered_indices(&self) -> Vec<usize> {
            let filter = self.content_filter;
            self.items
                .iter()
                .enumerate()
                .filter_map(|(idx, item)| { ... })
                .collect()
        }
    ```
  - In a single `ClipboardApp::ui()` pass (`src/app/mod.rs:2039-2077`), `get_filtered_indices()` is invoked three times:
    1. `src/app/mod.rs:1055` (`handle_keyboard_navigation`)
    2. `src/app/chrome_view.rs:281` (`render_paste_stack_mode_chip` inside `render_top_panel`)
    3. `src/app/history_view.rs:43` (`render_central_panel`)
- **Architectural impact**: Contravenes the `docs/CONCURRENCY_AND_PERF_LESSONS.md:54` principle of precomputing per-list UI aggregates on data refresh rather than per frame. With thousands of history items (especially under `ContentFilter::Colors`), triple per-frame scanning and heap allocation degrades UI frame pacing.
- **Recommendation**: Cache `filtered_indices: Vec<usize>` on `ClipboardApp` and rebuild it only when `refresh_items()` runs or `self.content_filter` changes (mirroring `FilterCounts::from_items`).
- **Migration risk**: Low — ensure every mutation to `self.items` or `self.content_filter` (including pin/delete/filter-tab clicks) marks or rebuilds the cache.

---

### Low

#### 7. Coupled Windows reopen-observer state split across two static mutexes and mixed atomic orderings
- **Area**: `src/platform/windows/mod.rs`
- **Severity**: Low
- **Evidence**:
  - `src/platform/windows/mod.rs:384-386`:
    ```rust
    static REOPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
    static REOPEN_SHUTDOWN: Mutex<Option<usize>> = Mutex::new(None);
    static REOPEN_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
    ```
  - `src/platform/windows/mod.rs:402-404` uses `Ordering::AcqRel`, while line 456 uses `Ordering::SeqCst`:
    ```rust
    pub(super) fn take_reopen_requested() -> bool {
        REOPEN_REQUESTED.swap(false, Ordering::AcqRel)
    }
    ...
    REOPEN_REQUESTED.store(true, Ordering::SeqCst);
    ```
- **Architectural impact**: Minor state-cohesion drift from `docs/CONCURRENCY_AND_PERF_LESSONS.md:17,26`: `REOPEN_SHUTDOWN` and `REOPEN_THREAD` are always created and torn down together, and `Release`/`AcqRel` is sufficient for `REOPEN_REQUESTED`.
- **Recommendation**: Group `shutdown_event: usize` and `thread: JoinHandle<()>` into a single `static REOPEN_OBSERVER: Mutex<Option<ReopenObserver>>` and use `Ordering::Release` at line 456 to match `AcqRel` at line 403.
- **Migration risk**: None — `setup_reopen_observer` and `teardown_reopen_observer` are only called on the main thread.

#### 8. Mixed typed vs. `String`/`Box<dyn Error>` error boundaries across internal modules
- **Area**: `src/db/mod.rs`, `src/platform/mod.rs`, `src/hotkey.rs`, `src/script.rs`
- **Severity**: Low
- **Evidence**:
  - Typed boundaries exist for `ClearError` (`src/db/mod.rs:1373`), `PinnedImportError` (`src/db/mod.rs:758`), `MediaError` (`src/media.rs:82,123`), and `DragError` (`src/platform/mod.rs:1555`).
  - Untyped boundaries remain in `Database::validate_backup_file` / `export_backup` (`src/db/mod.rs:1440,1471` -> `Result<(), String>`), `platform::extract_text_from_png` / `write_clipboard_files` / `open_directory` (`src/platform/mod.rs:170,402,788` -> `Result<_, String>`), and `HotkeyService::new` (`src/hotkey.rs:124` -> `Result<Self, Box<dyn std::error::Error>>`).
- **Architectural impact**: Callers at the application boundary cannot match on structured failure modes without string inspection.
- **Recommendation**: Standardize new and high-churn module boundaries on small `pub(crate)` error enums, converting to user-facing strings only in `src/app/` and `src/main.rs`.
- **Migration risk**: Low — internal `pub(crate)` signatures only.

---

## Quick Wins
1. **Drop `src_conn` before `set_restricted_permissions` in `Database::export_backup`** (`src/db/mod.rs:1506`) — 1-line fix eliminating DB lock contention during `icacls.exe` and file rename.
2. **Add `#![deny(unsafe_code)]` to `src/platform/windows/ocr.rs`** — 1-line fix restoring compiler-enforced `unsafe` isolation on Windows OCR.
3. **Eliminate platform `#[cfg_attr]` leaks in `src/media.rs:99` and `src/app/mod.rs:209`** — restores clean `src/platform/` containment.
4. **Cache `filtered_indices` on `ClipboardApp`** — removes 3x per-frame scans and allocations across `ui()`.

---

## Recommended Actions
1. **Immediate (S, ~2h):** Apply Quick Wins 1–4 (`drop(src_conn)`, `windows/ocr.rs` `#![deny(unsafe_code)]`, remove `#[cfg_attr]` leaks, cache `filtered_indices`).
2. **Short-term (M, ~3h):** Replace detached `image-ocr-worker-{id}` threads (`src/app/mod.rs:1329`) with a single `AppServices`-owned OCR worker joined on shutdown, and consolidate `REOPEN_SHUTDOWN` + `REOPEN_THREAD` into one `Mutex<Option<ReopenObserver>>` in `src/platform/windows/mod.rs`.
3. **Medium-term (M, ~4h):** Extract `paste_worker.rs`, `drag.rs`, and `tests.rs` from `src/platform/mod.rs`, and `clipboard_ops.rs` + `tests.rs` from `src/app/mod.rs` to restore thin-facade discipline.

---

## Coverage
- **1. Crate and Target Structure**: Reviewed (`Cargo.toml`, `Cargo.lock`, `.github/workflows/{ci,release}.yml`) — No findings in this category.
- **2. Module Boundaries**: Reviewed — 2 findings (#1, #2). Zero `pub` items leak from the binary crate.
- **3. Platform Facade**: Reviewed — 1 finding (#3). OS-agnostic naming, single-OS submodules, and no-op stubs are otherwise consistent.
- **4. Concurrency Ownership**: Reviewed — 3 findings (#4, #5, #7). All other background threads are named, handle `Disconnected`, and join cleanly on shutdown.
- **5. UI Event-Loop Architecture**: Reviewed — 1 finding (#6). `eframe::App::logic()` vs. `ui()` separation, exact-deadline auto-clear repaints, and lazy image BLOB loading are all properly implemented.
- **6. Error and Data Flow**: Reviewed end-to-end (`monitor` → `db` → `app`) — 1 finding (#8). Classification runs outside the SQLite `Mutex`, multi-statement inserts use a single transaction, and secrets are excluded from search and UI logging.
- **7. API Guidelines**: No public library API surface found.
