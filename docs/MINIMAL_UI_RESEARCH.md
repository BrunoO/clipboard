# Minimalist UI Research — CipherClipboard

**Date:** 2026-11-30
**Status:** Implemented (Option A — `UiMode::Full` / `UiMode::Minimal`)
**Scope:** How to offer a "Ditto-like" minimal view (search bar + stack of copied entries) without
losing the app's richer functionality.

## 1. Problem

Some users find the current GUI too dense: top header with title, hotkey badge, paste-stack chip,
header action buttons (close, quit, settings, generator, +Secret, clear), search bar, **seven**
filter tabs, a rich card per entry (category pill, metadata, timestamp, shortcut badge, inline
action buttons, overflow menu), and a bottom status bar.

They want something closer to **Ditto**: a small window that is essentially a search box on top of
a vertical stack of clipboard entries, summoned by a global hotkey and dismissed on blur/escape.

CipherClipboard, however, ships substantially more functionality than Ditto's core: encrypted vault,
content classification (text/links/code/colors/images/secrets), transforms, image scripts, OCR,
password generator, Paste Stack (LIFO/FIFO), annotations, pinning, secrets with auto-clear, themes,
multi-platform. Hiding these entirely would regress the product; the goal is to **relocate**
them, not delete them.

## 2. What "minimal" must keep (non-negotiable)

Derived from `src/app/mod.rs` (`ActiveView`, `ContentFilter`, header actions) and
`src/app/history_view.rs` (`ItemAction`):

- Summon/dismiss via global hotkey and blur (already in `WindowFocusState` / `handle_hotkey_toggle`).
- Search-as-you-type over history (`search_query`, `refresh_items`).
- Click or `↑/↓` + `Enter` to paste a selected entry (`handle_keyboard_navigation`).
- Per-entry copy of text/image/secret and raw (stripped) copy.
- Delete, pin, mark/unmark secret, reveal secret, edit annotation, set Paste Next marker.
- Content transforms, color swatches, code highlighting, image preview/OCR/scripts.
- Open links in browser.
- Access to Settings, Generator, Clear history, +Secret.
- Paste Stack chip + mode (LIFO/FIFO) indicator when enabled.
- Toast feedback and (at least on failure) status info.

Everything above can remain reachable via **keyboard shortcuts, the per-card overflow menu (`⋯`),
or a single app-level menu** — none of it requires dedicated chrome in the minimal view.

## 3. Current UI surface (where density comes from)

| Region | File | Content |
|---|---|---|
| Top panel | `app/mod.rs::render_top_panel` | brand accent, header row, search bar, filter tabs |
| Header row | `app/mod.rs::render_header_row` | title/drag handle, hotkey badge, paste-stack chip, actions |
| Header actions | `app/mod.rs::render_header_actions` | close, quit, settings toggle, generator toggle, +Secret, clear |
| Central | `app/history_view.rs::render_central_panel` | empty state or scroll of cards |
| Card | `app/history_view.rs::render_clipboard_item` | header (badge/meta/pin/label/category), content, inline buttons, overflow menu |
| Bottom | `app/mod.rs::render_bottom_panel` | toast or storage status + nav hint |

Density is spread across **all four regions**; a minimal mode must touch each, not just "hide tabs".

## 4. Options

### Option A — Explicit UI mode: `Full` vs `Minimal` (recommended)

Add a persisted setting `ui_mode: UiMode { Full, Minimal }` (default `Full`, `#[serde(default)]`
for back-compat, mirroring `AppThemeMode`). In `Minimal`:

- **Top panel:** keep only a thin draggable title strip (or none) + the search bar. Hide the hotkey
  badge, paste-stack chip, and all header action buttons.
- **Filter tabs:** hide the 7 segmented tabs. Provide filtering through (a) a compact filter
  dropdown attached to the search bar's trailing area, or (b) search prefixes (`type:code`,
  `is:pinned`). Default = All.
- **Header actions:** move into a single `⋯` "App menu" button on the search bar's trailing area
  (Settings, Generator, +Secret, Clear history, Quit). Keep close via ESC / blur.
- **Cards:** keep the overflow menu (`⋯`) but hide inline icon buttons (delete/pin/secret/edit)
  unless the card is selected or hovered; hide the timestamp and metadata line by default
  (show on hover/focus). Keep shortcut badges (`Cmd+1..9`) — they are low-cost and high-value.
- **Bottom panel:** show toasts only; hide storage status + nav hint (or fold status into the
  app menu tooltip).

Functionality preserved: 100% — every action still exists in the overflow menu / app menu / shortcuts.
Effort: medium (touches `render_top_panel`, `render_header_row`, `render_header_actions`,
`render_filter_tabs`, `render_bottom_panel`, `render_clipboard_item`, settings UI, settings serde tests).

### Option B — Progressive disclosure (single UI, collapsible chrome)

Keep one layout but make each dense region collapsible with a persisted "show X" set of booleans
(`show_filter_tabs`, `show_header_actions`, `show_status_bar`, `show_card_metadata`). A "Minimal"
preset flips them all off; a "Full" preset flips them on; users can mix.

Pros: maximum flexibility, no second code path for rendering, easy to A/B test.
Cons: still two mental models; settings surface grows; default experience unchanged unless user
opts in. Risk of "half-minimal" configurations that are worse than either preset.

Effort: medium-high (more state, more settings UI), but lower risk of divergence.

### Option C — Separate minimal window / alternate view

A distinct `ActiveView::Minimal` (or a second viewport) rendering only search + list, with its own
smaller default window size and no settings inline. Settings/Generator open as separate windows
or reuse the existing window by switching views.

Pros: cleanest Ditto parity; can be tuned independently (e.g., always-on-top, smaller min size).
Cons: two view implementations to maintain; window-management complexity on 3 platforms; risk of
feature drift (minimal view lagging behind full view). Also conflicts with the single-window
assumption in `WindowFocusState`.

Effort: high. Recommended only if product commits to minimal as a first-class mode.

### Option D — Density only (compact spacing, no feature removal)

Reduce margins, font sizes, card padding, and collapse metadata; keep all chrome. This addresses
"too big" but not "too much info". Useful as a complement, not a solution.

Effort: low. **Folded into Option A per decision 4**: density is not a standalone setting; Minimal
mode implies compact spacing, Full mode implies comfortable spacing. Option D is therefore
absorbed into Option A rather than shipped independently.

### Option E — Context-menu-first minimal (hide inline buttons only)

Minimal change: remove inline per-card buttons in all modes, rely on the existing overflow menu and
keyboard shortcuts; keep filter tabs and header. Reduces visual noise but keeps density of tabs.

Effort: low-medium. Good incremental step; can be folded into Option A.

## 5. Comparison

| Option | Ditto parity | Functionality loss | Effort | Risk of drift | User control |
|---|---|---|---|---|---|
| A. UI mode | High | None (relocated) | Medium | Low (one mode branch) | Medium (preset) |
| B. Progressive disclosure | Medium | None | Medium-High | Low | High |
| C. Separate window/view | Very high | None | High | High | Medium |
| D. Density only | Low | None | Low | Low | Medium |
| E. Context-menu-first | Medium | None | Low-Medium | Low | Low |

## 6. Recommendation

Ship **Option A (UI mode)** as the primary answer, with **Option E (context-menu-first)** folded
in and **Option D (density) absorbed into the mode** (per decision 4):

1. `ui_mode` setting with `Full` (default) / `Minimal`. No separate density setting.
2. `Full` ⇒ comfortable spacing (today's look); `Minimal` ⇒ compact spacing automatically
   (tighter margins/padding, collapsed metadata, inline buttons hidden except overflow menu).
3. In Minimal, chrome is reduced to search + list + one app menu; all features reachable via
   overflow menu, app menu, and existing keyboard shortcuts.
4. Filter access via dropdown (decision 2); no window-size/always-on-top changes (decision 3).
5. Make Minimal the default only after user research; keep Full default to avoid surprising
   existing users.

This matches Ditto's mental model (search + stack) while preserving every CipherClipboard feature
through progressive disclosure (hover/selection reveals inline actions; `⋯` menus always available).

## 7. Proposed implementation plan (incremental, testable)

Phase 0 — Settings & back-compat (`src/settings.rs`)
- Add `UiMode` enum (like `AppThemeMode`) with `display_name`, serde defaults.
- Add `ui_mode: UiMode` field to `AppSettings` with `#[serde(default)]`. No separate density field
  (density is implied by mode).
- Update `Default` (Full), and add round-trip serde tests (follow existing
  `test_theme_mode_serialization_and_legacy_compatibility` pattern).

Phase 1 — Minimal chrome (`src/app/mod.rs`)
- Thread `is_minimal()` helper on `ClipboardApp` (or pass `ui_mode`).
- `render_top_panel`: if minimal, skip brand accent + header row + filter tabs; render only search
  bar inside a slim top panel; append a `⋯` app menu to the search bar trailing area.
- `render_bottom_panel`: if minimal, render toasts only (no status bar/nav hint).
- Add app menu items: Settings, Generator, +Secret, Clear history, Quit (reuse existing handlers).

Phase 2 — Filtering in minimal mode
- Add a compact filter dropdown (or reuse `render_filter_tabs` collapsed into a single combo) so
  `ContentFilter` is still usable without 7 tabs. Alternatively implement search prefixes.

Phase 3 — Minimal cards (`src/app/history_view.rs`)
- Pass a `minimal: bool` (or read from app) into `ItemRenderState`.
- In minimal mode: compact spacing (tighter margins/padding, smaller fonts), hide timestamp +
  metadata line unless hovered/selected, hide inline buttons except overflow menu; keep shortcut
  badges and pulse highlight.
- Keep context menu unchanged (already full-featured).

Phase 4 — Window sizing & polish
- Remember separate window sizes per mode or just a smaller default for minimal.
- Empty state: simpler "No matches" / "Copy something to get started" in minimal.

Phase 5 — Tests
- Settings serde round-trip + legacy default tests.
- Unit tests for any new pure helpers (e.g., filter parsing if prefixes chosen).
- Clippy/fmt/test gates per `AGENTS.md`.

## 8. Risks & open questions

- **Discoverability:** hiding Settings/Generator behind a menu reduces discoverability. Mitigate
  with tooltips, a first-run hint, and keeping keyboard shortcuts (`Cmd+,`? not currently bound —
  consider adding).
- **Filter access:** users who rely on filter tabs daily may dislike losing them. Mitigate by
  keeping the filter dropdown and allowing Full mode.
- **Paste Stack visibility:** minimal users who use Paste Next need the mode chip. Consider showing
  a tiny chip only when `active_paste_next_hotkey` is set (already conditional).
- **Window size persistence:** switching modes should not clobber the user's resized window.
- **Tests:** `AppSettings` equality is used in tests; adding fields with defaults keeps existing
  tests passing if defaults match.

## 9. Files likely touched

- `src/settings.rs` — `UiMode`, `Density`, `AppSettings` fields, defaults, tests.
- `src/app/mod.rs` — `ClipboardApp` helper, `render_top_panel`, `render_header_row`,
  `render_header_actions`, `render_filter_tabs`, `render_bottom_panel`, `ui()`.
- `src/app/history_view.rs` — `ItemRenderState`, `render_clipboard_item`, `render_central_panel`
  empty state.
- `src/app/settings_view.rs` — add "Interface" group with mode selector only (density implied).
- `docs/` — this document + follow-up implementation plan.

## 10. Decisions (resolved)

1. **Default mode for new installs: `Full`.** Minimal is opt-in via Settings.
2. **Filter access in minimal mode: dropdown** (compact combo attached to the search bar).
3. **No window-size / always-on-top changes for minimal mode at this point.** Window geometry and
   stacking behavior stay identical across modes; revisit after user feedback.
4. **Compact density is folded into the mode** (no separate density setting).

### What "folding compact density into the mode" means

Instead of shipping a second, independent `density: Comfortable | Compact` setting (Option D as a
standalone toggle), density becomes an attribute of `UiMode`:

- `Full` ⇒ comfortable spacing: current margins, font sizes, card padding, metadata lines, and
  inline action buttons (today's look).
- `Minimal` ⇒ compact spacing automatically: tighter margins/padding, smaller fonts, collapsed
  metadata (timestamp hidden unless hovered/selected), and inline buttons hidden except the overflow
  menu (per Option E).

Consequences:
- **One control instead of two**: users pick a mode, and density follows. No combinatorial matrix
  of (mode × density) to test, document, and migrate.
- **No "compact Full mode"** in v1: if a Full-mode user wants denser spacing, that is out of scope
  until feedback says otherwise. If demand appears, density can be split back out later (the
  underlying spacing constants are already centralized in `theme.rs`, so extraction is cheap).
- **Settings surface stays small**: `AppSettings` gains only `ui_mode`, not `density`. Serde
  back-compat and tests are correspondingly simpler.
- **Minimal mode's visual identity is consistent**: every Minimal user gets the same compact look,
  which is what Ditto-like users are asking for.

No code has been changed; this document is the research deliverable.
