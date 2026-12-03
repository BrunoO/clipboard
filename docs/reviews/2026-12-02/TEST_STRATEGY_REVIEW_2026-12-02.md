# Test Strategy Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 6 (0 Critical, 0 High, 3 Medium, 3 Low)
- **Estimated Remediation Effort**: 10–14 hours
- **Evidence Commands Run**:
  - `grep -Rc '#\[test\]' src | grep -v ':0$' | sort -t: -k2 -nr`
  - `grep -R '#\[test\]' src | wc -l`
  - `grep -RIn '#\[ignore' src`
  - `grep -RInE 'proptest|quickcheck|fuzz_target|criterion|llvm-cov|tarpaulin|nextest|miri' Cargo.toml .github/ src/`
  - `grep -n 'fn test_' src/db/tests.rs`
  - Baseline test run from `baseline_evidence.txt` (HEAD `16fd0e4`, Linux x86_64, `rustc 1.100.0`): `test result: ok. 217 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.01s`.

## Test Inventory Summary (Measured)
- **Total `#[test]` functions in `src/`**: **225** across 28 source files (217 compiled and executed on Linux; 8 OS-gated tests: 5 in `src/platform/windows/mod.rs`, 3 in `src/platform/macos.rs`).
- **Ignored tests (`#[ignore]`)**: **0**.
- **Integration tests (`tests/`), benchmarks (`benches/`), fuzz targets (`fuzz/`), doc tests**: **None** (binary-only crate `CipherClipboard`; no `src/lib.rs`, `tests/`, `benches/`, or `fuzz/` directories).
- **Smoke tests**: 1 CI macOS quit smoke test (`.github/workflows/ci.yml:85-115`, driven by debug-only `CIPHERCLIPBOARD_SMOKE_QUIT_MS` in `src/main.rs:284-292`).
- **Line/branch coverage**: Coverage not measured locally (`cargo llvm-cov` is configured in `.github/workflows/sonarcloud.yml:38` and feeds `lcov.info` to `sonar-project.properties:10`).

### Inventory by Target Area
| Category | Files | `#[test]` Count |
|---|---|---:|
| Database & Encrypted Storage | `src/db/tests.rs` (45) | 45 |
| Text / AI / Excel / Cleanup Transforms | `src/transform/tests.rs` (38) | 38 |
| Platform Abstractions & FFI | `src/platform/mod.rs` (17), `src/platform/windows/mod.rs` (5), `src/platform/fs_security.rs` (5), `src/platform/macos.rs` (3) | 30 |
| Pure Parsers, Classifiers & Generators | `src/shell_history.rs` (12), `src/code.rs` (9), `src/secret.rs` (8), `src/color.rs` (8), `src/password.rs` (6), `src/files.rs` (5), `src/script.rs` (4), `src/media.rs` (4), `src/theme.rs` (4) | 60 |
| App State, UI & Lifecycle | `src/app/mod.rs` (9), `src/settings.rs` (8), `src/main.rs` (6), `src/app/history_view.rs` (5), `src/app/paste_stack.rs` (3), `src/app/window_state.rs` (2), `src/app/shell_history_import.rs` (2), `src/app/keyboard.rs` (2), `src/logging.rs` (2), `src/tray.rs` (1), `src/monitor.rs` (1), `src/instance.rs` (1) | 42 |
| Crypto & Keyring | `src/crypto.rs` (10) | 10 |
| **Total** | **28 files with tests** (18 source files have 0 tests) | **225** |

## Command Results Table
| Command / Tool | Status | Evidence / Notes |
|---|---|---|
| `cargo test --all-targets --locked` | Pass (from `baseline_evidence.txt`) | `217 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.01s` (`TEST_PIPESTATUS=0`) |
| `cargo test --doc --locked` | Skipped (N/A) | Binary-only crate (`Cargo.toml:13-15`, no `src/lib.rs`) |
| `cargo nextest run --all-targets --locked` | Skipped: tool not configured | Not present in `Cargo.toml` or `.github/workflows/` |
| `cargo llvm-cov --all-targets --locked --lcov --output-path lcov.info` | Configured in CI; not run locally | `.github/workflows/sonarcloud.yml:38` generates `lcov.info` for `sonar-project.properties:10`. Coverage not measured locally. |
| `cargo-fuzz` / `proptest` / `miri` | Skipped: tool not configured | 0 matches in `Cargo.toml`, `.github/`, `src/` |

---

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### TEST-01: Zero unit tests for clipboard text/image monitor loops, `HotkeyService`, and Linux X11 backend
1. **Area**: `src/monitor.rs`, `src/hotkey.rs`, `src/platform/linux.rs`
2. **Severity**: Medium
3. **Evidence**:
   - `grep -Rc '#\[test\]' src` reports `src/monitor.rs:1`, and **0** matches for `src/hotkey.rs` (265 lines) and `src/platform/linux.rs` (766 lines).
   - `src/monitor.rs:328-392` tests only `handle_clipboard_files_read`; `poll_clipboard_text` (`src/monitor.rs:191-232`), `poll_clipboard_image` (`src/monitor.rs:234-295`), `init_clipboard_with_retry` (`src/monitor.rs:116-132`), and the main loop's `change_token` / `Occupied` / `Disconnected` handling (`src/monitor.rs:37-91`) have no unit tests.
   - `src/hotkey.rs:99-111` (`collect_hotkey_entries`), `src/hotkey.rs:140-192` (`hotkey-listener` `select!` shutdown), and `src/platform/linux.rs:688-745` (`QuoteFallback::run_loop` `Disconnected` ungrab & idle blocking) have no unit tests.
4. **Gap**: Core background-thread invariants documented in `docs/CONCURRENCY_AND_PERF_LESSONS.md` (exiting cleanly on `Disconnected` without busy-spinning, returning `PollOutcome::Handled` on unchanged/oversized text to avoid falling through to `get_image()`, not committing `change_token` on `ClipboardOccupied`) are verified only by inspection, not automated tests.
5. **Risk**: Regressions can reintroduce 100% CPU busy-spins on shutdown, redundant multi-MB image reads on Linux, or dropped clipboard captures after transient Windows `ClipboardOccupied` errors.
6. **Recommendation**:
   - Mirror `handle_clipboard_files_read` in `src/monitor.rs` by extracting pure handlers `handle_clipboard_text_read` and `handle_clipboard_image_read` (taking `Result<..., arboard::Error>`), and unit-test `Occupied`, `MAX_TEXT_LENGTH`, duplicate text, oversized image, and `SkipCaptureCandidate` suppression.
   - Add unit tests in `src/hotkey.rs` for `collect_hotkey_entries` and `HotkeyAction::label`, and in `src/platform/linux.rs` for `mods_to_x11` and `drain_until_shutdown` on `Err(Disconnected)`.

#### TEST-02: No property-based tests (`proptest`) or fuzz targets (`cargo-fuzz`) for untrusted input parsers
1. **Area**: `src/media.rs`, `src/files.rs`, `src/color.rs`, `src/secret.rs`, `src/transform/*`, `src/shell_history.rs`
2. **Severity**: Medium
3. **Evidence**:
   - `grep -RInE 'proptest|quickcheck|fuzz_target' Cargo.toml .github/ src/` returned no matches; `ls -la` confirms no `fuzz/` directory.
   - `Cargo.toml:140-141` lists only `tempfile = "3.17"` under `[dev-dependencies]`.
4. **Gap**: All parser/classifier/sanitizer modules rely exclusively on hand-written example unit tests. None are exercised against randomized Unicode, malformed UTF-8/byte boundaries, extreme lengths, or adversarial PNG/file-URL/HTML/ANSI/CSV inputs.
5. **Risk**: Panics from invalid UTF-8 slice boundaries, integer overflows, or pathological performance on untrusted clipboard contents copied from browsers, PDFs, or terminals.
6. **Recommendation**:
   - Add `proptest` as a dev-dependency (or write deterministic fuzz-style corpus tests) asserting no-panic and length/safety bounds for `files::parse_file_list`, `color::extract_colors`, `secret::is_likely_secret`, `transform::*`, and `shell_history::parse_*`.
   - Optionally add `cargo-fuzz` harnesses for `media::png_to_rgba` and `files::parse_file_list` on untrusted byte/string payloads.

#### TEST-03: Zero unit tests in the 6 extracted UI submodules and untested `App::logic()` wake handlers
1. **Area**: `src/app/mod.rs`, `src/app/card_view.rs`, `src/app/card_menu.rs`, `src/app/chrome_view.rs`, `src/app/dialogs.rs`, `src/app/settings_view.rs`, `src/app/generator_view.rs`
2. **Severity**: Medium
3. **Evidence**:
   - `grep -Rc '#\[test\]' src` reports **0** tests in `src/app/settings_view.rs` (1,873 lines), `src/app/card_view.rs` (1,761 lines), `src/app/chrome_view.rs` (677 lines), `src/app/dialogs.rs` (517 lines), `src/app/generator_view.rs` (430 lines), and `src/app/card_menu.rs` (427 lines) — 5,685 lines total.
   - In `src/app/mod.rs:2396-2530`, `handle_monitor_updates`, `handle_clipboard_auto_clear`, and `handle_tray_events` are unit-tested, whereas `handle_hotkey_toggle`, `handle_window_close_request` (`CancelClose`), `handle_app_activation`, and `handle_ocr_results` have no direct unit tests.
4. **Gap**: State transitions inside `App::logic()` (hotkey show/hide toggle, close-request interception when not quitting, OCR result toast/copy dispatch) and pure UI helper logic (e.g., `image_preview_size`, `DialogState` resets, toast expiry) lack regression tests.
5. **Risk**: Regressions in hidden-window wake behavior, accidental app exit on window close instead of hiding to tray, or stale dialog state after UI refactors.
6. **Recommendation**:
   - Extend `src/app/mod.rs` tests using the existing `test_app_with_channels()` harness to cover `handle_hotkey_toggle`, `handle_window_close_request` (`is_quitting = false` vs `true`), and `handle_ocr_results` (empty text, valid text, error).
   - Add focused unit tests for pure layout/state helpers in `card_view.rs` (`image_preview_size`) and `dialogs.rs`.

---

### Low

#### TEST-04: macOS quit smoke test runs only on debug binaries (`#[cfg(debug_assertions)]`)
1. **Area**: `.github/workflows/ci.yml`, `src/main.rs`
2. **Severity**: Low
3. **Evidence**:
   - `.github/workflows/ci.yml:85-97`:
     ```yaml
     - name: Build debug binary for macOS quit smoke test
       if: runner.os == 'macOS'
       run: cargo build --locked
     ...
       CIPHERCLIPBOARD_SMOKE_QUIT_MS=5000 ./target/debug/CipherClipboard > "$RUNNER_TEMP/smoke.log" 2>&1 &
     ```
   - `src/main.rs:284-292`:
     ```rust
     fn spawn_smoke_quit(tray_tx: &std::sync::mpsc::Sender<tray::TrayAction>, ctx: &egui::Context) {
         #[cfg(debug_assertions)]
         {
             let Some(delay_ms) = std::env::var("CIPHERCLIPBOARD_SMOKE_QUIT_MS")
     ```
4. **Gap**: While debug-gating prevents production release binaries from honoring an auto-quit environment variable, release builds differ significantly (`opt-level = 3`, `lto = "thin"`, `panic = "abort"`, `strip = true` in `Cargo.toml:158-163`), and Linux/Windows have no startup/quit smoke test.
5. **Risk**: Release-only LTO/stripping or AppKit/Win32 teardown regressions would not be caught before tagging a release.
6. **Recommendation**: Keep production release builds free of the env-var hook, and consider gating `spawn_smoke_quit` behind a dedicated Cargo feature (e.g., `smoke-test`) so CI can optionally smoke-test a release-profile build without shipping the hook in normal releases.

#### TEST-05: Miri and `cargo-nextest` are not configured; local coverage is not tracked in preflight
1. **Area**: CI & developer tooling (`.github/workflows/ci.yml`, `scripts/preflight.sh`)
2. **Severity**: Low
3. **Evidence**:
   - `grep -RInE 'nextest|miri' Cargo.toml .github/ src/` returned 0 matches (`Skipped: tool not configured`).
   - `.github/workflows/sonarcloud.yml:38` runs `cargo llvm-cov --all-targets --locked --lcov --output-path lcov.info`, so SonarCloud coverage is wired properly, but no minimum coverage gate is enforced in `ci.yml`.
4. **Gap**: Safe/pure code paths and non-FFI test helpers are not checked under Miri, and `cargo test` runs sequentially per binary (15.01s on Linux).
5. **Risk**: Subtle aliasing/UB issues in any future unsafe helper or slow test feedback loops as the suite grows.
6. **Recommendation**: Keep `cargo test --all-targets --locked` as the universal baseline, and optionally add a non-blocking Miri job for pure non-FFI modules if unsafe helpers outside OS FFI are ever introduced.

#### TEST-06: Three contiguous secret-shaped string literals in `src/secret.rs` tests
1. **Area**: `src/secret.rs` unit tests
2. **Severity**: Low
3. **Evidence**: `src/secret.rs:412-417` and `439-441`:
   ```rust
   assert!(is_likely_secret(
       "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc"
   ));
   assert!(is_likely_secret(
       "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
   ));
   ...
   assert!(is_likely_secret(
       "OPENAI_API_KEY=sk-1234567890abcdef1234567890"
   ));
   ```
   (Whereas lines 395–405 and 418–437 properly construct `ghp_`, `sk-proj-`, `AKIA`, `xoxb-`, `OPENSSH PRIVATE KEY`, and `postgres://` dynamically via `.join()` / `.concat()`.)
4. **Gap**: Contiguous JWT and `OPENAI_API_KEY=sk-...` literals deviate slightly from the project's dynamic-fixture convention.
5. **Risk**: False-positive alerts from automated secret scanners (GitHub Secret Scanning, gitleaks, SonarCloud).
6. **Recommendation**: Assemble those three test strings with `.concat()` / `.join()` to match lines 395–405.

---

## Quick Wins
1. **Dynamically construct the 3 remaining secret-shaped fixtures (`TEST-06`)** — 5-minute edit in `src/secret.rs:412-441`.
2. **Add `App::logic()` tests for `handle_hotkey_toggle`, `handle_window_close_request`, and `handle_ocr_results` (`TEST-03`)** — reuses existing `test_app_with_channels()` in `src/app/mod.rs`.
3. **Extract & test `handle_clipboard_text_read` and `handle_clipboard_image_read` (`TEST-01`)** — mirrors the existing `handle_clipboard_files_read` pattern in `src/monitor.rs:144-189`.

## Recommended Actions
1. **Short-Term (Next Sprint)**: Close `TEST-01` (unit tests for `monitor.rs` text/image/retry paths, `hotkey.rs`, and `platform/linux.rs` `Disconnected` shutdown) and `TEST-03` (`App::logic()` wake/close/OCR tests).
2. **Medium-Term**: Address `TEST-02` by adding `proptest` no-panic/roundtrip suites for untrusted parsers (`files`, `color`, `secret`, `transform`, `shell_history`, `media`).
3. **Ongoing Hygiene**: Address `TEST-06` (secret fixture consistency) and evaluate `TEST-04` (opt-in `smoke-test` feature for release-profile macOS quit verification).

---

## Coverage
- **1. Test Inventory**: Reviewed (225 `#[test]` across 28 files; 217 executed on Linux in `baseline_evidence.txt`; 0 `#[ignore]`; no `tests/`, `benches/`, `fuzz/`, or doc tests).
- **2. Determinism and Isolation**: Reviewed (`tempfile` used for DB/FS tests, `mock_keyring` in `src/crypto.rs:256-310` recovers from poisoned mutexes and isolates keyring state, no locale/QWERTY/path-separator assumptions found) — 1 Low finding (`TEST-06`).
- **3. Contract Coverage**:
  - Keyring fail-closed when encrypted DB exists: Verified (`src/crypto.rs:466`).
  - Local fallback visibility & permissions: Verified (`src/crypto.rs:422`, `src/platform/fs_security.rs:363,379`).
  - SQL parameterization / `LIKE` escaping / secret search exclusion: Verified (`src/db/tests.rs:437,747`).
  - `secure_delete` / WAL truncation on clear: Verified (`src/db/tests.rs:375,401,415`).
  - Concealed clipboard markers incoming/outgoing: Verified (`src/platform/mod.rs:1884,1903,1912,1998`).
  - URL allow-list & PNG dimension/alloc limits: Verified (`src/app/history_view.rs:714,726`, `src/media.rs:174,194`, `src/platform/mod.rs:2209,2238,2305`).
  - Thread shutdown on `Ok(Shutdown) | Err(Disconnected)`: Partially covered (`PasteWorker` tested in `src/platform/mod.rs:2005`; gaps in `monitor.rs`, `hotkey.rs`, `linux.rs` reported in `TEST-01`).
  - `AttachThreadInput` attach-before-detach & UIPI fail-closed: UIPI fail-closed verified (`src/platform/mod.rs:1988`); `AttachThreadInput` attach-before-detach verified in `src/platform/windows/mod.rs:258-267,336-345` (raw Win32 FFI without unit seam).
  - `App::logic()` background wake & macOS quit smoke test: Partially covered (`TEST-03`, `TEST-04`).
- **4. Property, Fuzz, and Miri**: Reviewed — 1 Medium (`TEST-02`), 1 Low (`TEST-05`); all absent tools explicitly reported as `Skipped: tool not configured`.
- **5. Coverage and Quality Gates**: Reviewed (`.github/workflows/ci.yml` runs 3-OS matrix without `continue-on-error`; `.github/workflows/sonarcloud.yml:38` produces `lcov.info` matching `sonar-project.properties:10`) — 1 Low (`TEST-04`).
- **6. Testability Architecture**: Reviewed (pure helpers gated with `#[cfg(any(target_os = "...", test))]` across `src/platform/mod.rs`, `fs_security.rs`, `media.rs`; DB accepts injectable temp paths; `clipboard_clear_is_due` accepts injectable `Instant`) — gaps in `monitor.rs` and UI submodules reported in `TEST-01` and `TEST-03`.
