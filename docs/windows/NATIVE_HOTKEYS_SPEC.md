# Native Win32 `RegisterHotKey` Backend Specification (Windows)

**Status:** Proposed (Design Spec — Option 1)
**Target:** Windows 10 / 11 (`x86_64-pc-windows-msvc`)
**Scope:** Replace `global-hotkey` on Windows with a native Win32 `RegisterHotKey` backend and Windows-native shortcut recording while keeping `global-hotkey` on macOS (Carbon) and Linux (X11).

---

## 1. Motivation & Root Cause

On Windows, the current hotkey pipeline routes every shortcut through **two lossy US-QWERTY translation layers** before reaching Win32 `RegisterHotKey`:

```text
Physical key (Win32 VK + scan code)
  → winit / egui::Key       (lossy: no *, ù, ², §, $, ^, ° — falls back to US physical names)
  → settings.json string    ("Backslash", "ù", "*", "Colon", ...)
  → global_hotkey::Code     (lossy: hardcoded US VK_OEM_* table; VK_OEM_8 does not exist)
  → Win32 RegisterHotKey(hwnd, id, mods, vk)
```

Every Windows AZERTY/ISO hotkey bug discovered during testing stems from those two intermediate layers:

| # | Case Discovered During Testing | Root Cause in Current Pipeline |
|---|---|---|
| 1 | `Ctrl+\` on French AZERTY / UK ISO silently fails | `global-hotkey` maps `Code::Backslash` → `VK_OEM_5` (`*` on AZERTY, `#`/`~` on UK ISO), whereas `\` is `AltGr+8` on AZERTY and `VK_OEM_102` on UK ISO. `RegisterHotKey` succeeds on the wrong key. |
| 2 | `Alt+*` / `Ctrl+*` rejected on French AZERTY | `egui::Key` has no `Asterisk` variant, so it fell back to `Key::Backslash`, which `VkKeyScanExW('\\')` rejected as `AltGr+8`. |
| 3 | `Alt+*` displayed as `Alt+ù` | Hardcoded `quote_key_is_ugrave()` display assumption formatted `Code::Backquote` / `Key::Quote` as `"ù"` instead of querying the actual keycap. |
| 4 | `Ctrl+!` / `Alt+!` impossible to register on French AZERTY | `!` / `§` is Win32 **`VK_OEM_8` (`0xDF`)**. `global-hotkey 0.11.0` maps **zero** `Code` variants to `VK_OEM_8`. |
| 5 | `Ctrl+!` silently ignored while `Ctrl+Shift+!` (`§`) triggered an error | `egui::Key::Exclamationmark` was unmapped (dropped silently), whereas `§` had no `egui::Key` variant and fell back to `physical_key = Key::Slash`. |
| 6 | Shifted punctuation conflation (`:` vs `;`, `+` vs `=`, `?` vs `/`, `|` vs `\`) | US-QWERTY pairs share one key, but on French AZERTY `:` (`VK_OEM_2`) and `;` (`VK_OEM_PERIOD`) are separate physical keys. |
| 7 | Display label drift (`Ctrl+;` → `Ctrl+Period`, `Ctrl+-` → `Ctrl+6`) | Formatting the resolved US `Code` overwrote the user's logical key name in Settings. |
| 8 | Rejected recordings snapped UI back to previously saved shortcut | `apply_*_hotkey` exited recording mode on validation failure, hiding the rejection behind the old badge. |
| 9 | Repeated `Ctrl+*` Paste Stack typed literal `*` on 2nd press while holding `Ctrl` | `simulate_paste_foreground` sent a synthetic `Ctrl UP` after `Ctrl+V`, clearing Windows' logical `Ctrl` state while the user's finger was still holding `Ctrl`. |
| 10 | `Ctrl+Alt+<key>` hijacks `AltGr` characters on European layouts | On Windows, `AltGr` is `Ctrl+Alt`. Registering `Ctrl+Alt+E` (`€`) or `Ctrl+Alt+2..9` (`~ # { [ | \` \ ^ @`) intercepts typing those characters globally. |
| 11 | Bare `Alt+<key>` for Paste Next triggers target app menu bar | Releasing `Alt` alone before injecting `Ctrl+V` focuses the foreground window's menu bar (e.g. Notepad's File menu), eating `Ctrl+V`. |
| 12 | Dead keys (`^`, `¨`, US-Intl `` ` `` / `~`) & `Win+Space` runtime layout switch | Dead keys don't emit a clean `egui::Event::Key` on first press, and `RegisterHotKey` stays bound to the old `VK` until re-registered after a layout switch. |

**Key insight:** Win32 `RegisterHotKey` already accepts **any** virtual-key code `u32` (including `VK_OEM_8`, `VK_OEM_102`, `VK_OEM_1..7`, letters, digits, function keys, numpad keys). Bypassing `global-hotkey` and `egui::Key` on Windows eliminates the entire class of OEM translation bugs in ~120 lines of focused Win32 code.

---

## 2. Design Goals & Architectural Invariants

Must preserve all project invariants in `AGENTS.md`, `docs/SECURITY_LESSONS.md`, `docs/MULTIPLATFORM_LESSONS.md`, and `docs/CONCURRENCY_AND_PERF_LESSONS.md`:

1. **Multiplatform boundary:** Confine all `#[cfg(target_os = "windows")]` and `unsafe` FFI strictly to `src/platform/windows/hotkey.rs` and `src/platform/mod.rs`. Keep `src/hotkey.rs`, `src/settings.rs`, and `src/app/` 100% safe Rust with zero OS-conditional `#[cfg]` blocks.
2. **Thread hygiene:** Name the Windows hotkey thread (`"windows-hotkeys"`), block cleanly on `GetMessageW` (0% idle CPU, zero polling), handle channel `Disconnected`, and unregister all hotkeys + destroy the helper window + `.join()` on `Drop`.
3. **Zero global keyboard hooks:** Never install `WH_KEYBOARD_LL` (avoids AV/EDR false positives and keylogger-like privileges). Recording uses either a thread-local `WH_KEYBOARD` hook scoped strictly to our own UI thread while the recorder is active, or direct `WM_KEYDOWN` / `WM_SYSKEYDOWN` inspection.
4. **Dependency hygiene:** Move `global-hotkey` in `Cargo.toml` under `[target.'cfg(not(target_os = "windows"))'.dependencies]`, reducing Windows compile time and binary footprint while reusing `windows-sys` (`Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_WindowsAndMessaging`) already in `Cargo.toml`.
5. **Backwards compatibility:** Existing `settings.json` files (`"Ctrl+Shift+V"`, `"Ctrl+Alt+V"`, `"Ctrl+ù"`, `"Alt+*"`, `"Ctrl+Backslash"`, etc.) must continue to load, validate, and register cleanly without migration prompts.

---

## 3. Architecture Overview

### 3.1 Module Layout

```text
src/
├── hotkey.rs                     # OS-agnostic HotkeyService facade (uses platform::HotkeyBackend)
├── settings.rs                   # OS-agnostic HotkeyModifiers, ParsedHotkey, validation, formatting
└── platform/
    ├── mod.rs                    # Platform-agnostic types & backend dispatch
    ├── macos.rs                  # Existing global-hotkey backend (or shared unix_hotkey.rs)
    ├── linux.rs                  # Existing global-hotkey + QuoteHotkeyFallback backend
    └── windows/
        ├── mod.rs                # Exposes windows::hotkey + simulates paste (held-Ctrl safe)
        └── hotkey.rs             # NEW: Native Win32 RegisterHotKey thread + WH_KEYBOARD recorder
```

### 3.2 OS-Agnostic Hotkey Representation

Replace `global_hotkey::hotkey::{Modifiers, Code, HotKey}` in `src/settings.rs` and `src/hotkey.rs` with lightweight in-tree types (so Windows does not depend on `global-hotkey` at all):

```rust
/// OS-agnostic modifier bitmask for global hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct HotkeyModifiers(u8);
// Bits: CONTROL = 1 << 0, ALT = 1 << 1, SHIFT = 1 << 2, META = 1 << 3

/// OS-agnostic physical/virtual key identifier for a parsed hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum HotkeyKey {
    /// Named portable key (A-Z, 0-9, F1-F24, Space, Enter, Tab, Arrows, etc.)
    Named(NamedKey),
    /// Punctuation / OEM key resolved to an OS-native key identifier:
    /// - Windows: exact Win32 Virtual-Key code (`u32`, e.g. `0xDF` for `VK_OEM_8`, `0xDC` for `VK_OEM_5`)
    /// - macOS / Linux: mapped to `global_hotkey::hotkey::Code`
    PlatformVk(u32),
}
```

`ParsedHotkey` stores:
- `modifiers: HotkeyModifiers`
- `key: HotkeyKey`
- `display_key: String` (the canonical user-facing label, e.g. `"V"`, `"*"`, `"ù"`, `"!"`, `"F9"`)

**Equality & Collision Detection:**
- `PartialEq` / `Eq` compares `(self.modifiers, self.key)` (ignoring `display_key`), so two bindings that resolve to the same physical key (e.g. `Ctrl+;` and `Ctrl+.` on AZERTY, or `Ctrl+-` and `Ctrl+6` on AZERTY) are always detected as colliding.

### 3.3 Persistence Format (`settings.json`)

Keep `settings.json` human-readable and 100% backwards compatible:
- Standard keys: `"Ctrl+Shift+V"`, `"Ctrl+Alt+V"`, `"Ctrl+F9"`, `"Alt+*"`, `"Ctrl+!"`, `"Ctrl+ù"`.
- Explicit VK fallback (only if a key has no printable character and no named token, e.g. exotic OEM/hardware keys): `"Ctrl+VK:0xDF"`.
- On load:
  1. Named keys (`A–Z`, `0–9`, `F1–F24`, `Space`, `Tab`, `Insert`, arrows, etc.) map directly to their invariant Win32 `VK_*` (`0x41..=0x5A`, `0x30..=0x39`, `0x70..=0x87`, `0x20`, etc.).
  2. Explicit `"VK:0xNN"` parses the hex `u32` directly (`0x01..=0xFE`).
  3. Single printable characters (`*`, `!`, `ù`, `$`, `²`, `;`, `:`, `\`, etc.) and punctuation names (`Backslash`, `Semicolon`, `Colon`, `Quote`, etc.) resolve via `VkKeyScanExW(ch, target_keyboard_layout())`:
     - Any non-AltGr `VK` (including `VK_OEM_1..8`, `VK_OEM_102`, `VK_OEM_PLUS/COMMA/MINUS/PERIOD`, `0x30..=0x39`) is accepted directly — **`VK_OEM_8` (`!`) now succeeds!**
     - If `(shift_state & 0x06) == 0x06` (`AltGr`), return `HotkeyParseError::RequiresAltGr(ch)`.

---

## 4. Native Win32 `RegisterHotKey` Thread (`src/platform/windows/hotkey.rs`)

Mirrors the proven lifecycle of [src/platform/windows/tray.rs](file:///Users/brunoorsier/dev/clipboard/src/platform/windows/tray.rs):

### 4.1 Helper Window & Message Loop
- Spawn a named thread `"windows-hotkeys"` via `std::thread::Builder::new().name(...)`.
- Create a dedicated message-only window (`HWND_MESSAGE`, `0x0`, no `WS_VISIBLE`, no `WS_EX_LAYERED`) using a unique class name `"CipherClipboardHotkeyWindow"`.
  - **Why `HWND_MESSAGE` over `RegisterHotKey(NULL, ...)`:** `NULL` ties `WM_HOTKEY` to the thread queue, which gets blocked by nested modal loops (menus, dialogs, drag-and-drop). `HWND_MESSAGE` routes `WM_HOTKEY` straight to `WndProc` even during modal loops, stays invisible with no Z-order, and isolates hotkey messages cleanly.
  - **Broadcast caveat:** `HWND_MESSAGE` windows do **not** receive `HWND_BROADCAST` messages or `WM_INPUTLANGCHANGE`. Any runtime layout-change detection must happen on the UI thread (e.g. on focus / Settings open) and notify `"windows-hotkeys"` via `WM_APP_UPDATE_HOTKEYS`.
- **Thread affinity invariant:** Win32 `RegisterHotKey` fails if called from a different thread than the one that created `hwnd`. Every `RegisterHotKey` and `UnregisterHotKey` call MUST execute on the `"windows-hotkeys"` thread.
- Handshake startup over `mpsc::sync_channel::<Result<isize, String>>(1)` returning the created `HWND` (or error if window creation failed) **only after** `CreateWindowExW` completes, avoiding `WndProc` initialization-order races.
- Run a blocking `GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0)` loop (0% idle CPU).

### 4.2 Hotkey IDs & Registration
Use fixed, deterministic hotkey IDs per `HotkeyAction`:
- `ID_TOGGLE_WINDOW = 1`
- `ID_PASTE_NEXT = 2`
- `ID_QUICK_TRANSFORM = 3`

Win32 modifier flags:
- `MOD_ALT` (`0x0001`), `MOD_CONTROL` (`0x0002`), `MOD_SHIFT` (`0x0004`), `MOD_WIN` (`0x0008`), plus **`MOD_NOREPEAT` (`0x4000`)** on every registration (supported on Windows 7+ / 10 / 11) so holding a hotkey down does not flood `WM_HOTKEY` repeat events.
- **Re-registration debounce caveat:** `MOD_NOREPEAT` does **not** suppress an immediate re-trigger if a hotkey is unregistered and re-registered while its key is still physically depressed (e.g. immediately after recording a new shortcut in Settings). Wait for the recorded key-up (or suppress `WM_HOTKEY` for ~150 ms after `WM_APP_UPDATE_HOTKEYS`) so recording a shortcut never triggers it on the same keypress.
- **Reserved keys:** Microsoft reserves **`VK_F12`** for the debugger (`RegisterHotKey` may fail or trigger debugger break-in). Avoid recommending `F12` in defaults/examples and surface `GetLastError()` clearly if registration fails.

### 4.3 Dynamic Re-registration Protocol
- Store pending registration requests in an `Arc<Mutex<Option<UpdateRequest>>>` (with a oneshot `SyncSender<Vec<HotkeyRegistrationResult>>` reply channel).
- Call `PostMessageW(hwnd, WM_APP_UPDATE_HOTKEYS, 0, 0)`.
- On `WM_APP_UPDATE_HOTKEYS`, the hotkey thread:
  1. Calls `UnregisterHotKey(hwnd, id)` for all previously registered IDs.
  2. For each requested `(action, modifiers, vk)`, calls `RegisterHotKey(hwnd, id, win_mods | MOD_NOREPEAT, vk)`.
  3. On failure, reads `GetLastError()` and distinguishes `ERROR_HOTKEY_ALREADY_REGISTERED` (`1409`, *"already in use by another application"*) from other Win32 errors.
  4. Sends `Vec<HotkeyRegistrationResult>` back on the oneshot channel.

### 4.4 `WM_HOTKEY` Dispatch
Note that Windows posts `WM_HOTKEY` to the **head (top)** of the message queue for high-priority responsiveness. When `msg.message == WM_HOTKEY`:
- Map `msg.wParam` (`1`, `2`, `3`) to `HotkeyAction`:
  - `ToggleWindow`: `capture_active_window()`, `let _ = hotkey_tx.try_send(())`, `wake_hidden_window_for_hotkey()`, `ctx.request_repaint()`.
  - `PasteNext`: if `!is_paste_next_in_flight()` → `let _ = paste_next_tx.try_send(())`, `ctx.request_repaint()`.
  - `QuickTransform`: if `!is_paste_next_in_flight()` → `let _ = quick_transform_tx.try_send(())`, `ctx.request_repaint()`.

### 4.5 Clean Shutdown
- `Drop` posts `PostMessageW(hwnd, WM_APP_QUIT, 0, 0)` and `.join()`s the `JoinHandle`.
- On `WM_APP_QUIT`, the thread explicitly calls `UnregisterHotKey(hwnd, id)` for all active IDs (also mirrored in `WM_DESTROY` as defense-in-depth, rather than relying on implicit OS cleanup), calls `DestroyWindow(hwnd)`, and breaks out of `GetMessageW`.

---

## 5. Native Windows Shortcut Recording (Thread-Local `WH_KEYBOARD`)

To eliminate `egui::Key` blind spots (`VK_OEM_8`, dead keys `^`/`¨`, ISO `VK_OEM_102` `<`/`>`, non-US OEM keys) without using a global keyboard hook:

### 5.1 Scope & Safety
- Install `SetWindowsHookExW(WH_KEYBOARD, Some(recorder_hook_proc), std::ptr::null_mut(), GetCurrentThreadId())` **only** while one of the Settings hotkey recorders is actively listening (`start_recording_*_hotkey`), and immediately call `UnhookWindowsHookEx` on apply, cancel, `Esc`, or Settings close / window blur.
- Because `dwThreadId = GetCurrentThreadId()` and `hMod = NULL`, this is a **local UI-thread hook** — it only receives key messages already delivered to CipherClipboard's own window (never other apps), requires zero elevated privileges, and avoids antivirus/EDR heuristics associated with `WH_KEYBOARD_LL`.

### 5.2 Event Capture inside `recorder_hook_proc`
When `nCode == HC_ACTION` and bit 31 of `lParam` is `0` (key down) and bit 30 is `0` (not auto-repeat):
1. Ignore standalone modifier keys (`VK_SHIFT`, `VK_LSHIFT`, `VK_RSHIFT`, `VK_CONTROL`, `VK_LCONTROL`, `VK_RCONTROL`, `VK_MENU`, `VK_LMENU`, `VK_RMENU`, `VK_LWIN`, `VK_RWIN`).
2. Read live modifiers via `GetKeyState` (`VK_CONTROL`, `VK_MENU`, `VK_SHIFT`, `VK_LWIN | VK_RWIN`).
3. Handle `VK_ESCAPE` → cancel recording; `VK_BACK` with no modifiers → clear shortcut.
4. Otherwise, capture the exact `(modifiers, vk, scancode)` directly into a thread-local `RefCell<Option<RecordedWindowsKey>>` (since the hook runs on the UI thread, no `Mutex` or `Send/Sync` needed — matching `CONCURRENCY_AND_PERF_LESSONS.md` §2!).
5. Compute the display keycap label:
   - Named keys (`A–Z`, `0–9`, `F1–F24`, `Space`, arrows, etc.) → canonical name (`"V"`, `"F9"`, `"Space"`).
   - OEM / punctuation keys → `MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl)` (stripping the `0x8000_0000` dead-key bit, normalizing `'+'` → `"Plus"`), falling back to `GetKeyNameTextW(lParam)` or `"VK:0xNN"`.
6. Return `1` from the hook for captured combos (suppressing `WM_CHAR` / menu-bar activation / dead-key composition inside the Settings window while recording!), and call `CallNextHookEx` for everything else.

---

## 6. Complete Edge-Case Coverage Matrix

Every case discovered during testing is explicitly handled:

| # | Edge Case | Behavior Under Native Win32 Spec |
|---|---|---|
| 1 | `Ctrl+\` on French AZERTY | Recording `Ctrl+AltGr+8` captures `Ctrl+Alt+8` (or manual `"Ctrl+\\"` triggers `RequiresAltGr`). Inline warning shown; recorder stays open. |
| 2 | `Ctrl+\` on UK / European ISO QWERTY | `WH_KEYBOARD` captures `VK_OEM_102` (`0xE2`); `RegisterHotKey` binds `VK_OEM_102` directly; displays `Ctrl+\` (or `Ctrl+Backslash`). |
| 3 | `Alt+*` and `Ctrl+*` on French AZERTY | `WH_KEYBOARD` captures `VK_OEM_5` (`0xDC`), label `*`. `RegisterHotKey` binds `0xDC`. Displays `Alt+*` / `Ctrl+*` and triggers on `*`. |
| 4 | `Alt+ù` and `Ctrl+ù` on French AZERTY | `WH_KEYBOARD` captures `VK_OEM_3` (`0xC0`), label `ù`. `RegisterHotKey` binds `0xC0`. Displays `Alt+ù` / `Ctrl+ù` and triggers on `ù`. |
| 5 | `Ctrl+!` and `Alt+!` on French AZERTY (`VK_OEM_8`) | `WH_KEYBOARD` captures `VK_OEM_8` (`0xDF`), label `!`. **`RegisterHotKey` binds `0xDF` directly — now works natively!** |
| 6 | `Ctrl+Shift+!` (`§`) on French AZERTY | `WH_KEYBOARD` captures `(CONTROL | SHIFT, VK_OEM_8)` cleanly with label `Ctrl+Shift+!`. |
| 7 | `Ctrl+:` vs `Ctrl+;` on French AZERTY | `:` captures `VK_OEM_2` (`0xBF`), `;` captures `VK_OEM_PERIOD` (`0xBE`) — distinct physical bindings and labels. |
| 8 | `Ctrl+^` (dead key) on French AZERTY | `WH_KEYBOARD` intercepts `VK_OEM_6` (`0xDD`) before `TranslateMessage` enters dead-key composition; `MAPVK_VK_TO_CHAR` strips dead-key bit and labels it `^`. |
| 9 | Display label stability & physical collisions | Saved string preserves the keycap (`Ctrl+;`, `Alt+*`, `Ctrl+!`). Collision checks compare `(modifiers, vk)`, so `Ctrl+;` vs `Ctrl+.` on AZERTY still flags a collision. |
| 10 | Recorder error UX | Invalid, conflicting, `AltGr`, or OS-rejected (`ERROR_HOTKEY_ALREADY_REGISTERED`) bindings keep the recorder open and show the reason inline right under the active row — never silently snapping back to the previous shortcut. |
| 11 | Held `Ctrl` repeated Paste Next (`Ctrl+*`, `*`, `*`) | Preserved from `b82b687`: `are_modifiers_held` ignores `CONTROL`, and `simulate_paste_foreground` taps `V` without synthetic `Ctrl UP` when `vk_is_down(VK_CONTROL)` is true. |
| 12 | `Ctrl+Alt+<key>` vs `AltGr` warning | When saving a `Ctrl+Alt+<key>` binding, check via `ToUnicodeEx` with `VK_CONTROL` + `VK_MENU` set in `key_state`: if that combo produces a printable character on the active layout (e.g. `€` on `Ctrl+Alt+E`), show a non-blocking warning toast/note that it will override typing that `AltGr` character. |
| 13 | Bare `Alt+<key>` for Paste Next | Show a non-blocking note in Settings warning that bare `Alt+<key>` may activate the target window's menu bar before paste, recommending `Ctrl+...` or `Ctrl+Shift+...`. |
| 14 | Runtime layout switch (`Win+Space`) | Detect layout change on the UI thread (not on `HWND_MESSAGE`, which does not receive `WM_INPUTLANGCHANGE`) — e.g. compare `GetKeyboardLayout(0)` on window focus / Settings open — and trigger `WM_APP_UPDATE_HOTKEYS` to re-register OEM VKs cleanly. |
| 15 | `VK_F12` debugger reservation | Microsoft reserves `F12` for debuggers. Never recommend `F12` in defaults/hints; surface `GetLastError()` explicitly if `RegisterHotKey` rejects it. |
| 16 | Newly recorded shortcut self-triggering | Because `MOD_NOREPEAT` does not suppress triggers across unregister/re-register while a key is physically held, wait for key-up (or apply a ~150 ms post-update guard) before dispatching `WM_HOTKEY`. |
| 17 | Focused RDP client (`mstsc.exe`) | When RDP is configured to send Windows key combinations to the remote host, local `RegisterHotKey` will not see those chords while RDP is focused; document the RDP *"Local Resources → Keyboard"* setting. |

---

## 7. Testing & Verification Plan

### 7.1 Cross-Platform Unit Tests (`cargo test` on Linux, macOS, Windows)
Keep pure decoding/validation logic gated with `#[cfg(any(target_os = "windows", test))]`:
- `decode_windows_vk_key_scan` for `VK_OEM_1..8`, `VK_OEM_102`, `Digit0..9`, `AltGr` (`0x06..`), and `-1`.
- `decode_windows_vk_to_char` for `*`, `ù`, `!`, `$`, `²`, dead-key bit `0x8000_0000`, `'+'` → `"Plus"`, control/whitespace rejection.
- `ParsedHotkey` parsing, formatting, `"VK:0xDF"` fallback, and physical-VK collision equality.
- Settings backwards-compatibility round-trip for legacy `settings.json` values.

### 7.2 Windows CI Unit Tests (`cargo test` on `windows-latest`)
Following `docs/MULTIPLATFORM_LESSONS.md` §5 (test Win32 primitives inside `cargo test`, not headless GUI binaries):
- `test_windows_hotkey_service_register_update_and_shutdown`:
  - Spawns `WindowsHotkeyService`, registers `Ctrl+Alt+Shift+F22` (`0x85`) and `Ctrl+Alt+Shift+VK_OEM_8` (`0xDF`).
  - Verifies both return `success == true`.
  - Verifies dynamic re-registration unregisters old IDs cleanly.
  - Drops the service and asserts the `"windows-hotkeys"` thread joins within 1s without hanging.

### 7.3 Manual Windows Verification Checklist (to add to `docs/windows/WINDOWS_TESTING.md`)
Test on **French AZERTY (`fr-FR`)** and **US QWERTY (`en-US`)**:
- Record and trigger `Ctrl+*`, `Alt+*`, `Ctrl+ù`, `Ctrl+!`, `Ctrl+Shift+!`, `Ctrl+:`, `Ctrl+;`, `Ctrl+^` (dead key), `Ctrl+Shift+V`, `Ctrl+F9`.
- Verify held-`Ctrl` repeated Paste Next (`Ctrl+*`, keep holding `Ctrl`, tap `*` 3 times → pastes 3 items in order, zero stray `*`).
- Verify `Ctrl+Alt+E` shows the `AltGr` (`€`) warning; verify `Ctrl+\` on AZERTY shows the `AltGr` rejection and keeps the recorder open.
- Verify `Esc` cancels recording cleanly and unhooking leaves typing in Settings/History completely normal.
- Verify clean app quit joins `"windows-hotkeys"` and unregisters all shortcuts.

---

## 8. Phased Implementation Plan

1. **Phase 1 — OS-agnostic `HotkeyKey` / `HotkeyModifiers` + `src/platform/windows/hotkey.rs`:**
   - Implement `WindowsHotkeyService` with `RegisterHotKey` (`MOD_NOREPEAT`), `UnregisterHotKey`, and `WM_HOTKEY` dispatch.
   - Gate `global-hotkey` under `[target.'cfg(not(target_os = "windows"))'.dependencies]` in `Cargo.toml`.
   - Add Windows CI unit test `test_windows_hotkey_service_register_update_and_shutdown`.
2. **Phase 2 — Thread-local `WH_KEYBOARD` recorder for Windows Settings:**
   - Wire `start_windows_hotkey_capture` / `poll_windows_hotkey_capture` / `stop_windows_hotkey_capture` into `src/platform/mod.rs` (no-op on macOS/Linux).
   - Remove the temporary `oem_key_windows_scancode` / `quote_key_is_ugrave` workarounds once replaced by direct `VK` capture.
3. **Phase 3 — Guardrail warnings & docs:**
   - Add non-blocking warnings for `Ctrl+Alt` `AltGr` symbol collisions and bare `Alt+<key>` Paste Next.
   - Update `README.md` (remove the `VK_OEM_8` and dead-key limitations), `docs/windows/WINDOWS_TESTING.md`, and `CHANGELOG.md`.
