# Changelog

All notable user-facing changes to **CipherClipboard** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Source application tracking:** Each new capture best-effort records the app that owned the clipboard (macOS frontmost app, Windows clipboard owner with foreground fallback, X11 active window/selection owner; `NULL` on Wayland). Cards show a subtle `via <app>` segment merged into the existing metadata line (hidden in Minimal mode, deduplicated across consecutive same-source cards, hidden for self-copies), the value is searchable, and it is stored encrypted in the vault. Settings → Vault & Security adds **Record source application**, **Show source app on cards**, and a confirmed **Clear stored source apps**.
- **Searchable image text and QR index:** A silent `clipboard-image-indexer` worker extracts OCR text (macOS and Windows) and QR payloads from clipboard images in the background, stores them encrypted in the vault, and lets History search match content inside screenshots. The newest 2,000 images are indexed by default, with a 4 KiB per-row cap and a 32 MiB vault budget. Image cards show a searchable-text badge (with a possible-secret warning) and offer **Re-index image** / **Forget extracted text**; settings expose QR/OCR/index-all toggles and a confirmed **Clear image index**.
- **QR code scanning for image cards:** Decode QR payloads on demand from an image card's `⋯` menu or the **Scan QR** button. Detected `http`/`https` links expose explicit **Open** and **Copy** actions (nothing opens automatically), scanning runs on a bounded background worker, and decoding reuses the guarded PNG path so decompression limits still apply. Decoded payloads are persisted in the encrypted vault so cards can reuse them and search can match them.

### Changed
- **JSON card rendering:** The **Prettify** action now parses and pretty-prints JSON only when clicked, reusing cached language metadata instead of doing the work on every frame.
- **Local preflight:** `scripts/preflight.sh` now matches CI with `--locked` and `--all-targets` for both Clippy and tests.
- **Dependencies:** Upgraded `rfd` to `0.18` (fixing macOS/Windows save-dialog extension sync and dropping 14 Linux async/random transitive crates) and updated compatible lockfile dependencies (`jiff 1.1`, `webbrowser 1.2.8`).

### Fixed
- **Masked secrets and custom scripts:** A script's `applies_to(text)` probe is no longer evaluated against a secret's plaintext until the entry is revealed.
- **Clipboard monitor memory hygiene:** The monitor's last-copied text buffer is now zeroized when replaced or dropped.
- **Shortcut clearing and storage compaction:** Clearing a hotkey now warns when the change cannot be persisted, and reducing the storage limit reports a distinct warning when database compaction fails after pruning.
- **Schema migration:** The legacy pin-column migration now checks for the old column and propagates unexpected rename failures instead of discarding them.
- **Platform hardening:** Added the missing macOS `NSError` safety rationale and switched Win32 clipboard file-count conversions to checked `usize` conversions.




## [0.7.0] - 2026-12-06

### Added
- **Source application tracking:** Each new capture best-effort records the app that owned the clipboard (macOS frontmost app, Windows clipboard owner with foreground fallback, X11 active window/selection owner; `NULL` on Wayland). Cards show a subtle `via <app>` segment merged into the existing metadata line (hidden in Minimal mode, deduplicated across consecutive same-source cards, hidden for self-copies), the value is searchable, and it is stored encrypted in the vault. Settings → Vault & Security adds **Record source application**, **Show source app on cards**, and a confirmed **Clear stored source apps**.
- **Searchable image text and QR index:** A silent `clipboard-image-indexer` worker extracts OCR text (macOS and Windows) and QR payloads from clipboard images in the background, stores them encrypted in the vault, and lets History search match content inside screenshots. The newest 2,000 images are indexed by default, with a 4 KiB per-row cap and a 32 MiB vault budget. Image cards show a searchable-text badge (with a possible-secret warning) and offer **Re-index image** / **Forget extracted text**; settings expose QR/OCR/index-all toggles and a confirmed **Clear image index**.
- **QR code scanning for image cards:** Decode QR payloads on demand from an image card's `⋯` menu or the **Scan QR** button. Detected `http`/`https` links expose explicit **Open** and **Copy** actions (nothing opens automatically), scanning runs on a bounded background worker, and decoding reuses the guarded PNG path so decompression limits still apply. Decoded payloads are persisted in the encrypted vault so cards can reuse them and search can match them.

### Changed
- **JSON card rendering:** The **Prettify** action now parses and pretty-prints JSON only when clicked, reusing cached language metadata instead of doing the work on every frame.
- **Local preflight:** `scripts/preflight.sh` now matches CI with `--locked` and `--all-targets` for both Clippy and tests.
- **Dependencies:** Upgraded `rfd` to `0.18` (fixing macOS/Windows save-dialog extension sync and dropping 14 Linux async/random transitive crates) and updated compatible lockfile dependencies (`jiff 1.1`, `webbrowser 1.2.8`).

### Fixed
- **Masked secrets and custom scripts:** A script's `applies_to(text)` probe is no longer evaluated against a secret's plaintext until the entry is revealed.
- **Clipboard monitor memory hygiene:** The monitor's last-copied text buffer is now zeroized when replaced or dropped.
- **Shortcut clearing and storage compaction:** Clearing a hotkey now warns when the change cannot be persisted, and reducing the storage limit reports a distinct warning when database compaction fails after pruning.
- **Schema migration:** The legacy pin-column migration now checks for the old column and propagates unexpected rename failures instead of discarding them.
- **Platform hardening:** Added the missing macOS `NSError` safety rationale and switched Win32 clipboard file-count conversions to checked `usize` conversions.
- **SonarQube cognitive complexity fixes:** Reduced cognitive complexity in `activate_existing_instance` (windows/mod.rs), `copy_generated_password` (mod.rs), and `render_workbench_undo_redo_controls`/`render_workbench_header` (workbench_view.rs) to meet S3776 thresholds.

## [0.6.2] - 2026-12-04

### Added
- **Beginner starter cards:** First-run empty vaults now include pinned Quick Start, Keyboard Shortcuts, and Rhai script-generation prompt cards. Users can delete cards when they no longer need them.
- **Windows Remote Desktop (RDP) clipboard capture exemption:** Added **"Allow Remote Desktop clipboard capture"** (enabled by default) under **Settings → Privacy & Secret Protection** on Windows so copies from Remote Desktop / VDI clients (`mstsc.exe`, `msrdc.exe`, `windowsapp.exe`, Citrix, VMware Horizon, Remote Desktop Manager, mRemoteNG, Royal TS, RustDesk, AnyDesk, TeamViewer, Parsec) are captured even when the client attaches Windows exclusion markers, while password managers remain ignored.
- **Metadata-only clipboard diagnostics:** Added privacy-safe diagnostic entries to `cipherclipboard.log` (sequence numbers, owner executable basename, format availability flags, and Win32 error codes — never clipboard contents or secrets) to aid troubleshooting.

### Changed
- **Transform Workbench:** When **"Show all transforms"** is enabled, non-matching transforms now render with muted text and a second-line hover tooltip (*"Not auto-detected for this text — click to try anyway."*) instead of a `(force)` label suffix.
- **UI & search performance:** Eliminated a per-frame full-history SQLCipher scan in the History view, moved search filtering to zero-DB in-memory matching (preserving Secret/Files privacy rules), added O(1) incremental DB refreshes on new copies, added a zero-allocation byte fast-path for embedded color extraction, lowered the initial visible card batch from 150 to 50, switched static toast and copy-pulse repaints to timed `request_repaint_after`, cached per-card code language/line counts, bounded masked secret scans, and removed per-frame buffer cloning and line/character rescans in the Transform Workbench.

### Fixed
- **Transform Workbench image scripts:** Loaded image entries now list and run applicable `Image Scripts (Rhai)` (such as the bundled *Black & White* demo) directly from the Transform Workbench catalog.
- **Windows Remote Desktop (RDP) bidirectional copy/paste:**
  - Native Win32 text, image, file (`CF_HDROP`), clear, and concealed-marker clipboard operations now bind the application's real main window `HWND` so RDP delayed-rendering (`WM_RENDERFORMAT`) and clipboard redirection work reliably in both directions.
  - Added bounded retry loops for delayed-rendered remote clipboard transfers and brief clipboard lock contention, plus a Windows-scoped self-write settle window.
- **Windows clipboard image transparency:** Native clipboard image writes now publish both `"PNG"` and `CF_DIBV5` formats, preserving alpha transparency across apps and RDP sessions.

## [0.6.0] - 2026-12-03

### Added
- **Transform Workbench:** Interactive multi-step transformation view supporting chained text/image transforms, undo/redo history, secret masking parity, and OCR text ingestion.

### Changed
- **Performance & architecture:** Cached filtered history indices, bounded background OCR worker concurrency, added database deduplication indexes, trimmed unused crate dependencies, and split monolithic UI/platform/transform modules for maintainability.

### Fixed
- **Security & stability:** Hardened Windows/macOS FFI handle lifetimes, backup export validation, card rendering, and secret buffer zeroization in the Transform Workbench; surfaced Paste Next and hotkey registration notices in the UI.

## [0.5.0] - 2026-12-02

### Added
- **Excel / Table transformations & Sequential Form Mode:** Native Excel clipboard detection on macOS & Windows, table transforms (*Transpose*, *Trim & Clean Cells*, *Deduplicate Rows*, *List → Excel Column/Row*, *Markdown Table → Excel*, *Join Lines with Semicolon*), and **Form Mode** to queue individual cells for sequential **Paste Next**.
- **File Clipboard History (macOS & Windows):** Encrypted capture and copy-only replay of copied file and folder references from Finder and Windows File Explorer (`CF_HDROP`).
- **Outbound native drag-and-drop (macOS & Windows):** Drag text, images, and file references directly out of CipherClipboard cards into other apps.

### Fixed
- Preserved internal empty cells in single-column Excel selections, tightened Excel list detection, guarded unclosed TSV quotes, fixed NBSP cleanup counts, and improved decoded filename search and compact Minimal mode cards.

[Unreleased]: https://github.com/BrunoO/clipboard/compare/v0.6.3...HEAD
[0.6.3]: https://github.com/BrunoO/clipboard/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/BrunoO/clipboard/compare/v0.6.0...v0.6.2
[0.6.0]: https://github.com/BrunoO/clipboard/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/BrunoO/clipboard/compare/v0.3.2...v0.5.0
