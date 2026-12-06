# Feature Document: Remembering the Source Application of a Copied Item

> **Status:** Implemented (2026-12-06)
> **Date:** 2026-12-05
> **Related:** [SECURITY_LESSONS.md](SECURITY_LESSONS.md), [MULTIPLATFORM_LESSONS.md](MULTIPLATFORM_LESSONS.md), [FEATURE_IMAGE_TEXT_SEARCH.md](FEATURE_IMAGE_TEXT_SEARCH.md), [CONCURRENCY_AND_PERF_LESSONS.md](CONCURRENCY_AND_PERF_LESSONS.md)
>
> **Decisions locked in this design:**
> - Source detection is **best-effort**: macOS and Windows are reliable, X11 is heuristic, Wayland returns `NULL`.
> - Two columns are stored: `source_app` (display name) and `source_app_id` (stable identifier: bundle id / exe basename / WM_CLASS).
> - The source is captured **once per new capture**, in the monitor, and stored encrypted in the existing SQLCipher vault.
> - Recording is **opt-out** via settings (default ON) and never logged in release builds; a separate **display** toggle controls the on-card segment so clutter and privacy are independent.
> - When the same content is copied again from another app, the **latest source wins**.

> **Implementation note (2026-12-06):** Implemented as specified. `SourceApp` + `clipboard_source_app()` live in `src/platform/` (macOS `NSWorkspace.frontmostApplication`, Windows clipboard-owner → exe with foreground fallback and UWP title fallback, X11 active-window → `WM_CLASS`/`_NET_WM_PID` with selection-owner fallback, Wayland `None`). The monitor captures the source once per new capture via `capture_source_app()` and writes it in the insert transaction (`insert_*_source`); text/files/secret promotion keeps the latest source, image dedupe carries or replaces it. Cards append `• via <app>` inside the existing `render_badge_meta` line with the decluttering rules from §7; search matches `source_app`/`source_app_id` in SQL and in memory. Settings add `record_source_app` (synced to the monitor through `Database::apply_settings`) and `show_source_app`, plus a confirmed **Clear stored source apps** modal. One deviation: consecutive-duplicate copies (same content as the newest entry) are still ignored entirely, so their source is not updated until the item is re-promoted.

---

## 1. Problem Statement

Today a history entry records *what* was copied (content, kind, label, notes, derived image text) but not *where it came from*. Users routinely ask “where did I copy this from?” — e.g. a token copied from a browser, a snippet from Slack, a file from Finder. The app already knows the paste **target** for restore-focus purposes (`PREVIOUS_APP_PID` on macOS), but nothing per item about the **source**.

## 2. Goal and User Experience

- Each history card can show the source inline in the **existing** metadata line, e.g. `… • 2 min ago • via Slack`. No new row, panel, or icon is added, so vertical space per card does not grow.
- Search matches the source app name (`slack` finds everything copied from Slack).
- Settings gets two independent toggles: **Record source application** (capture/privacy, default ON) and **Show source app on cards** (display/clutter, default ON). Recording and displaying are decoupled.
- A **Clear stored source apps** action removes existing values.
- Self-copies (copied from CipherClipboard itself) are **not** shown by default (hidden as noise); the raw value is still stored as `via CipherClipboard` so it stays searchable.
- Manual entries (secrets created in the app, workbench output, shell-history import) have `source_app = NULL` and show nothing.

### Explicit non-goals for v1

- No window titles, no full executable paths, no per-window granularity.
- No icon/logo lookup for the source app.
- No retroactive attribution of existing rows (they stay `NULL`).
- No Wayland support.
- No automatic deletion of old source metadata beyond normal row deletion/pruning.

## 3. Platform Source Detection

All OS-specific code stays confined to `src/platform/` per `MULTIPLATFORM_LESSONS.md`: `platform/mod.rs` and `platform/linux.rs` remain 100% safe Rust; `unsafe` FFI stays in `platform/macos.rs` and `platform/windows/`.

### 3.1 Shared API

```rust
// src/platform/mod.rs
pub(crate) struct SourceApp {
    /// Human-readable name, e.g. "Slack", "Firefox", "mstsc.exe".
    pub name: String,
    /// Stable identifier, e.g. bundle id "com.tinyspeck.slackmacgap",
    /// exe basename "mstsc.exe", or X11 WM_CLASS "slack".
    pub id: String,
}

/// Best-effort detection of the application that owns the current clipboard
/// content (or that was frontmost when the change was observed).
/// Returns `None` when the OS cannot tell (e.g. Wayland).
pub(crate) fn clipboard_source_app() -> Option<SourceApp>;
```

### 3.2 macOS

- Use `NSWorkspace::sharedWorkspace().frontmostApplication()` — already used in `capture_frontmost()` / `is_target_foreground()` in `src/platform/macos.rs`.
- Extract `bundleIdentifier()`, `localizedName()`, `processIdentifier()`.
- macOS exposes **no clipboard-owner API** on `NSPasteboard`, so the frontmost app at detection time is the only portable proxy.
- Capture inside the monitor poll, before the app shows its window, so “frontmost” is still the source app. If the frontmost PID equals our own PID, record CipherClipboard’s own bundle id.
- Wrap ObjC calls in `autoreleasepool`, guard with `is_main_thread()` where required — same rules as the existing focus code.

### 3.3 Windows

- Primary: the existing `clipboard_owner_exe_name()` in `src/platform/windows/clipboard.rs` already does `GetClipboardOwner` → `GetWindowThreadProcessId` → `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` → `QueryFullProcessImageNameW` → basename. Extend it to also return the PID and use `extract_exe_basename` for the id.
- Fallback when the owner is `NULL` or the query fails: `GetForegroundWindow` → PID → exe basename (pattern already used in `src/platform/windows/mod.rs`).
- UWP/hosted apps may report `ApplicationFrameHost.exe`; in that case fall back to `GetWindowTextW` of the foreground window for the display name, keeping the exe as id.
- Elevated processes: `PROCESS_QUERY_LIMITED_INFORMATION` still works; if it fails, return `None` rather than erroring.

### 3.4 Linux X11

- Two heuristics, in order:
  1. **Active window** (preferred): `_NET_ACTIVE_WINDOW` on the root window → `_NET_WM_PID` → read `/proc/<pid>/comm` for the name and the window’s `WM_CLASS` for the id. `active_window_and_pid()` in `src/platform/linux.rs` already implements the window+pid part.
  2. **Selection owner** (fallback): `XGetSelectionOwner(CLIPBOARD)` (already used in `is_clipboard_concealed`) → `_NET_WM_PID` / `WM_CLASS` of that window.
- Known limitation: clipboard managers (CopyQ, Klipper, GPaste) often own the selection, so strategy 1 is preferred; the spec accepts occasional `CopyQ` attribution when the user copies from within the manager.
- All X11 code stays in `platform/linux.rs`, safe Rust via `x11rb`, using the existing thread-local `X11Session`.

### 3.5 Wayland

- Return `None`. `wl_data_device` and `wlr-data-control` do not expose the source application portably. Document this in the UI ("source app not available on Wayland").

## 4. Data Model and Migration

Add to `clipboard_history` (same graceful-migration pattern as `ocr_text` etc., filtering duplicate-column errors):

```sql
ALTER TABLE clipboard_history ADD COLUMN source_app TEXT;
ALTER TABLE clipboard_history ADD COLUMN source_app_id TEXT;
```

- Both nullable; `NULL` for pre-existing rows, manual entries, and unsupported platforms.
- Add `source_app: Option<String>` and `source_app_id: Option<String>` to `ClipboardItem`, `RawRecentRow`, all `SELECT` lists (`fetch_raw_recent_rows`, `get_since_id`, `get_item`, `get_recent` filter), and `classify_raw_rows`. Add `Default`-based updates at every struct literal site (same approach as the image-index phase).
- Add an index only if a dedicated filter is added later; for v1, plain search does not need one (`idx_clipboard_history_kind_id` covers the usual scan).
- Derived-byte accounting and prune logic treat these columns as ordinary encrypted metadata; `secure_delete = ON` covers deletion.

## 5. Capture Pipeline

Capture in `src/monitor.rs`, once per **new** capture, after the change/dedupe checks pass and before/with the DB insert:

- `poll_clipboard_text`, `poll_clipboard_files`, `poll_clipboard_image` each call `crate::platform::clipboard_source_app()` only when the content actually changed (i.e. right before `insert_*`). This bounds the cost to one OS query per captured item, never per poll.
- Preferred plumbing: add `insert_with_excel_source`, `insert_files_source`, `insert_image_source`, `insert_secret_source` (or an extra `Option<SourceApp>` parameter) so the source is written **in the same transaction** as the row. Keep the existing signatures as thin wrappers passing `None` to limit churn in tests and workbench/manual paths.
- Timing caveat (documented): on macOS/X11 the "frontmost at detection time" can differ from the app that actually set the clipboard if the user switched apps between copy and poll. Windows owner-based detection is immune to this. v1 accepts the macOS/X11 race; a future improvement could sample the frontmost app continuously and attribute the last sample before the change.

## 6. Dedupe, Promotion, and Lifecycle

- Text dedupe (`insert_with_excel`) promotes an identical older row: **update** `source_app`/`source_app_id` to the latest capture ("latest source wins").
- Image dedupe (`existing_image_metadata`) already carries label/notes/index columns: also carry `source_app`/`source_app_id`, again overwritten with the latest values.
- Row deletion, prune, `Database::clear()`, and backups follow existing behavior automatically (columns live in the same encrypted table).
- **Clear stored source apps** (settings, confirmation required): `UPDATE clipboard_history SET source_app = NULL, source_app_id = NULL;` — does not delete items.

## 7. UI (with explicit decluttering rules)

The card already renders one compact metadata line (`render_badge_meta` in `src/app/card_view.rs`: an optional meta label plus `• <relative time>`, 10 pt, secondary color, truncated with ellipsis). The source app is **appended to that same line** as `• via {name}` — it never adds a row, a chip background, or an icon.

Decluttering rules:

1. **Merge, don’t stack.** `via Slack` goes into the existing `render_badge_meta` line after the relative time. Full name + stable id go in the hover tooltip (`on_hover_text`), not on the card.
2. **Respect Minimal mode.** `ItemRenderState.is_minimal` already suppresses badges in Minimal UI; the source segment is hidden there too (or shown only when the card is selected/hovered — pick one at implementation time, default: hidden in Minimal).
3. **Deduplicate runs.** When several consecutive cards share the same source, render `via X` only on the first card of the run; following cards keep just the timestamp. This keeps a long Slack session from repeating the chip on every line.
4. **Short, plain, truncated.** Display name capped (e.g. 24 chars, ellipsis via `Label::truncate()`), text-only, secondary color — no per-app colors or icons in v1.
5. **Hide self-copies.** Cards whose `source_app_id` is CipherClipboard’s own bundle id render no `via` segment (still searchable).
6. **Separate toggles.** `record_source_app` controls capture/storage (privacy); `show_source_app` controls the on-card segment (clutter). Turning display off does not delete stored values.
7. **Search is the primary surface.** Filtering by source (`slack` in the search box, optional `source:` chip in v1.5) is the main way to use the feature; the card segment is only a hint and can be switched off entirely.

- **Search**: extend `item_matches_search_query` (`src/app/mod.rs`) and the SQL `LIKE` filter (`src/db/mod.rs`) so a query matches `source_app`/`source_app_id` in addition to content/label/notes. Secrets remain excluded from raw-content matching; source app metadata is searchable like a label (it is not secret content).
- **Settings**: Vault & Security (privacy-relevant) gets:
  - `Record source application` (`record_source_app`, default `true`) — when off, new captures store `NULL`; existing values are kept until cleared.
  - `Show source app on cards` (`show_source_app`, default `true`) — display-only.
  - `Clear stored source apps` button with a confirmation modal mirroring `Clear image index`.

## 8. Privacy and Security Invariants

Per `SECURITY_LESSONS.md`:

- The source app name/id is **personal metadata** (it can reveal which bank, messenger, or medical app you use). It lives only inside SQLCipher, is included in encrypted backups, and is removed with the row (`secure_delete = ON`).
- **Never log** `source_app`/`source_app_id` in release builds; `Debug` for `ClipboardItem` may include the fields (they are not secret content), but log lines must not.
- No network calls, no icon downloads, no third-party lookups.
- The capture path must not block or fail clipboard monitoring: any platform error yields `None` and the capture proceeds without source.
- Opt-out toggle + explicit clear action give the user control.

## 9. Testing Plan

- DB: migration adds both columns; `insert_*_source` round-trip; `get_item`/`get_recent`/`get_since_id` return the fields; text dedupe promotion updates source to latest; image dedupe carries source; `clear_source_apps()` nulls both columns without touching content; search matches `source_app` and excludes secrets from content matching.
- Seam: make the monitor’s source detection injectable (e.g. `fn detect_source() -> Option<SourceApp>` wrapper) so monitor-level tests can assert "NULL source still captures" and "source written on capture" without OS calls.
- Platform: per-OS manual/CI checks — macOS returns bundle id of a known frontmost app; Windows returns owner exe for a Win32 app and falls back to foreground; X11 returns active window WM_CLASS; Wayland unit test asserts `None`. No `unsafe` outside `platform/macos.rs` / `platform/windows/`.
- Verification commands stay: `cargo fmt -- --check`, `cargo clippy --all-targets --all-features --locked -- -D warnings`, `cargo test --all-targets --locked` on Linux/macOS/Windows CI.

## 10. Implementation Phases

1. **Platform API + schema**: `SourceApp`, `clipboard_source_app()` per OS (Wayland stub `None`), migrations, `ClipboardItem`/`RawRecentRow`/selects, insert-with-source wrappers. Tests at DB layer.
2. **Monitor capture**: call detection once per new capture in the three `poll_clipboard_*` paths; wire into inserts transactionally; ensure `None` on any error.
3. **UI + search**: card chip, search matching in memory + SQL, docs (README bullet, QUICK_START).
4. **Settings/privacy polish**: toggle, clear-with-confirmation, SECURITY_LESSONS note, CHANGELOG.

## 11. Alternatives Considered

| Option | Why not (for v1) |
| :--- | :--- |
| Window title instead of app name | More identifying, more privacy-sensitive, unstable, needs extra FFI. |
| Full executable path as id | Longer, leaks install paths; basename/bundle id/WM_CLASS is enough. |
| OS clipboard-history APIs | Not portable, may expose other apps’ data, needs extra permissions. |
| Accessibility APIs to track the copying app | Heavy, requires Accessibility permission, overkill. |
| Continuous frontmost sampling to fix the macOS/X11 race | More moving parts; defer to v1.5 if users report misattribution. |
| Store only `source_app_id`, derive the name in UI | No name source available offline; store both. |
| Per-item "forget source" action | The global clear + toggle is enough for metadata; per-item control can be added later. |

## 12. Decisions and Remaining Questions

**Decided:**

1. Best-effort semantics with `NULL` where the OS cannot tell; never block capture on detection failure.
2. Two columns (`source_app`, `source_app_id`), latest source wins on dedupe promotion.
3. Default ON with an opt-out capture toggle; Wayland unsupported.
4. The on-card segment is merged into the existing metadata line, hidden in Minimal mode, deduplicated across consecutive same-source cards, and hidden for self-copies; a separate `show_source_app` toggle controls it.

**Remaining questions:**

1. ~~Self-copies~~ → decided: stored as `via CipherClipboard`, hidden on cards by default.
2. Should the chip appear for `Secret` items? (Proposal: yes; the kind already hides content.)
3. Should disabling the capture toggle also clear already-stored values, or only stop new capture? (Proposal: only stop new capture; separate clear button.)
4. Should `source:` be a first-class filter chip in v1 or wait for v1.5? (Proposal: plain search in v1.)

---

## 13. File Touch Map (expected)

| File | Change |
| :--- | :--- |
| `src/platform/mod.rs` | `SourceApp` struct, `clipboard_source_app()` dispatcher, OS-agnostic re-exports. |
| `src/platform/macos.rs` | Frontmost-app → bundle id/name/pid via `NSWorkspace` (existing pattern). |
| `src/platform/windows/clipboard.rs` / `mod.rs` | Extend `clipboard_owner_exe_name()` to a `SourceApp`; foreground-window fallback. |
| `src/platform/linux.rs` | Active-window/selection-owner → `WM_CLASS`/`_NET_WM_PID`/`/proc/<pid>/comm` (safe Rust, existing `X11Session`). Wayland: `None`. |
| `src/monitor.rs` | Capture source once per new capture in `poll_clipboard_text/files/image`; pass into inserts. |
| `src/db/mod.rs` (+ `src/db/tests.rs`) | Migrations, `RawRecentRow`/`ClipboardItem` fields, selects, `classify_raw_rows`, `insert_*_source` wrappers, dedupe carry/update, `clear_source_apps()`, search `LIKE`, tests. |
| `src/app/mod.rs` | `item_matches_search_query` matches source app. |
| `src/app/card_view.rs` | `via …` chip on cards. |
| `src/app/settings_view.rs` + `src/app/dialogs.rs` | Toggle, clear-source confirmation modal. |
| `src/settings.rs` | `record_source_app` and `show_source_app` (both default `true`) with serde defaults + `Default` impl. |
| `README.md`, `docs/QUICK_START.md`, `docs/SECURITY_LESSONS.md`, `CHANGELOG.md` | User-facing and privacy documentation. |
