# Platform Compatibility Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10 ([Inferred] weighting of 0 critical, 0 high, 4 medium, and 2 low evidence-backed findings; cross-platform architecture at HEAD `16fd0e4` is strong — all Windows/macOS/Linux runtime safety invariants in `docs/MULTIPLATFORM_LESSONS.md` are verified in code, `#[cfg]` predicates are standardized crate-wide, and `windows` is unified at `0.62.2` — with remaining gaps centered on macOS CI release packaging, two minor `cfg_attr` leaks outside `src/platform/`, `unsafe_code` inheritance into safe `windows/ocr.rs`, and documented Linux feature/testing deferrals)
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 6 (0 Critical, 0 High, 4 Medium, 2 Low)
- **Estimated Remediation Effort**: 4–8 hours `[Inferred]` (excluding live Linux desktop testing and macOS code-signing certificate provisioning); not a measured artifact
- **Evidence Commands Run**:
  - `grep -RInE '#\[cfg|cfg_attr|target_os|unix\)' src Cargo.toml deny.toml` → verified all OS `#[cfg]` gates across `src/`, `Cargo.toml`, and `deny.toml`.
  - `rg -n 'cfg(_attr)?!?\(.*(target_os|unix|windows|macos|linux)' src/ --glob '!src/platform/**'` → exactly 3 hits outside `src/platform/`:
    ```text
    src/media.rs:99:#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    src/main.rs:1:#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
    src/app/mod.rs:209:    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ```
  - `rg -n 'allow\(unsafe_code\)|unsafe\s*(\{|fn|impl|extern)|#\[cfg\((windows|macos|linux)\)\]' src/` → zero non-standard `#[cfg(windows|macos|linux)]` predicates; `#![allow(unsafe_code)]` confined strictly to `src/platform/macos.rs:1` and `src/platform/windows/mod.rs:1` (propagating to `src/platform/windows/*.rs`).
  - `rg -n 'name = "windows(-sys)?"' Cargo.lock -A 2` → confirmed single `windows` version (`0.62.2`) and three transitive `windows-sys` versions (`0.52.0`, `0.59.0`, `0.61.2`).
  - Cross-target `cargo check --target x86_64-apple-darwin` / `x86_64-pc-windows-msvc` **not run locally** (Linux-only host; CI coverage verified in `.github/workflows/ci.yml` and shared `baseline_evidence.txt` for `x86_64-unknown-linux-gnu`: `CHECK_EXIT=0`, `CLIPPY_EXIT=0`, `217 passed`).

---

## Target Matrix (Observed Support Only)

| Target Triple (`deny.toml:4-9`) | CI Check / Clippy / Test (`.github/workflows/ci.yml`) | Release Packaging (`.github/workflows/release.yml`) | Real-World Desktop Testing (`README.md:6`) | Feature Parity Summary |
|---|---|---|---|---|
| `aarch64-apple-darwin` | Yes (`macos-latest`: clippy, tests, debug quit smoke test) | No automated job (local `scripts/install-macos.sh` only) | Yes (primary environment) | Full feature set: SQLCipher, Keychain, Vision OCR, File Clipboard, Drag-and-Drop, Shell History, Concealed `DetectAndEmit`, `changeCount`. |
| `x86_64-apple-darwin` | Not explicitly run in CI (`macos-latest` is ARM64) | No automated job | Not explicitly documented | Same source path as `aarch64-apple-darwin` (`[target.'cfg(target_os = "macos")']`). |
| `x86_64-pc-windows-msvc` | Yes (`windows-latest`: clippy, tests incl. Win32 tray unit test) | Yes (Inno Setup `.exe`, portable `.zip` + `vc_redist`, `.msix`, SHA-256, provenance) | Yes | Full feature set: vendored OpenSSL SQLCipher, Credential Manager + DPAPI/icacls, native `WindowsTray`, UIPI guard, WinRT OCR, `CF_HDROP`, OLE Drag-and-Drop, Shell History, Concealed `DetectAndEmit`, `GetClipboardSequenceNumber`. |
| `x86_64-unknown-linux-gnu` | Yes (`ubuntu-latest`: fmt, clippy, tests, `cargo-deny`) | Yes (`ubuntu-22.04` tarball `.tar.gz`, SHA-256, provenance) | **No** (`README.md:6`: not yet tested on a live Linux desktop) | Core history, Secret Service, X11 focus/paste + Wayland fallback, `QuoteFallback`. Deferred/stubbed: File Clipboard, Shell History, Image OCR, Outbound Drag-and-Drop, outgoing concealed markers (`DetectOnly`), clipboard change counter (`None`). |

---

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

**P1 — macOS release packaging missing from `.github/workflows/release.yml` and `x86_64-apple-darwin` untested in CI**
- **Platform / boundary:** macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`) — `deny.toml:4-9`, `.github/workflows/release.yml:21-276`, `.github/workflows/ci.yml:44-46`, `scripts/install-macos.sh:16`
- **Severity:** Medium
- **Evidence:**
  - `deny.toml:4-9` declares both macOS targets:
    ```toml
    targets = [
        { triple = "x86_64-unknown-linux-gnu" },
        { triple = "x86_64-apple-darwin" },
        { triple = "aarch64-apple-darwin" },
        { triple = "x86_64-pc-windows-msvc" },
    ]
    ```
  - `.github/workflows/release.yml` defines only `release-windows` (line 22) and `release-linux` (line 183) — there is no `release-macos` job.
  - `.github/workflows/ci.yml:45` runs `os: [ubuntu-latest, macos-latest, windows-latest]` without an `x86_64-apple-darwin` build or check step.
  - `scripts/install-macos.sh:16` runs `cargo build --release` without `--locked`.
- **Compatibility issue:** Release artifacts and build-provenance attestations are automated for Windows and Linux, but macOS (documented as the primary environment in `README.md:183`) has no automated release job and Intel macOS (`x86_64-apple-darwin`) is never compiled in CI.
- **Impact:** macOS users cannot download attested release bundles from GitHub Releases, and Intel macOS compilation regressions could go undetected until a local build.
- **Recommendation:** Add a `release-macos` job (or document intentional local-only macOS signing in `README.md`), add `--locked` to `scripts/install-macos.sh:16`, and either add an `x86_64-apple-darwin` `cargo check` target in `ci.yml` or drop `x86_64-apple-darwin` from `deny.toml` if Intel Macs are unsupported.

**P2 — Two OS-conditional `#[cfg_attr(..., allow(dead_code))]` attributes remain outside `src/platform/`**
- **Platform / boundary:** Cross-platform facade boundary — `src/media.rs:99`, `src/app/mod.rs:209`
- **Severity:** Medium
- **Evidence:**
  - `AGENTS.md` / `docs/MULTIPLATFORM_LESSONS.md:10,13`: *"Confine platform `#[cfg(target_os = ...)]` / `#[cfg(unix)]` attributes to `src/platform/`"* and avoid `#[cfg_attr(not(target_os = "..."), allow(dead_code))]`.
  - `src/media.rs:99-101`:
    ```rust
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    #[must_use]
    pub(crate) fn png_header_within_bounds(png_bytes: &[u8]) -> bool {
    ```
  - `src/app/mod.rs:209-210`:
    ```rust
        #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
        pub(crate) tray_service: Option<TrayService>,
    ```
- **Compatibility issue:** Minor violation of the crate's strict `src/platform/` encapsulation boundary (`src/main.rs:1`'s crate-level `windows_subsystem` attribute is the only legitimately unavoidable exception).
- **Impact:** Slightly weakens the invariant that `src/app/` and `src/media.rs` are 100% OS-predicate-free; if a future refactor calls `tray_service.shutdown()` or drops `TrayService` uniformly across OSes, the `cfg_attr` becomes unnecessary.
- **Recommendation:** Call `self.tray_service.take()` inside `AppServices::shutdown()` (`src/app/mod.rs:219`) so the field is read on all targets (eliminating line 209's `cfg_attr`), and either reuse `png_header_within_bounds` inside `png_to_rgba` (`src/media.rs:123`) or keep it as a shared helper used on all platforms.

**P3 — Safe WinRT module `src/platform/windows/ocr.rs` inherits `#![allow(unsafe_code)]` from `src/platform/windows/mod.rs`**
- **Platform / boundary:** Windows submodule split — `src/platform/windows/mod.rs:1-6`, `src/platform/windows/ocr.rs:1-71`
- **Severity:** Medium
- **Evidence:**
  - `src/platform/windows/mod.rs:1-7`:
    ```rust
    #![allow(unsafe_code)]

    mod clipboard;
    mod dpapi;
    mod drag;
    mod ocr;
    mod tray;
    ```
  - `src/platform/windows/ocr.rs:1-71` contains zero `unsafe` blocks (uses safe `windows::Media::Ocr::OcrEngine`, `SoftwareBitmap`, `DataWriter`), and also contains a stray comment from the pre-split file at lines 68–70:
    ```rust
    // ---------------------------------------------------------------------------
    // Outbound native drag-and-drop (OLE DoDragDrop + multi-format IDataObject)
    // ---------------------------------------------------------------------------
    ```
- **Compatibility issue:** Putting `#![allow(unsafe_code)]` at the `windows/mod.rs` root opts `ocr.rs` out of the crate-wide `unsafe_code = "deny"` check even though `ocr.rs` requires zero `unsafe`.
- **Impact:** Accidental `unsafe` introduced into `src/platform/windows/ocr.rs` would compile silently on Windows CI without triggering `unsafe_code = "deny"`.
- **Recommendation:** Add `#![deny(unsafe_code)]` at the top of `src/platform/windows/ocr.rs` (or move `#![allow(unsafe_code)]` only to the specific FFI submodules that require it) and remove the stray comment at `src/platform/windows/ocr.rs:68-70`.

**P4 — Linux parity deferrals, unverified live desktop status, and transitive `x11rb` / `windows-sys` version splits**
- **Platform / boundary:** Linux (X11/Wayland) & Windows dependency graph — `README.md:6,15,23,278`, `Cargo.toml:33,105`, `deny.toml:42-46`, `baseline_evidence.txt:285-294`
- **Severity:** Medium
- **Evidence:**
  - `README.md:6`: *"The **Linux** build compiles and passes CI checks, but has not yet been tested on a live Linux desktop."*
  - `src/platform/mod.rs:29-31,740-749,847-851`: Linux returns `false` for `shell_history_import_supported()`, `None` for `clipboard_change_token()`, `ClipboardFilesRead::NotAvailable` for file clipboard, `Ok(DragOutcome::Unsupported)` for native drag, and `ConcealedMarkerSupport::DetectOnly` for concealed markers.
  - `baseline_evidence.txt:285-294`:
    ```text
    x11rb v0.13.2 (*)
    x11rb v0.14.0
    └── cipherclipboard v0.5.0 (/home/antigravity/BrunoO/clipboard)
    ```
  - `Cargo.lock:5065-5085`: `windows-sys` appears at `0.52.0`, `0.59.0`, and `0.61.2` (documented in `deny.toml:42-45`). Notably, `windows` is cleanly unified at a single version (`0.62.2`, `Cargo.lock:4951-4953`).
- **Compatibility issue:** Linux runtime behavior (X11 focus/paste, `QuoteFallback` grabs, Wayland Secret Service, `rfd` portal dialogs) is unverified on a live desktop, and `Cargo.toml:105` (`x11rb = "0.14"`) introduces a second `x11rb`/`x11rb-protocol` major/minor pair alongside transitive `0.13.2`.
- **Impact:** Linux users face feature gaps (disclosed in UI/README) and potential untested desktop-environment edge cases; duplicate `x11rb`/`windows-sys` crates modestly increase compile time.
- **Recommendation:** Track a live Linux desktop smoke-test pass (X11 + Wayland) before removing the README caveat; keep `deny.toml:42-46` duplicate-version baseline updated and unify `x11rb` / `windows-sys` as upstream `winit` / `global-hotkey` / `arboard` release compatible versions.

### Low

**P5 — Normative docs still reference single-file `src/platform/windows.rs` after the `src/platform/windows/` submodule split**
- **Platform / boundary:** Documentation / Windows module layout — `AGENTS.md`, `docs/MULTIPLATFORM_LESSONS.md:9,75,76,79`, `README.md:165`
- **Severity:** Low
- **Evidence:**
  - Commit `1c3234a` (`baseline_evidence.txt:7`) split `src/platform/windows.rs` into `src/platform/windows/{mod,clipboard,dpapi,drag,ocr,tray}.rs`.
  - `docs/MULTIPLATFORM_LESSONS.md:9` still reads: `src/platform/{mod,fs_security,macos,windows,linux}.rs` and `src/platform/windows.rs` (also lines 75, 76, 79).
  - `README.md:165` still lists `windows.rs` under `src/platform/`.
- **Compatibility issue:** Broken doc links (`[WindowsTray](src/platform/windows.rs)` in `docs/MULTIPLATFORM_LESSONS.md:75`) and outdated module layout references.
- **Impact:** Minor contributor/agent confusion when locating Windows FFI subsystems.
- **Recommendation:** Update `AGENTS.md`, `docs/MULTIPLATFORM_LESSONS.md`, and `README.md` to reference `src/platform/windows/{mod,clipboard,dpapi,drag,ocr,tray}.rs`.

**P6 — Local host cannot cross-check macOS/Windows targets; verification relies on GitHub Actions matrix**
- **Platform / boundary:** Build verification — `.github/workflows/ci.yml:40-116`
- **Severity:** Low
- **Evidence:**
  - Local environment is `x86_64-unknown-linux-gnu` (`rustc 1.100.0`); cross-target `cargo check --target x86_64-apple-darwin` and `x86_64-pc-windows-msvc` were not executed.
  - `.github/workflows/ci.yml:44-84` runs `cargo clippy --all-targets --all-features --locked -- -D warnings` and `cargo test --all-targets --locked --verbose` on `[ubuntu-latest, macos-latest, windows-latest]` with zero `continue-on-error` directives, plus the `macos-quit-smoke` test on `macos-latest` (`ci.yml:85-116`).
- **Compatibility issue:** Not a defect — documented verification boundary per `platform-compat-review.md` §7.
- **Impact:** Platform-specific FFI edits on Linux must be validated via PR CI before merge.
- **Recommendation:** Continue relying on the 3-OS CI matrix for all `src/platform/` changes.

---

## Quick Wins
1. **Add `#![deny(unsafe_code)]` to `src/platform/windows/ocr.rs` and remove its stray drag-and-drop comment (`lines 68-70`)**: Immediate safety tightening with zero functional risk (P3).
2. **Eliminate the two `cfg_attr` leaks in `src/app/mod.rs:209` and `src/media.rs:99`**: Restores 100% OS-predicate-free application/media modules (P2).
3. **Add `--locked` to `scripts/install-macos.sh:16` and update `src/platform/windows/` paths in `AGENTS.md`, `docs/MULTIPLATFORM_LESSONS.md`, and `README.md`**: Keeps builds reproducible and docs accurate (P1, P5).

## Recommended Actions
1. **P1 (Immediate):** Fix P3 (`#![deny(unsafe_code)]` in `windows/ocr.rs`) and P2 (remove `cfg_attr` leaks in `src/app/mod.rs` and `src/media.rs`).
2. **P2 (Short-term):** Decide on `x86_64-apple-darwin` support and macOS automated release packaging in `.github/workflows/release.yml` (P1), and sync doc paths for `src/platform/windows/` (P5).
3. **P3 (Medium-term):** Run a live Linux desktop smoke test (X11 + Wayland) to validate `x11rb` focus/paste, `QuoteFallback`, and `keyring` Secret Service before enabling deferred Linux features (P4).

---

## Coverage
- **1. Configuration Consistency**: Verified 100% standardized `#[cfg(target_os = ...)]` / `#[cfg(unix)]` usage (zero `#[cfg(windows|macos|linux)]`), coordinated `eframe 0.37` / `egui_extras 0.37` / `egui_material_icons 0.9` in `Cargo.toml:108-110`, and `deny.toml` targets vs `release.yml` (Findings P1, P2, P4).
- **2. Safe Facade Discipline**: Verified `src/platform/mod.rs`, `src/platform/fs_security.rs`, and `src/platform/linux.rs` are 100% safe Rust; identified `windows/ocr.rs` inheriting `#![allow(unsafe_code)]` (Findings P2, P3, P5).
- **3. Windows**: Verified `WindowsTray` deferred `WM_SHOW_TRAY_MENU` + `WM_NULL` + `test_windows_tray_primitives_and_cleanup` (`windows/tray.rs`), UIPI fail-closed `PREVIOUS_WINDOW` check (`windows/mod.rs:846-954`), `IsIconic` + `AttachThreadInput` (`windows/mod.rs:243-266,338-344`), `GetKeyboardLayout` (`windows/mod.rs:107-112,752`), thread-local `GetWindowTextW` guard (`windows/mod.rs:186-193`), DPAPI with `Zeroizing` (`windows/dpapi.rs`), `icacls.exe` + `CREATE_NO_WINDOW` (`fs_security.rs:232-318`), and unified `windows 0.62.2` (`Cargo.lock:4951-4953`). Minor finding on `ocr.rs` `unsafe_code` inheritance (P3) and transitive `windows-sys` versions (P4).
- **4. macOS**: Verified `MainThreadMarker::new()` guards (`macos.rs:122,130,139`), `autoreleasepool` wrapping across FFI entry points (`macos.rs:143-1098`), `canBecomeMainWindow` filtering (`macos.rs:157,1005`), non-reentrant `NSNotificationCenter` observer (`macos.rs:190-260`), `AXIsProcessTrusted` (`macos.rs:273-305`), explicit framework `#[link]` attributes (`macos.rs:271,277,289,587`), and `on_exit -> process::exit(0)` (`src/app/mod.rs:2108`) with CI smoke test (`ci.yml:85-116`). Finding on release packaging / Intel macOS CI (P1).
- **5. Linux (X11 & Wayland)**: Verified pure-Wayland `None` fallback + `X11_RECONNECT_BACKOFF = 5s` (`linux.rs:14,83,130`), `thread_local!` X11 session (`linux.rs:66`), `QuoteFallback` blocking `recv()` (`linux.rs:595,714`), `clipboard_change_token() -> None` (`platform/mod.rs:745-748`), and `ConcealedMarkerSupport::DetectOnly` disclosure (`platform/mod.rs:847-860`). Finding on deferred parity, untested live desktop, and dual `x11rb` versions (P4).
- **6. Cross-Cutting Data and UI**: Verified OS-appropriate permissions (`0o600` on Unix, DPAPI + `icacls` on Windows in `fs_security.rs`), concealed marker support disclosure, and `platform_select` usage in `src/platform/mod.rs` and `src/theme.rs`. No findings in this category.
- **7. CI Verification**: Verified Linux, macOS, and Windows clippy + test jobs in `.github/workflows/ci.yml` with zero `continue-on-error` and macOS quit smoke test; noted missing macOS release job and local cross-check boundary (Findings P1, P6).
