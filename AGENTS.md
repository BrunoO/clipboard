# Agent Instructions

## Security & Platform Hardening

Before modifying crypto, database, clipboard monitoring, FFI (`src/platform/`), packaging, or CI workflows, read [`docs/SECURITY_LESSONS.md`](docs/SECURITY_LESSONS.md) and preserve all invariants documented there:

- Keep `unsafe_code = "deny"` crate-wide; confine all FFI `unsafe` code strictly to `src/platform/macos.rs` and `src/platform/windows/` (with safe submodules like `windows/ocr.rs` explicitly opting back into `#![deny(unsafe_code)]`).
- Never log clipboard contents or secrets in release builds; wrap in-memory secrets in `zeroize::Zeroizing`.
- Validate URLs (`http`/`https` with host) before `webbrowser::open` and bound PNG dimensions/allocations before decoding.
- On macOS, guard `NSApplication` calls with `is_main_thread()`, wrap ObjC calls in `autoreleasepool`, filter `[ns_app windows]` with `canBecomeMainWindow`, and never mutate windows re-entrantly inside `NSNotificationCenter` callbacks.
- Pin all GitHub Actions to full commit SHAs with least-privilege job-level `permissions:`.

## Multiplatform Organization

Before adding OS-specific behavior, FFI bindings, or cross-platform UI/dependency upgrades, read [`docs/MULTIPLATFORM_LESSONS.md`](docs/MULTIPLATFORM_LESSONS.md) and preserve all invariants documented there:

- **Confine platform `#[cfg(target_os = ...)]` / `#[cfg(unix)]` attributes to `src/platform/` (`mod.rs`, `fs_security.rs`, `linux.rs`, `macos.rs`, `windows/`).** Do not scatter OS-conditional `#[cfg]` blocks across application, UI, settings, hotkey, theme, or crypto modules; instead, expose OS-agnostic capability helpers, constants, or no-op fallback types from `src/platform/`.
- Keep `src/platform/mod.rs`, `src/platform/fs_security.rs`, and `src/platform/linux.rs` 100% safe Rust; expose single-OS APIs via `platform::windows::*` / `platform::macos::*` and use OS-agnostic names for cross-platform capabilities.
- Standardize on `#[cfg(target_os = "windows")]` (use `#[cfg(unix)]` only for POSIX APIs), collapse repetitive theme `#[cfg]` blocks via `platform_select`, and keep unit tests host/layout-agnostic.

## Concurrency & Performance

Before modifying threads, channels, locks, database access, platform polling, or the `eframe` event loop, read [`docs/CONCURRENCY_AND_PERF_LESSONS.md`](docs/CONCURRENCY_AND_PERF_LESSONS.md) and preserve all invariants documented there:

- Always handle channel `Disconnected` on background loops, name all threads via `thread::Builder::name`, and join owned threads on shutdown.
- Keep `Mutex` critical sections free of CPU-bound work; wrap multi-statement SQLite writes in a single transaction; never split coupled cross-thread state across separate atomics.
- Prefer event-driven blocking (`crossbeam_channel::select!`, blocking `recv()` when idle, `sync_channel(1)` for coalesced wakeups) and OS change counters (`clipboard_change_token`, thread-local `X11Session`) over busy polling.
- In `eframe` 0.36+, keep hidden-window/background wake handlers (hotkey, tray, reopen, monitor, auto-clear, `CancelClose`) in `App::logic()`, keep keyboard/pointer input in `App::ui()`, and avoid unconditional hidden-window repaint timers.

## egui UI Quality & Responsiveness

When adding or changing egui UI, build layouts to remain robust across window sizes, locales, zoom levels, and macOS/Windows rendering:

- **Lay out from available space.** Use the current `ui.available_width()` / `available_size()` for local decisions rather than assuming the viewport or a default window size. Reserve space for fixed controls first; let flexible content shrink, truncate, wrap, or move to another row.
- **Make responsive behavior explicit.** Use named, component-specific breakpoints. Avoid thresholds based only on typical English text or default button counts; locale, font, zoom, and visible actions all affect required space.
- **Require breakpoint-edge and zoom coverage whenever a responsive threshold changes.** For every breakpoint added or changed, add UI tests just below, exactly at, and just above it, and cover the supported UI zoom minimum, default, and maximum. Include affected locales and themes when they can change geometry. Assert containment, non-overlap, and expected compact/wrapped states.
- **Keep interaction states geometrically stable.** Hovering, selecting, focusing, or opening a menu should not unexpectedly resize cards or shift neighboring content. For floating controls, constrain and clip child UIs to their intended rectangles.
- **Specify overlay behavior.** Set egui `Order` deliberately and disable movement for fixed backdrops/modals. Test pointer interactions (including press-and-drag), not only static layer placement.
- **Use shared visual tokens.** Prefer semantic colors, text styles, spacing, and rounding from `src/theme.rs`; preserve readable contrast in light and dark modes. Icon-only controls must retain clear tooltips or labels.
- **Keep UI code platform-agnostic.** Put OS-specific font and capability logic behind `src/platform/` helpers. Localize user-facing strings and test longer translations, not only English.
- **Verify native rendering on macOS and Windows.** UI unit tests do not validate native font rasterization, DPI scaling, or platform chrome. For visual or font changes, resize the app around relevant breakpoints and inspect both themes on macOS and Windows; include common Windows scaling settings (100%, 125%, 150%) where applicable. Keep cross-platform CI checks as well.

## Dependency Hygiene

Before adding a new crate to `Cargo.toml` (or replacing an existing one with in-tree code), weigh compile time, binary size, and maintenance risk explicitly:

- **Reuse what is already in `Cargo.lock` first.** Check `cargo tree` before adding a crate — a transitive dependency (e.g., `getrandom`, `image`, `url`, `crossbeam-channel`) may already solve the problem at zero marginal cost.
- **Prefer in-tree code** when the requirement is self-contained, has no OS/spec edge cases, and fits cleanly in ~50 lines of safe Rust (e.g., hex encoding, small text transforms, unbiased sampling over `getrandom`), **or** when a crate pulls heavy assets/grammars for a tiny subset (e.g., megabytes of bundled fonts or syntax packdumps).
- **Prefer a vetted crate (do not roll your own)** for cryptography, memory zeroization (`zeroize`), RFC-complex/security-sensitive parsers (`url`, `serde_json`, PNG decoding), and OS-quirk-heavy APIs (Keychain/Credential Manager, Windows Known Folders via `dirs`, global hotkeys, clipboard).
- **Inspect the true cost before adding:**
  1. Run `cargo tree` to check **unique transitive crates** and **duplicate major versions** (e.g., avoid introducing a second `objc2`, `rand`, or `windows-sys` major version).
  2. Check for **embedded binary assets** (fonts, tzdb, regex/syntax dumps) and large C/Rust codegen (`naga`, `rhai`, `syntect`).
  3. Default to `default-features = false` and opt in only to the features actually used.
  4. Gate platform-only dependencies (including `build-dependencies`) under `[target.'cfg(target_os = "...")'.*]`.
  5. Verify license and source compliance against `deny.toml`.
- **Justify new dependencies in the PR/commit description:** state *why* in-tree code isn't appropriate, the unique crate count added, and any binary-size impact.

## Beginner Starter Cards

The app seeds pinned reference cards from `docs/QUICK_START.md`, `docs/KEYBOARD_SHORTCUTS.md`, and `docs/RHAI_SCRIPT_PROMPT.md` when appropriate. When adding or changing a significant user-facing feature or keyboard shortcut:

- Review these starter cards and update the relevant document so the in-app reference stays accurate. Significant everyday features belong in the Quick Start; shortcut changes belong in the Keyboard Shortcuts card; Rhai API or sandbox changes may require updating the Rhai prompt.
- Keep any related README feature descriptions in sync.
- If adding or removing a starter card, update `initialize_starter_items` in `src/app/mod.rs`, the persisted one-time initialization state, and the seeding/settings tests. Preserve the rule that users can delete a starter card without it reappearing.

## Internationalization (i18n)

User-facing UI strings live in `locales/en.json` and every active locale catalog (`locales/fr.json`, etc.), deserialized into strongly-typed structs in `src/i18n.rs`:

- Whenever adding or modifying user-facing UI labels, add the matching keys to `locales/en.json`, all other `locales/*.json` files, and `src/i18n.rs` together (unit tests enforce 100% key and `{0}`/`{1}` placeholder parity and verify that quick-filter tabs fit on a single row in every locale).
- Never translate persisted/machine identifiers (`SQLite` `kind`, `TextTransform::id()`, `settings.json` keys, code language names/extensions) or embedded `CHANGELOG.md` release notes.
- Keep starter cards in `docs/locales/<lang>/` in sync with significant changes to `docs/QUICK_START.md` and `docs/KEYBOARD_SHORTCUTS.md`.

## Verification

Before committing or opening a PR, run:

```bash
cargo fmt -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

Remember that `CI` runs `clippy -D warnings` on Linux, macOS, and Windows — avoid `items_after_statements`, `borrow_as_ptr`, unchecked integer casts, and manual nul-terminated byte strings in `#[cfg(target_os = "...")]` blocks.
