# Documentation Maintenance Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 6 (0 Critical, 0 High, 2 Medium, 4 Low)
- **Estimated Remediation Effort**: 2 hours
- **Evidence Commands Run**:
  - `grep -nE 'internal-docs/prompts/|2026-02-14_AGENT_INSTRUCTIONS_UPDATE_CLANG_TIDY_STATUS|cmake-build-health\.md' docs/prompts-review/master-orchestrator.md || true` (0 matches)
  - `grep -RInE 'TODO|FIXME|TBD' README.md AGENTS.md docs/SECURITY_LESSONS.md docs/MULTIPLATFORM_LESSONS.md docs/CONCURRENCY_AND_PERF_LESSONS.md docs/prompts-review/` (0 active TODOs; only prompt template instructions matched)
  - `rg -n 'windows\.rs|db\.rs|transform\.rs|history_view\.rs' README.md AGENTS.md CHANGELOG.md docs/SECURITY_LESSONS.md docs/MULTIPLATFORM_LESSONS.md docs/CONCURRENCY_AND_PERF_LESSONS.md docs/DOCUMENTATION_INDEX.md`
  - `rg -n 'unsafe fn ' src/` and `rg -n '# (Safety|Errors|Panics)' src/` + Python scan of `pub fn ... -> Result` across `src/`
  - Note: `cargo test --doc --locked` and `cargo doc --no-deps --all-features --locked` were **not run** per Phase 5 orchestrator batch constraints; test baseline read from `baseline_evidence.txt` (`cargo fmt` exit 0, `cargo check` exit 0, `cargo clippy` exit 0, `cargo test` 217 passed).

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### 1. Stale monolithic module paths across normative docs after recent refactors
- **Document / section**:
  - `README.md` — `## Architecture Overview` and `## Project Structure`
  - `AGENTS.md` — `## Security & Platform Hardening` and `## Multiplatform Organization`
  - `docs/SECURITY_LESSONS.md` — `## 4. Platform FFI, unsafe, & Window Lifecycle Safety`
  - `docs/MULTIPLATFORM_LESSONS.md` — `## 1. Organizing Platform-Specific Rust Code` and `## Windows Tray Context Menu & Taskbar / Alt+Tab Guardrails`
- **Severity**: Medium
- **Evidence**:
  - `README.md:118`:
    ```text
    │  - Built-in transforms & AI prompt presets (transform.rs)  │
    ```
  - `README.md:142-166`:
    ```text
    │   ├── app/              # egui UI layout, history view, password generator, shell picker & settings
    │   │   ├── mod.rs
    │   │   ├── history_view.rs
    │   │   ├── generator_view.rs
    │   │   ├── settings_view.rs
    │   │   └── shell_history_import.rs
    │   ├── db.rs             # rusqlite + SQLCipher encrypted database wrapper & migrations
    ...
    │   ├── transform.rs      # Deterministic text transformations & AI prompt preparation presets
    ...
    │   ├── platform/         # OS-level window focus capture, restoration & auto-paste
    │   │   ├── mod.rs
    │   │   ├── fs_security.rs# Filesystem ACL hardening, permissions & DPAPI fallback
    │   │   ├── macos.rs
    │   │   ├── windows.rs
    │   │   └── linux.rs
    ```
  - `AGENTS.md:7, 17`:
    ```markdown
    - Keep `unsafe_code = "deny"` crate-wide; confine all FFI `unsafe` code strictly to `src/platform/macos.rs` and `src/platform/windows.rs`.
    - **Confine platform `#[cfg(target_os = ...)]` / `#[cfg(unix)]` attributes to `src/platform/` (`mod.rs`, `fs_security.rs`, `linux.rs`, `macos.rs`, `windows.rs`).**
    ```
  - `docs/SECURITY_LESSONS.md:36`:
    ```markdown
    - **Isolate `unsafe` behind crate-wide `#![deny(unsafe_code)]`.** Allow `unsafe_code` only in the OS FFI backend modules (`src/platform/macos.rs` and `src/platform/windows.rs`), keeping `src/platform/mod.rs`, `src/platform/linux.rs`, and all application/UI/DB logic 100% safe Rust.
    ```
  - `docs/MULTIPLATFORM_LESSONS.md:9, 75, 76, 79`:
    ```markdown
    - **Use OS submodules (`src/platform/{mod,fs_security,macos,windows,linux}.rs`), not a single monolith.** ... (`src/platform/macos.rs` and `src/platform/windows.rs`).
    - ... Native [`WindowsTray`](src/platform/windows.rs) runs its own `windows-tray` message pump ...
    - ... `find_main_window()` in `src/platform/windows.rs` caches `MAIN_HWND` ...
    - ... Exercise Win32 icon, window, and menu creation directly via unit tests in `src/platform/windows.rs` (`test_windows_tray_primitives_and_cleanup`).
    ```
  - Actual layout (`baseline_evidence.txt:23-70` & `rg`):
    - `src/platform/windows/{mod,tray,drag,clipboard,dpapi,ocr}.rs` (`WindowsTray` is in `src/platform/windows/tray.rs`; `find_main_window` and `test_windows_tray_primitives_and_cleanup` are in `src/platform/windows/mod.rs:1030`; `#![allow(unsafe_code)]` is in `src/platform/windows/mod.rs:1`).
    - `src/db/{mod.rs,tests.rs}` (commit `696cdce`).
    - `src/transform/{mod,ai,cleanup,excel,text,tests}.rs` (commit `969ad87`).
    - `src/app/` now also contains `card_view.rs`, `card_menu.rs`, `chrome_view.rs`, `dialogs.rs`, `keyboard.rs`, `paste_stack.rs`, and `window_state.rs` (commits `7dcc1e9`, `16fd0e4`). `src/files.rs` is also omitted from the `README.md` tree.
- **Drift**: Recent structural refactors split `windows.rs`, `db.rs`, `transform.rs`, and `app/history_view.rs` into submodules, leaving outdated file paths in all four normative docs and a broken relative link `[WindowsTray](src/platform/windows.rs)` in `docs/MULTIPLATFORM_LESSONS.md:75`.
- **Impact**: Onboarding friction for contributors and coding agents following `AGENTS.md` / lesson invariants, plus broken doc navigation.
- **Recommendation**: Update `src/platform/windows.rs` references to `src/platform/windows/` (and fix the relative link in `docs/MULTIPLATFORM_LESSONS.md:75` to `../src/platform/windows/tray.rs`), and refresh the `README.md` `Project Structure` tree and `Architecture Overview` diagram to reflect `src/db/`, `src/transform/`, `src/platform/windows/`, `src/app/` submodules, and `src/files.rs`.

#### 2. `README.md` omits pure Wayland limitations, macOS Accessibility permission, log details, and troubleshooting
- **Document / section**: `README.md` — `## Known Limitations` and `## Running the Application`
- **Severity**: Medium
- **Evidence**:
  - `README.md:273-279` (`## Known Limitations`) lists Monochrome Emoji rendering, Windows UIPI, Windows `Alt+Space`, and Linux Outgoing Concealed Markers only.
  - `rg -in 'app\.log|wayland|accessibility|occupied|troubleshoot' README.md` returns only lines 190 and 278 (passing mentions of `X11/Wayland`).
  - Contrast with internal docs & code:
    - `docs/MULTIPLATFORM_LESSONS.md:52`: `Accessibility permission is required for synthetic Cmd+V. Surface permission status (AXIsProcessTrusted) and direct Settings deep-link ...`
    - `docs/MULTIPLATFORM_LESSONS.md:60-62`: pure Wayland without XWayland has no X11 focus/window tracking or X11 key-grab fallback (`x11rb::connect(None)` fails; `hide_on_blur` falls back to `!is_focused`).
    - `src/logging.rs:7, 26, 59-67`: writes `[ts] [level] message` to `<app_data>/app.log` via `open_restricted_append_file` (`0600` on Unix inside `0700` dir) and rotates to `app.log.old` at `MAX_LOG_BYTES = 1024 * 1024` (1 MiB); release builds never log clipboard contents (`docs/SECURITY_LESSONS.md:47`).
- **Drift**: End-user documentation covers keyring loss/recovery well (`README.md:225-250`), but omits macOS Accessibility setup for auto-paste/Paste Next, pure Wayland behavior, troubleshooting for hotkey conflicts / transient clipboard-occupied errors, and log file location/permissions/rotation/redaction.
- **Impact**: Users on macOS (auto-paste blocked before Accessibility grant), pure Wayland (missing global hotkeys/auto-paste), or Windows (hotkey conflict with Windows Terminal/PowerToys) have no README guidance to diagnose or resolve common setup issues.
- **Recommendation**: Add a concise `## Troubleshooting & Diagnostics` section to `README.md` covering: (1) macOS Accessibility permission for auto-paste / Paste Next, (2) pure Wayland limitations vs. X11/XWayland, (3) global hotkey registration conflicts and rebinding, (4) transient clipboard-occupied retries, and (5) `app.log` location, `0600` permissions, 1 MiB rotation (`app.log.old`), and secret-redaction guarantees.

### Low

#### 3. Inaccurate description of `src/logging.rs` in `README.md`
- **Document / section**: `README.md` — `## Project Structure`
- **Severity**: Low
- **Evidence**:
  - `README.md:152`:
    ```text
    │   ├── logging.rs        # In-memory diagnostics ring-buffer & file logging
    ```
  - `src/logging.rs:1-71`:
    ```rust
    //! Safe, panic-resilient, size-capped application log writer (`app.log`).
    ```
    Contains only `LOG_LOCK`, `LOG_DIR`, `LOG_FILE`, and file rotation/append logic — no in-memory ring buffer.
- **Drift**: Description claims an in-memory diagnostics ring buffer that does not exist in `src/logging.rs`.
- **Impact**: Minor contributor confusion when looking for in-memory log inspection.
- **Recommendation**: Update `README.md:152` to `# Panic-resilient, size-capped file logging (app.log)`.

#### 4. Stale unit test count in `docs/TESTING.md`
- **Document / section**: `docs/TESTING.md` — `## What runs today`
- **Severity**: Low
- **Evidence**:
  - `docs/TESTING.md:7`:
    ```markdown
    - `cargo test --all-targets --locked` — 101 unit tests (102 across platforms) across 17 source files as of 2026-11-21
    ```
  - `baseline_evidence.txt:331`:
    ```text
    test result: ok. 217 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.01s
    ```
- **Drift**: Test suite more than doubled (from 101 to 217 on Linux) since 2026-11-21 without updating `docs/TESTING.md`.
- **Impact**: Understates test coverage for contributors and reviewers consulting `docs/TESTING.md`.
- **Recommendation**: Update `docs/TESTING.md:7` to reflect the current count (217 unit tests on Linux as of 2026-12-02) or phrase it without a brittle hardcoded total.

#### 5. Outdated `REOPEN_OBSERVER` type detail in `docs/CONCURRENCY_AND_PERF_LESSONS.md`
- **Document / section**: `docs/CONCURRENCY_AND_PERF_LESSONS.md` — `## 2. Locks, Shared State, & Memory Ordering`
- **Severity**: Low
- **Evidence**:
  - `docs/CONCURRENCY_AND_PERF_LESSONS.md:24`:
    ```markdown
    - Strictly main-thread-only FFI handles (macOS `REOPEN_OBSERVER`, guarded by `is_main_thread()`) belong in `thread_local! { Cell<*mut Object> }` rather than `unsafe impl Send/Sync` + `Mutex`.
    ```
  - `src/platform/macos.rs:208-211`:
    ```rust
    thread_local! {
        static REOPEN_OBSERVER: RefCell<Option<Retained<ReopenObserver>>> = const {
            RefCell::new(None)
        };
    }
    ```
- **Drift**: The invariant (thread-local main-thread storage instead of `unsafe impl Send/Sync` + `Mutex`) still holds, but the concrete type was modernized from `Cell<*mut Object>` to `RefCell<Option<Retained<ReopenObserver>>>`.
- **Impact**: Minor code-to-doc drift when reading macOS FFI conventions.
- **Recommendation**: Update `docs/CONCURRENCY_AND_PERF_LESSONS.md:24` to reference `thread_local! { RefCell<Option<Retained<ReopenObserver>>> }`.

#### 6. No `CHANGELOG.md` and incomplete cross-platform packaging notes
- **Document / section**: Repository root (`CHANGELOG.md` absent) and `README.md` — `## Running the Application`
- **Severity**: Low
- **Evidence**:
  - `ls -la CHANGELOG*` → not present; `.github/workflows/release.yml:273` relies on `generate_release_notes: true`.
  - `Cargo.toml:3, 17-27` declares `version = "0.5.0"` and `[package.metadata.bundle]` (macOS `.app` bundle metadata), `scripts/install-macos.sh` builds/installs the macOS app, and `.github/workflows/release.yml` packages Windows Inno Setup, portable ZIP, MSIX (`scripts/windows/package-msix.ps1`), and Linux `.tar.gz`, whereas `README.md:214-218` only documents Windows release downloads.
- **Drift**: Release history and macOS/Linux packaging workflows are not documented in-repo.
- **Impact**: Contributors cutting releases or building macOS/Linux bundles must inspect `scripts/` and `.github/workflows/release.yml` directly.
- **Recommendation**: Add a short `## Packaging & Releases` subsection to `README.md` linking `scripts/install-macos.sh`, `Cargo.toml`'s `[package.metadata.bundle]`, and `.github/workflows/release.yml`, and consider adding a `CHANGELOG.md` (or explicitly linking GitHub Releases from `README.md`).

## Quick Wins
1. Update `src/platform/windows.rs` → `src/platform/windows/` in `AGENTS.md:7, 17`, `docs/SECURITY_LESSONS.md:36`, and `docs/MULTIPLATFORM_LESSONS.md:9, 75, 76, 79` (fixing the broken `[WindowsTray]` link).
2. Refresh `README.md:118, 140-172` (`Project Structure` and `Architecture Overview`) to reflect the `src/app/`, `src/db/`, `src/transform/`, `src/platform/windows/` splits, `src/files.rs`, and the accurate `src/logging.rs` description.
3. Update the test count in `docs/TESTING.md:7` (101 → 217) and `REOPEN_OBSERVER` type in `docs/CONCURRENCY_AND_PERF_LESSONS.md:24`.

## Recommended Actions
1. **Short term (1 hr):** Apply Quick Wins #1–#3 so all normative contributor docs (`AGENTS.md`, `README.md`, `docs/*LESSONS.md`, `docs/TESTING.md`) match HEAD `16fd0e4`.
2. **Medium term (1 hr):** Add a `## Troubleshooting & Diagnostics` section to `README.md` covering macOS Accessibility permission, pure Wayland behavior, hotkey conflict recovery, clipboard-occupied handling, and `app.log` location/permissions/rotation/redaction, plus a brief packaging pointer for macOS/Linux alongside Windows.

## Coverage
- **1. Rustdoc Quality**: Audited all 17 `unsafe fn` definitions (`src/platform/macos.rs`, `src/platform/windows/{mod,tray,clipboard}.rs`) — all 17 have `/// # Safety` sections; audited all `pub fn` returning `Result` across `src/` — 0 missing `/// # Errors` sections. `cargo test --doc` / `cargo doc` not executed per Phase 5 batch constraints. No findings in this category.
- **2. README and Quickstart**: Reviewed `README.md` against `Cargo.toml`, `.github/workflows/ci.yml`, and `src/`. Findings #1, #2, #3. Build prerequisites (`libx11-dev`, `libxcb1-dev`, `libdbus-1-dev`, `libssl-dev`, `pkg-config`, Strawberry Perl / `OPENSSL_SRC_PERL`) and keyring recovery guidance match CI and code accurately.
- **3. Project Lessons Sync**: Reviewed `AGENTS.md`, `docs/SECURITY_LESSONS.md`, `docs/MULTIPLATFORM_LESSONS.md`, and `docs/CONCURRENCY_AND_PERF_LESSONS.md` against `src/`. Findings #1, #5. All security, platform, and concurrency invariants remain enforced in code.
- **4. Prompt and Report Docs**: Verified all 17 prompt paths in `docs/prompts-review/master-orchestrator.md` exist; verified 0 stale `internal-docs/prompts/` or `cmake-build-health.md` active references in `master-orchestrator.md` (`docs/prompts-review/cmake-build-health.md` is properly marked deprecated). `docs/DOCUMENTATION_INDEX.md` does not exist in this repository. No findings in this category.
- **5. Release and Operational Docs**: Reviewed `Cargo.toml`, `.github/workflows/release.yml`, `scripts/`, `src/logging.rs`, `docs/TESTING.md`, and `README.md`. Findings #2, #4, #6.
