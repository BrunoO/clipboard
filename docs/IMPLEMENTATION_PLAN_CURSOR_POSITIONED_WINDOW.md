# Implementation Plan: Cursor-Positioned Window (Quick Win #3, Competitive Scan 2027-01-01)

> **Status:** Implemented January 2027 (PR 1–4); user-facing entry in [CHANGELOG.md](../CHANGELOG.md) under `[Unreleased]`.

> **Objective:** When the history window is summoned via the global hotkey (or any hidden→visible transition), open it **at the cursor position, on the monitor under the cursor**, instead of at the last remembered position. The window appears just below/right of the pointer, fully on-screen, so the user's eyes and hands never leave their current work. This closes the ergonomics gap with yabbistir ("under the caret, never on top"), Tameo, Whisk (panel at pointer), and ClipFlow (cursor-following popup) — a big perceived-speed win for a hotkey-driven app at near-zero runtime cost.

**Source:** [`docs/reviews/2027-01-01/COMPETITIVE_SCAN_CLIPBOARD_MANAGERS.md`](reviews/2027-01-01/COMPETITIVE_SCAN_CLIPBOARD_MANAGERS.md), Quick Win #3.

---

## 1. Scope

### In scope
- Positioning on every hidden→visible transition of the main window (hotkey toggle, tray/menu-bar summon, reopen-on-focus path — all funnel through `App::show_window` in `src/app/mod.rs`).
- Multi-monitor: the window opens on the display that contains the cursor.
- A user setting to opt out (fall back to current "remembered position" behavior).
- macOS and Windows. Linux keeps current behavior (facade no-op), consistent with the platform testing status in the README.

### Non-goals
- **Caret-accurate placement** via the Accessibility API (`AXUIElement` caret rect of the frontmost app). Cursor-position placement captures ~90% of the benefit; caret-rect querying is a possible Phase 2 refinement (see §9).
- Always-on-top / popup / panel modes, animations, or a menu-bar strip (separate features; see competitive scan quick wins #2).
- Linux support.
- Remembering per-monitor positions (existing behavior already remembers one position; unchanged).

---

## 2. UX Behavior Specification

| Situation | Behavior |
|---|---|
| Setting **on**, window hidden, hotkey pressed | Window moves so its top-left corner sits at `cursor + offset` (default **+12 pt x, +20 pt y**), on the monitor containing the cursor, clamped to that monitor's visible (work) area so it never covers the menu bar/Dock/taskbar or falls off-screen. |
| Window would not fit on the monitor (resized larger than the screen) | Centered on that monitor instead of offset-placed. |
| Setting **off** | Current behavior: window appears at its last position (no change). |
| Window already visible when hotkey pressed | Unchanged — toggle hides it; no repositioning. |
| FFI failure (cursor/monitor query fails) | Fail-safe: fall back to current behavior; never leave the window off-screen or unshown. |
| First launch starting hidden | First summon positions at cursor (same code path). |
| Reopen-on-focus path (Taskbar/Alt+Tab restore, `should_reopen_on_focus`) | Same positioning as hotkey summon (single code path in `show_window`). |

**Offset rationale:** +12/+20 places the panel like a context menu — below and slightly right of the pointer, never covering the cursor or the text field being typed into (yabbistir's "never on top" principle). The offset is a constant in the platform facade, not user-configurable in v1.

**Positioning happens *before* the window is shown** (move the native window, then `order_front` / `Visible(true)`), so there is no off-screen flash or jump.

---

## 3. Placement Algorithm (pure, testable)

Following the pure-decision-helper pattern of `src/app/window_state.rs` (`should_hide_on_blur`, `should_reopen_on_focus`), the geometry lives in a new platform-agnostic safe module **`src/app/placement.rs`** (declared in `src/app/mod.rs`):

```rust
/// Input in a top-left-origin screen coordinate space (points on macOS,
/// physical pixels on Windows — the platform layer converts at the edges).
pub(crate) struct PlacementInput {
    pub cursor: (f64, f64),        // cursor point
    pub window_size: (f32, f32),   // CURRENT window size (not INITIAL_WINDOW_SIZE)
    pub monitor_visible_rect: (f64, f64, f64, f64), // (x, y, w, h) work area
    pub offset: (f64, f64),        // (12.0, 20.0) default
}

/// Returns the target top-left origin for the window.
/// 1. If window_size exceeds monitor rect in either dimension → center on monitor.
/// 2. Else origin = cursor + offset.
/// 3. Clamp x ∈ [rect.x, rect.x + rect.w − win_w]; clamp y likewise.
#[must_use]
pub(crate) const fn compute_cursor_placement(input: PlacementInput) -> (f64, f64);
```

Rules:
- Use the **current** window size in the same unit as the cursor/monitor space (physical pixels on Windows, points on macOS), read from the native window rect via the `main_window_size()` facade (`GetWindowRect` / `NSWindow.frame`) — PR 2 review + PR 3 implementation. The egui `last_outer_rect` fallback was dropped: its logical units are ambiguous under Windows scaling, so placement is skipped when the native size is unavailable (fail-safe: remembered position). Assume a positive size (the app enforces a minimum; `INITIAL_WINDOW_SIZE` is 660×580).
- Rule 1 centering uses the **provided `monitor_visible_rect`** (the work area passed in by the platform layer), not the monitor's full frame.
- Clamp against the **visible/work area** (macOS `NSScreen.visibleFrame`, Windows `MONITORINFO.rcWork`), not the full frame.
- The pure function returns **unrounded** `f64` coordinates; the platform layer owns coordinate-space conversion (macOS bottom-left flip) and any rounding.
- Negative origins are valid inputs: secondary monitors left of / above the primary yield negative coordinates on macOS and Windows — the clamping arithmetic must keep the window inside the given rect without wrapping to the primary.
- `const fn` with float arithmetic is verified on the local 1.101 toolchain (compiles + const-evaluates); if the MSRV 1.95 CI rejects it, drop `const` — a one-word change with no behavioral or test impact.
- Cursor exactly on a monitor boundary: either monitor is acceptable (documented, not tested).

---

## 4. Platform Layer (`src/platform/`)

Per `AGENTS.md`: all `#[cfg(target_os)]` FFI stays in `src/platform/`; the app layer sees OS-agnostic helpers. **No new dependencies** — `objc2` and `windows-sys` are already in the tree (dependency-hygiene step: run `cargo tree` to confirm before starting).

New facade API in `src/platform/mod.rs`:

```rust
/// Cursor position in screen coordinates, or None when unavailable (Linux, FFI failure).
pub(crate) fn cursor_screen_point() -> Option<(f64, f64)>;
/// Visible (work-area) rect of the monitor containing the point, top-left origin.
pub(crate) fn monitor_visible_rect_at(point: (f64, f64)) -> Option<(f64, f64, f64, f64)>;
/// Move the main window so its top-left lands at the given point (native coords converted here).
pub(crate) fn move_main_window_to_top_left(point: (f64, f64));
```

### macOS (`src/platform/macos.rs`)
- `cursor_screen_point`: `NSEvent.mouseLocation` (objc2) — **bottom-left origin**; convert to top-left using the primary screen height, or keep bottom-left internally and convert in `move_main_window_to_top_left`. Document the coordinate convention in the facade.
- `monitor_visible_rect_at`: iterate `NSScreen.screens`, pick the screen whose `frame` contains the point (containment uses the full frame; clamping uses `visibleFrame`).
- `move_main_window_to_top_left`: resolve the main `NSWindow` via the existing main-thread NSView/NSWindow resolver (near `macos.rs:1133`), `setFrameOrigin:` + `displayIfNeeded`, guarded per `AGENTS.md` (`is_main_thread()`, `autoreleasepool`, no re-entrant mutation).
- Note: egui's `ViewportCommand` has no position variant, so the native move is required — consistent with existing native window work (appearance sync, rounded corners).

### Windows (`src/platform/windows/mod.rs`)
- `cursor_screen_point`: `GetCursorPos` (already linked via `tray.rs`).
- `monitor_visible_rect_at`: `MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)` + `GetMonitorInfoW` → `rcWork`.
- `move_main_window_to_top_left`: reuse `cached_main_window()`/`find_main_window()` for the HWND, then `SetWindowPos(hwnd, NULL, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)` — size untouched, no activation change (`order_front_main_window()` still handles activation). Call **before** `order_front_main_window()` in `show_window`.
- Coordinate space: `GetCursorPos`/`SetWindowPos` share the physical-pixel space; verify under per-monitor DPI scaling (test matrix §8).

### Linux (`src/platform/linux.rs`) — known limitation

All three helpers return `None` / no-op → `show_window` falls back to current behavior. No UI change on Linux.

**Why Linux is out of scope for v1 (structural, not effort):**
- **Wayland** (the default session on GNOME/KDE/Ubuntu) deliberately does not expose the global cursor position to client apps, and window placement is compositor-controlled. There is no API to query "where is the cursor on screen" from outside the window, so cursor-positioned placement cannot work reliably there. This is a security-model restriction, not a missing feature we can implement around.
- **X11** (legacy sessions; still common on NVIDIA and older setups) *is* implementable — `XQueryPointer` + `XRRGetMonitors` + `XMoveWindow` map 1:1 onto the facade — but is deferred as a possible Phase 2 (see §10, question 4).
- Consistent with the README platform status (Linux best-effort, live-testing pending): the facade no-op keeps Linux behavior identical to today rather than shipping a half-working placement.

---

## 5. App Wiring (`src/app/mod.rs`, `src/settings.rs`, `src/app/settings_view/behavior.rs`)

- In `App::show_window` (currently `mod.rs:1123`), before `crate::platform::order_front_main_window()`:

```rust
if self.settings.open_window_at_cursor {
    if let (Some(cursor), Some(rect)) = (
        platform::cursor_screen_point(),
        platform::monitor_visible_rect_at(/* cursor */),
    ) {
        let target = compute_cursor_placement(PlacementInput { /* current window size */ });
        platform::move_main_window_to_top_left(target);
    }
}
```

- Setting in `src/settings.rs`, following the existing idiom (`#[serde(default = "default_…")]` + `const fn` default + round-trip test like `auto_clear_secret_secs`):

```rust
/// Open the history window at the cursor position on summon (macOS/Windows).
#[serde(default = "default_open_window_at_cursor")]
pub(crate) open_window_at_cursor: bool,
```

- **Decision: default `true`.** Rationale: the app's usage model is hotkey-summon; Maccy/Whisk/Tameo/ClipFlow/yabbistir all default to near-cursor placement; the one-time surprise for fixed-position users is resolved by a single clearly-labeled toggle. Alternative (flagged for maintainer): default `false` for existing installs via a migration marker (the `linux_hide_on_blur_migrated` pattern exists if we ever flip defaults later).
- Toggle in **Settings → General → Behavior**, next to `hide_on_blur` / `auto_paste`, with tooltip explaining the fallback.
- i18n: add `open_at_cursor_label` / `open_at_cursor_desc` (or the behavior-section equivalent) to `locales/en.json`, `locales/fr.json`, and `src/i18n.rs` together — parity tests enforce 100% key coverage.
- Starter cards: one line in `docs/QUICK_START.md` (and `docs/locales/<lang>/` copies) noting the behavior and its toggle — per `AGENTS.md` starter-card rule.

---

## 6. Security, Privacy & Platform Invariants (`AGENTS.md`)

- **No new data capture:** cursor/monitor coordinates are read transiently for placement only — never stored, never synced, never logged. Debug logs must not print coordinates (extend the "never log clipboard contents" invariant to UI-position telemetry by omission).
- **Unsafe confinement:** all FFI stays in `src/platform/macos.rs` and `src/platform/windows/`; `platform/mod.rs`, `window.rs`, `linux.rs` and the new placement helper stay 100% safe (`unsafe_code = "deny"` crate-wide).
- **No new crates:** `objc2` (NSWindow/NSEvent/NSScreen) and `windows-sys` (GetCursorPos/MonitorFromPoint/GetMonitorInfo/SetWindowPos) are already dependencies; verify with `cargo tree` that no new major version is introduced.
- **Main-thread rules (macOS):** guard `NSApplication`/`NSWindow` calls with `is_main_thread()`, wrap in `autoreleasepool`, never mutate windows re-entrantly in notification callbacks. `show_window` already runs on the eframe UI thread.
- **Fail-safe:** any `None` from the facade (Linux, FFI error, missing HWND/NSWindow) leaves behavior identical to today. The window must never be shown off-screen or left unshown.

---

## 7. Edge Cases & Platform Quirks

| Case | Handling |
|---|---|
| Window already on another macOS Space | `orderFront` pulls the window to the current Space; positioning still applies (verify manually — NSWindow `collectionBehavior` interaction). |
| Cursor on a monitor with different resolution/scaling | Monitor rect is queried per-point; clamping uses that monitor's work area only. |
| Window larger than every monitor | Centered on the cursor's monitor (§3 rule 1). |
| Menu bar / Dock / taskbar overlap | Clamped to `visibleFrame` / `rcWork`. |
| `minimize_to_taskbar` / live-tray hide mode (Windows) | Unaffected: hide path unchanged; positioning applies on the next show. |
| Hide-on-blur | Unaffected: `should_hide_on_blur` logic untouched; a blur-hidden window re-summons at cursor. |
| Window dragged by the user while visible | Position change only happens on hidden→visible; `last_outer_rect` tracking unchanged. |
| Rapid toggle spam | Positioning is cheap (two FFI calls); no animation, so no flicker. |
| Multi-cursor / remote desktop | `GetCursorPos`/`mouseLocation` return the local cursor — correct by definition. |

---

## 8. Test Plan

**Unit (pure geometry, no FFI — all land with PR 1):**
- Cursor at center → origin = cursor + offset.
- Cursor near each edge/corner → clamped, window fully inside work area.
- Window larger than monitor (both axes, and one axis) → centered on the provided work-area rect.
- Window exactly monitor-sized → fits, offset clamped to zero on the tight axis.
- Zero offset → top-left exactly at cursor.
- **Negative-origin monitor** (secondary display left of / above the primary, negative screen coordinates) → window clamped inside that monitor's rect, no wrap to the primary.
- If `const` is kept: one const-eval smoke test (`const X: (f64, f64) = compute_cursor_placement(...)`).

**Settings (lands with PR 3):** `open_window_at_cursor` defaults to `true`, explicit `false` round-trips (mirror the `auto_clear_secret_secs` reload test).

**Manual — macOS:** single display; dual displays with different resolutions; cursor on second display → window opens there; near menu bar and Dock (no overlap); window resized larger than default; Space switch while hidden; Retina (points) sanity; **window already visible (tray Show, reopen-on-focus) → does not move** (hidden→shown-only guard, PR 3 review).

**Manual — Windows (AGENTS.md scaling rule):** 100% / 125% / 150% scaling; dual monitors with *different* scaling; taskbar auto-hide; `minimize_to_taskbar` mode; elevated-target flows unaffected (auto-paste path untouched); **hotkey wake path (`wake_hidden_window_for_hotkey`) — no perceptible flash at the old position** (pre-existing wake ordering runs before `show_window` positions; PR 3 review).

**Regression:** setting off → remembered-position behavior byte-identical; hide-on-blur, reopen-on-focus, toast/scroll-snap on summon all unchanged; already-visible window never jumps on tray Show / reopen-on-focus.

**Verification gate:** `cargo fmt -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets` (AGENTS.md), plus native visual inspection on macOS and Windows per the egui UI quality rules.

---

## 9. Phased PR Decomposition

1. **Pure logic + tests:** `compute_cursor_placement` (+ `PlacementInput`) in a safe module, full unit matrix. No platform code.
2. **Platform facades:** `cursor_screen_point` / `monitor_visible_rect_at` / `move_main_window_to_top_left` in `platform/mod.rs` + `macos.rs` + `windows/mod.rs` + Linux no-ops; unsafe confined; debug logging only.
3. **App wiring:** setting + default + round-trip test; `show_window` integration; Behavior toggle; i18n keys (en/fr + `i18n.rs`); starter-card line.
4. **Docs & release:** README feature bullet (⚡ section), `CHANGELOG.md`, note in the competitive-scan follow-ups.

Each PR lands green on the pre-flight gate (`scripts/preflight.sh`).

---

## 10. Decisions (maintainer, 2027-01-01)

1. **Default on vs off** — **resolved: default `true`** (as recommended in §5).
2. **Offset** — accepted as proposed: **+12/+20 pt** (platform-layer constant, PR 2).
3. **Phase 2 caret-accurate placement** (Accessibility API caret rect, yabbistir-style "under the caret") — **resolved: deferred to Phase 2**; v1 ships cursor-position placement only.
4. **Linux** — resolved for v1: facade no-op only, limitation documented in §4 (Wayland structurally blocks global cursor queries; X11 not attempted yet). An X11 implementation (`XQueryPointer` / `XRRGetMonitors` / `XMoveWindow`, ~50 lines of FFI in `platform/linux.rs`) remains a possible Phase 2 if live X11 sessions justify it; Wayland support is not planned.