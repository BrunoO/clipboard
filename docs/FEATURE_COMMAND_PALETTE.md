# Feature Design: Command Palette (`Cmd/Ctrl+Shift+P`)

A keyboard-first, searchable modal palette for executing actions, one-shot transforms/scripts, view jumps, and settings toggles from anywhere in **CipherClipboard**.

---

## 1. Motivation & Benefits

- **Complete Minimal Mode without UI clutter:** Minimal Mode intentionally hides labels, extra card buttons, and secondary controls; the palette exposes every action on demand without adding persistent chrome.
- **Zero-mouse workflow:** Trigger card actions, switch views/filters, or jump directly to a Settings section without leaving the keyboard.
- **Organic shortcut discovery:** Displaying each command's existing shortcut on the right (e.g., `⌘T`, `⌘L`, `Space`) turns the palette into a live, searchable shortcut reference.
- **Fast one-shot transforms:** Apply an applicable `TextTransform` or user Rhai script to the selected History item and copy the result in one step, without switching to the Transform Workbench.

---

## 2. Shortcut Selection

- **Recommended trigger:** `Cmd/Ctrl+Shift+P` (`egui::Modifiers::COMMAND | egui::Modifiers::SHIFT`, `egui::Key::P`).
- **Why not `Cmd/Ctrl+K` or `Cmd/Ctrl+P`?** In `src/app/keyboard.rs`, `Ctrl+K` and `Ctrl+P` are currently bound in `UP_KEYS` for Vim-style selection-up in History; `Cmd/Ctrl+Shift+P` is unused across all views and platforms (macOS, Windows, Linux).
- **Dismissal:** `Esc` or clicking the backdrop closes the palette without side effects.

---

## 3. Command Scope

Commands are grouped and ranked by relevance (selected-item actions first when a History item is active), filtered with multi-term case-insensitive matching:

1. **Selected Item Actions** *(when a History item is selected)*
   - Copy, Copy Raw (`Shift+Enter`), Open in Workbench (`Cmd/Ctrl+T`), Toggle Quick Look (`Space`)
   - Pin / Unpin, Mark / Unmark as Secret (`Cmd/Ctrl+L`), Edit Label / Notes (`F2` / `Cmd/Ctrl+E`)
   - Set Paste Next Marker (`Cmd/Ctrl+Shift+M`), Open URL, Extract Text (OCR) / Scan QR (images), Delete
2. **One-Shot Transforms & Rhai Scripts**
   - Searchable list of applicable `TextTransform`s and user Rhai scripts that run on the selected History item (or active Workbench buffer) and copy the output to the clipboard.
   - Respects secret masking: masked `Secret` items require explicit confirmation or reveal before transforming.
3. **Navigation & Settings Jumps**
   - Switch to **History**, **Workbench**, **Password Forge**, or **Settings** (including direct jumps to `General`, `Appearance`, `Shortcuts`, `Vault & Security`, `Storage`, `Diagnostics`).
4. **Filters & Quick Toggles**
   - Switch History filter tabs (*All*, *Pinned*, *Text*, *Code*, *Images*, *Links*, *Colors*, *Secrets*, *Files*).
   - Toggle **Minimal / Full** UI mode, switch **Theme** (*System / Light / Dark*), cycle **Invisible Characters** (`Off` / `Special` / `All`), or adjust **Interface Zoom** (`90%–150%`).
5. **Tools, Queue & Vault**
   - **New Secret**, **Paste Next** queue controls (Clear / Reset), **Import Shell History**, **Import from Ditto…**, **Export Backup**, **Clear History** (opens existing confirmation modal).

---

## 4. UI & Architecture Fit

- **Overlay & Layering:** Render using `Order::Foreground` with `.movable(false)` over `render_modal_backdrop` (`Order::Middle`, `.movable(false)`), matching `render_quick_look_overlay` and `dialogs.rs`.
- **Keyboard Navigation:** Auto-focus search input on open; `↑`/`↓` (and `Tab`/`Shift+Tab`) move selection; `Enter` executes the highlighted command and closes the palette.
- **Reuse Existing Dispatchers:** Delegate directly to existing `ItemAction`, `HistoryNavAction`, `ActiveView` / `SettingsSection`, `TextTransform`, and Rhai script execution paths rather than duplicating logic.
- **Localization:** All command labels, category headers, and empty-state strings live in `locales/en.json`, `locales/*.json`, and `src/i18n.rs`.
