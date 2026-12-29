# Linux Clipboard Notes (X11 & Wayland)

> **Status:** Linux support is currently a preview and has **not been tested on a live Linux desktop** (see the README platform-testing note). These notes record design constraints to keep in mind when testing or implementing Linux clipboard support, based on [“How the clipboard works”](https://whynothugo.nl/journal/2022/10/21/how-the-clipboard-works/) (2022-10-21).

## Core model

- On Wayland/X11, a “copy” usually does **not** store data in a clipboard. The copying application becomes the owner of the `CLIPBOARD` selection and advertises the **MIME types** it can provide (e.g. `text/plain`, `image/png`, `text/html`).
- The actual bytes are transferred **lazily**, when a consumer requests a particular MIME type. On Wayland this typically travels through a pipe between source and consumer.
- If the source application exits before anyone requests the data, the selection can disappear. This is why clipboard history requires a **manager** that captures content when ownership changes.
- A manager that captures the selection may also need to **take ownership** (or replay the captured formats) so history remains pasteable after the original app closes.

## Takeaway checklist for future Linux work

1. **Capture at change time, not on paste.** Polling or otherwise detecting ownership changes must read content promptly; waiting until the user pastes will miss content from closed applications and rapid copies.
2. **Negotiate MIME types explicitly.** Do not assume plain text is the only representation. Start with a safe subset (e.g. `text/plain`, bounded `text/html`, `image/png`) and impose the same per-format byte caps used elsewhere rather than eagerly reading every advertised type.
3. **Avoid copying all formats indiscriminately.** A source may offer many encodings of the same data; fetching everything costs CPU, memory, and capture latency. Prefer the formats CipherClipboard can actually store and re-publish.
4. **Keep captured data encrypted at rest.** The article warns that many clipboard managers dump plaintext to disk, which exposes sensitive copies. CipherClipboard must only persist through SQLCipher, never via plaintext temp/spool files.
5. **Handle disappearing owners gracefully.** Requests can fail if the source exits mid-transfer or refuses a format. Treat this as a normal capture miss, not a crash or an empty history entry.
6. **Wayland changes notification and attribution capabilities.** Our existing code returns `None` for `clipboard_change_token()` and source-app attribution without X11 (`src/platform/linux.rs`); `is_app_active_state()` must also degrade gracefully on pure Wayland. When testing, verify polling behavior and avoid inferring an image is new when text is unchanged or oversized.
7. **Prefer event-driven selection observation where the desktop allows it.** For clipboard managers, modern Wayland compositors may expose `wlr-data-control` or `ext-data-control-v1`; availability is compositor-dependent (and notably restricted on some desktops such as GNOME). Fall back to bounded polling only where no manager protocol is available, and avoid a 1:1 assumption that “foreground-only clipboard access” always holds.
8. **Do not treat the Wayland model as universal.** macOS (`NSPasteboard`) and Windows (`CF_*`/OLE clipboard) have different ownership, format, and change-counter behavior; the existing platform-specific backends and counters remain the source of truth there.
9. **Formatted-text and file-list support need separate verification.** Linux capture/copy currently stays plain text; file clipboard history, outbound drag-and-drop, and source-app tracking are unavailable or deferred on Linux/Wayland (see README). If added, revisit MIME negotiation and ownership replay with the constraints above.
10. **Keep window recovery paths open.** On Linux, hiding is allowed only with a live `StatusNotifierItem` tray host; if that host disappears while hidden, show the window again, and gate hidden `--autostart` on the constructed tray actually being live. Keep taskbar/Alt+Tab visibility while no tray is live, migrate legacy persisted `hide_on_blur: true` to `false` once, and verify taskbar/Alt+Tab visibility plus tray-loss rescue and second-instance activation on X11. A clipboard manager that can hide with no hotkey, tray, or taskbar path back is unrecoverable.
11. **Pure Wayland activation remains a known limitation.** X11 window activation, global-key grabs (including `Ctrl+ù`), and second-instance activation require X11/XWayland. The SNI tray operates over D-Bus and can still be shown by a tray host, but summon/focus there is best-effort; document desktop behavior per compositor rather than assuming X11 semantics.
12. **Test on both X11 (including XWayland) and pure Wayland.** Verify copy capture from short-lived apps, images, large text, secrets (masking + auto-clear), own-copy suppression, paste replay after the source exits, Alt+Tab visibility, tray-host disappearance while hidden, second-instance activation, and recovery after a hotkey registration failure. Confirm no unencrypted clipboard payload hits disk or logs.

## Source

- Hugo Osvaldo Barrera, [“How the clipboard works”](https://whynothugo.nl/journal/2022/10/21/how-the-clipboard-works/), 2022-10-21 (CC-BY-SA 4.0). Wayland-focused; use as conceptual guidance, not an X11/macOS/Windows specification.
