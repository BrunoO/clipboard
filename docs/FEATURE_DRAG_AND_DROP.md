# Outbound Drag-and-Drop — Feature Specification

**Status:** Implemented in code for v1 (macOS and Windows; Linux gracefully reports unsupported). Desktop/manual acceptance testing is not tracked by this status.
**Scope:** Drag any eligible clipboard history entry out of CipherClipboard to paste its content into another application or create a relevant file when dropped onto the Desktop or a folder.
**Platforms (v1):** macOS and Windows. Linux is explicitly out of scope for v1 and degrades gracefully via a safe no-op backend.

> This flow supersedes the separate [Save Clipboard Text to File](FEATURE_SAVE_TEXT_TO_FILE.md) proposal for creating files by dropping onto a chosen folder. It intentionally does not offer a Save dialog or editable filename.

---

## 1. Problem and Goal

Users frequently want to move a captured snippet, image, or link directly into another application or onto their Desktop/folder without going through copy → switch window → paste (or Save As).

Allow users to drag any eligible history card directly out of CipherClipboard using the OS's native drag-and-drop system:

- **Dropped onto the Desktop, Finder, or File Explorer:** Creates a relevant file containing the entry's content (source file for recognized code, PNG for images, native OS bookmark for URLs, plain text for text/colors).
- **Dropped into another application (editor, browser, chat, notes, image editor):** Inserts or pastes the entry's content using the representation that target application prefers.

The drag operation must **not** modify the system clipboard, must **not** write temporary files to disk before a file drop actually occurs, and must keep CipherClipboard visible after the drop completes.

---

## 2. User Experience

- **Initiating a drag:** Pressing and dragging an eligible history card beyond a standard drag threshold (e.g., 6–8 px with the primary pointer button) starts a native OS drag session.
  - No modifier keys are required or used to alter drag formats.
  - Vertical scroll-wheel/trackpad scrolling, single-click selection, double-click copy/paste, and right-click context menus must remain unaffected.
- **Drag preview:** Show a compact native drag image/badge (e.g., an icon/label or thumbnail for images) while dragging.
- **Target-driven format selection:** CipherClipboard advertises both the in-memory content representation and a lazy virtual file in the same drag session, ordering in-memory content ahead of the file promise. Each drop target chooses the representation it prefers:
  - File managers (Desktop, Finder, File Explorer) accept the virtual file and create it at the drop destination.
  - Text/rich-text/browser/image targets accept the in-memory text, URL, or image representation.
  - Apps that accept both (e.g., Slack, Discord, VS Code) follow their own native drop-precedence behavior.
- **Post-drop window behavior:** CipherClipboard **stays visible** during and after the drag (whether dropped or cancelled). It must not hide mid-drag or auto-hide after a successful drop, even when `hide_on_blur` or `hide_on_copy` is enabled.
- **Feedback:** A cancelled drag produces no file and no error. On failure to start a drag or materialize a promised file, show a concise, non-sensitive error toast without exposing clipboard content or full destination paths.
- **Unsupported platforms (Linux in v1):** Cards behave identically to today (click/double-click/context menu only; no broken drag affordances or error toasts).

---

## 3. Supported Entries & Representation Mapping

Each [`ItemKind`](../src/db/mod.rs) maps to both in-memory paste representations and a lazy virtual file:

| `ItemKind` | Supported in v1 | In-Memory Paste Representations | Virtual File Name | Virtual File Payload |
| :--- | :--- | :--- | :--- | :--- |
| `Text` | Yes | UTF-8 text (`NSPasteboardTypeString` / `CF_UNICODETEXT`) | `clipboard-text-<YYYYMMDD-HHMMSS>.txt` | Exact UTF-8 bytes (no trimming or newline normalization). |
| `Code` | Yes | UTF-8 text (`NSPasteboardTypeString` / `CF_UNICODETEXT`) | `clipboard-snippet-<YYYYMMDD-HHMMSS>.<ext>` | Exact UTF-8 bytes; `<ext>` from `CodeLanguage::syntect_name()` (`rs`, `cpp`, `py`, `js`, `ts`, `json`, `html`, `sql`, `sh`, `toml`, `yaml`). |
| `Url` | Yes | URL + UTF-8 text (`NSPasteboardTypeURL` + `NSPasteboardTypeString` / `CFSTR_INETURLW` + `CF_UNICODETEXT`) | `clipboard-link-<YYYYMMDD-HHMMSS>.webloc` (macOS) / `.url` (Windows) | Native OS bookmark file (see §4). Falls back to `.txt` if `parsed_url()` returns `None`. |
| `Color` | Yes | UTF-8 text (`NSPasteboardTypeString` / `CF_UNICODETEXT`) | `clipboard-color-<YYYYMMDD-HHMMSS>.txt` | Exact UTF-8 color string. |
| `Image` | Yes | PNG + native bitmap (`NSPasteboardTypePNG` / registered `"PNG"` + `CF_DIB`) | `clipboard-image-<YYYYMMDD-HHMMSS>.png` | Stored PNG bytes loaded on demand from SQLite at drag start (subject to existing PNG dimension/allocation bounds). |
| `Secret` | **No** | Blocked | Blocked | Never draggable in v1, even when temporarily revealed in the UI. |
| `Files` | **No** | Blocked | Blocked | File references are not draggable in v1. |

Dragging an entry always uses the entry's original stored content—never its rendered preview, annotation, or transformed output.

---

## 4. File Naming & OS Bookmark Formats

### 4.1 Deterministic, Content-Free Filenames
- Use a timestamped basename derived from the entry kind and drag time (e.g., `clipboard-snippet-20261201-204500.rs`).
- **Never** derive filenames from clipboard text, URL paths, or user annotations. This prevents invalid path characters, path-traversal edge cases, and unintended disclosure of copied data in filenames.

### 4.2 Native URL Bookmark Payloads
Only valid `http://` or `https://` URLs with a non-empty host (validated via `ClipboardItem::parsed_url()`) may be emitted as OS bookmark files. Reject any string containing `\r`, `\n`, or `\0` as defense-in-depth.

- **macOS (`.webloc`):** UTF-8 XML property list with XML-escaped (`&`, `<`, `>`, `"`, `'`) URL string:
  ```xml
  <?xml version="1.0" encoding="UTF-8"?>
  <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
  <plist version="1.0">
  <dict>
      <key>URL</key>
      <string>https://example.com/</string>
  </dict>
  </plist>
  ```
- **Windows (`.url`):** Internet Shortcut INI payload with CRLF line endings:
  ```ini
  [InternetShortcut]
  URL=https://example.com/
  ```

---

## 5. Platform Architecture

All platform-specific `#[cfg(target_os = ...)]` branches and `unsafe` FFI must remain strictly confined to `src/platform/` per [`docs/MULTIPLATFORM_LESSONS.md`](MULTIPLATFORM_LESSONS.md) and [`docs/SECURITY_LESSONS.md`](SECURITY_LESSONS.md).

### 5.1 OS-Agnostic Facade (`src/platform/mod.rs`)
Keep `src/platform/mod.rs` 100% safe Rust and expose:

- `pub(crate) fn native_drag_supported() -> bool` — `true` on macOS and Windows, `false` on Linux in v1.
- `pub(crate) struct DragPayload` — platform-neutral payload carrying:
  - `kind: DragPayloadKind` (Text, Url, Image)
  - `suggested_filename: String`
  - `text: Option<String>` (UTF-8 text or validated URL)
  - `bookmark_bytes: Option<Vec<u8>>` (or generated inside platform backend from validated URL)
  - `png_bytes: Option<Vec<u8>>`
- `pub(crate) enum DragOutcome { Completed, Cancelled, Unsupported }`
- `pub(crate) fn start_native_drag(payload: DragPayload, pointer_pos: egui::Pos2) -> Result<DragOutcome, String>`
- `pub(crate) fn is_native_drag_active() -> bool` (tracks active non-blocking sessions on macOS and modal sessions on Windows so `hide_on_blur` stays suppressed).
- Extend `register_main_window(cc: &eframe::CreationContext<'_>)` so macOS also caches the main `NSWindow`/`NSView` handle safely on the main thread (mirroring the Windows handle in `src/platform/windows/mod.rs`).

### 5.2 macOS Backend (`src/platform/macos.rs`)
- Use existing `objc2` + `objc2-app-kit` + `objc2-foundation` crates (enable only the minimal extra `objc2-app-kit` features needed: `NSDragging`, `NSDraggingItem`, `NSDraggingSession`, `NSFilePromiseProvider`, `NSEvent`, `NSImage`, `NSView`).
- Subclass `NSFilePromiseProvider` via `objc2::define_class!`:
  - Implement `writableTypesForPasteboard:` returning the in-memory pasteboard types (`NSPasteboardTypeURL`, `NSPasteboardTypeString`, or `NSPasteboardTypePNG`) **first**, followed by the superclass file-promise types (`super.writableTypesForPasteboard:`).
  - Implement `pasteboardPropertyListForType:` to return the in-memory data for text/URL/PNG types and delegate to `super` for file-promise types.
  - Implement `NSFilePromiseProviderDelegate` (`filePromiseProvider:fileNameForType:`, `operationQueueForFilePromiseProvider:`, `filePromiseProvider:writePromiseToURL:completionHandler:`) so file bytes are written asynchronously onto a background `NSOperationQueue` **only** when a file receiver accepts the promise.
- Implement `NSDraggingSource` to allow `NSDragOperationCopy` only (`draggingSession:sourceOperationMaskForDraggingContext:`) and clear `NATIVE_DRAG_ACTIVE` in `draggingSession:endedAtPoint:operation:`.
- Start the session on the main `NSView` via `beginDraggingSessionWithItems:event:source:`.
  - **Main-thread & pool guards:** Guard all AppKit calls with `MainThreadMarker::new()` and wrap allocations in `objc2::rc::autoreleasepool`.
  - **`NSEvent` handling:** Prefer `NSApplication.sharedApplication.currentEvent` if it is a mouse-down/mouse-dragged event; otherwise synthesize a `LeftMouseDragged` `NSEvent` from `NSEvent.mouseLocation` converted to the main window's coordinate space (needed because `eframe` runs `App::ui()` on `RedrawRequested`).
  - Never mutate/hide `NSWindow` re-entrantly inside dragging delegate callbacks.

### 5.3 Windows Backend (`src/platform/windows/drag.rs`, `src/platform/windows/mod.rs`)
- Use existing `windows` + `windows-sys` crates (no new dependencies; add only required Win32 OLE/Shell COM features such as `Win32_System_Com`, `Win32_System_Ole`, `Win32_UI_Shell_Common`).
- Implement a lightweight COM `IDataObject` + `IEnumFORMATETC` (and `IDropSource`) offering:
  - In-memory formats first: `CF_UNICODETEXT` (and `CFSTR_INETURLW` for URLs; registered `"PNG"` + `CF_DIB` for images).
  - Virtual file formats next: `CFSTR_FILEDESCRIPTORW` (`FILEGROUPDESCRIPTORW` with `FD_FILESIZE` + `cFileName`) and `CFSTR_FILECONTENTS` (lazily returning an in-memory `IStream` via `SHCreateMemStream` on `TYMED_ISTREAM` when `GetData` is invoked).
- Invoke `DoDragDrop(data_object, drop_source, DROPEFFECT_COPY, &mut effect)` on the UI thread (ensure OLE is initialized via `OleInitialize` if not already initialized by `winit`).
- Set `NATIVE_DRAG_ACTIVE` around the modal `DoDragDrop` call and clear it immediately on return.
- **Post-modal `egui` pointer reconciliation:** Because `DoDragDrop` consumes `WM_LBUTTONUP` inside its nested modal message loop, `App` must clear/reset any stale drag/pointer state after `start_native_drag` returns so `egui` does not think the mouse button is still held down.

### 5.4 Linux Backend (`src/platform/linux.rs`)
- Keep 100% safe Rust.
- Return `false` from `native_drag_supported()`, `false` from `is_native_drag_active()`, and `Ok(DragOutcome::Unsupported)` from `start_native_drag(...)`.
- Documented reason: Wayland `wl_data_device.start_drag` requires the compositor's `wl_pointer.button` serial, which `winit` does not expose; X11 XDND is deferred to a future phase.

---

## 6. UI & Event-Loop Integration (`src/app/`)

- **Card interaction (`src/app/card_view.rs`, `src/app/history_view.rs`):**
  - When `platform::native_drag_supported()` is `true` and `item.kind != ItemKind::Secret`, give history cards `egui::Sense::click_and_drag()` (keeping `Sense::click()` for secrets and unsupported platforms).
  - Trigger a `ItemAction::StartDrag(item.id)` only once the primary pointer is dragged past a clear movement threshold (e.g., `drag_delta.length() >= 6.0` or pointer dragged outside a small deadzone) so clicks, double-clicks, and scrolling are unaffected.
  - Dispatch `start_native_drag` from `src/app/mod.rs` (where `Database` is available to load `image_data` on demand for `ItemKind::Image`).
- **Focus & `hide_on_blur` (`src/app/mod.rs`):**
  - In `handle_app_activation`, treat `platform::is_native_drag_active()` as `is_dragging_or_moving = true` in `should_hide_on_blur(...)`.
  - When a drag finishes, refresh `self.window_state.last_drag_or_move_instant = Some(Instant::now())` and `last_show_instant` grace window so the window reliably stays visible even if the drop target activated on drop.
- **System clipboard untouched:** Starting or completing a drag must never write to the system clipboard or trigger `monitor.rs` capture.

---

## 7. Security & Privacy Invariants

- **Never drag `ItemKind::Secret`:** Secrets must not leave the encrypted vault via drag-and-drop in v1 (neither as text nor as files).
- **Zero temp files on disk:** Both macOS (`NSFilePromiseProvider`) and Windows (`CFSTR_FILEDESCRIPTORW` + `CFSTR_FILECONTENTS` via `IStream`) materialize bytes strictly in memory and write to disk only at the destination chosen by the user on drop.
- **Strict URL validation:** Only `http`/`https` URLs with a non-empty host (`parsed_url()`) may produce `.webloc` / `.url` bookmarks or URL pasteboard types (blocks `file://`, `javascript:`, `ms-msdt:`, and INI/XML injection).
- **Image decoding bounds:** Image drag payload loading reuses existing PNG header dimension (`<= 40 MP`) and memory-allocation caps before constructing `CF_DIB` or preview images.
- **No content in logs or toasts:** Never log clipboard content, URLs, or full destination paths in release builds.
- **Copy-only semantics:** Drag sessions advertise `COPY` only (never `MOVE` or `DELETE`); dropping an entry never deletes or modifies the history record.

---

## 8. Acceptance Criteria

1. Dragging a `Text`, `Code`, `Color`, `Url`, or `Image` entry onto the Desktop or a folder (macOS Finder / Windows File Explorer) creates a file with the expected timestamped filename, extension, and exact byte content.
2. Dragging a `Code` entry creates a file with the detected language extension (e.g., `.rs`, `.py`, `.json`).
3. Dragging a `Url` entry onto the Desktop/folder creates a working `.webloc` (macOS) or `.url` (Windows) bookmark; dragging it into a browser address bar or text field pastes the URL.
4. Dragging a `Text` or `Code` entry into a text editor, terminal, or browser input pastes the exact UTF-8 text without creating any file on disk.
5. Dragging an `Image` entry onto the Desktop creates a `.png` file; dragging it into an image-accepting app pastes/inserts the image.
6. `Secret` entries cannot be dragged (even when temporarily revealed).
7. Cancelling a drag (e.g., pressing `Esc` or releasing over a non-accepting area) writes no file and shows no error.
8. CipherClipboard stays visible during and after the drag (both on drop and on cancel), even when `hide_on_blur` or `hide_on_copy` is enabled.
9. Single-click selection, double-click copy/paste, right-click context menus, and list scrolling continue to work normally.
10. Dragging does not alter the system clipboard or create duplicate history entries.
11. On Linux, the app compiles and runs cleanly with `native_drag_supported() == false` and no UI regressions.

---

## 9. Test Plan

- **Platform-neutral unit tests (run on Linux, macOS, Windows CI):**
  - Filename and extension generation for every `ItemKind` and `CodeLanguage`.
  - `.webloc` XML escaping (special characters `&`, `<`, `>`, `"`, `'`) and `.url` INI formatting + rejection of non-`http(s)` schemes and CR/LF/NUL characters.
  - `Secret` entries rejected by payload builder and UI drag eligibility helper.
  - `should_hide_on_blur` suppression while `is_native_drag_active` is `true`.
- **Platform unit tests:**
  - Windows: `FILEGROUPDESCRIPTORW` struct layout/size, UTF-16 filename encoding/truncation bounds, `CF_DIB` conversion from PNG, and `IDataObject` `QueryGetData`/`GetData` format matching.
  - macOS: UTI/pasteboard type ordering helper (in-memory types precede file-promise types) and main-thread guard behavior off the main thread.
- **Manual platform smoke tests (macOS & Windows):**
  - Drop each supported `ItemKind` onto Desktop and a Finder/Explorer folder; verify file creation, contents, and clickable `.webloc`/`.url` bookmark.
  - Drop `Text`/`Code`/`Url` into a plain text editor (TextEdit/Notepad), IDE (VS Code), browser `<textarea>`, and chat app.
  - Drop `Image` into Desktop and an image-accepting app (Preview/Paint/browser).
  - Verify `Secret` cards do not initiate a drag.
  - Verify `Esc` / cancel creates zero files and leaves mouse/pointer state clean in `egui`.
  - Verify `hide_on_blur = true` keeps the window open during and after drop.

---

## 10. Non-Goals (v1)

- Linux X11 (XDND) and Wayland (`wl_data_device.start_drag`) support.
- Dragging `ItemKind::Secret` entries.
- Modifier-key overrides (e.g., Option/Alt-drag to force text-only vs. file-only).
- Multi-item selection and multi-entry drag.
- Inbound drag-and-drop (dropping external files *into* CipherClipboard).
- Dragging transformed/prettified output instead of the original stored entry.
