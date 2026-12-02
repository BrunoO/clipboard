# File Clipboard History — First-Version Specification

**Status:** Implemented (v1 — macOS & Windows; Linux deferred; zero filesystem probing; filenames-only card preview without full-path reveal UI)
**Scope:** Capture and replay ordinary copied filesystem references; do not copy or archive file contents.

## 1. Problem and Goal

When a user copies one or more files or folders in Finder, File Explorer, or a supported Linux file manager, CipherClipboard should add one **Files** item to history. Choosing that item should put the same references back on the OS clipboard, so the user can paste the files again into a compatible destination.

The history entry preserves references to the original files, not snapshots of their contents. This is the behavior users expect from a clipboard manager such as Ditto for ordinary copied files.

## 2. User Experience

- One OS file-copy operation creates one history item. A multi-file copy remains a single item and preserves the original item order.
- The history card is identified as **Files** and shows filenames, a folder indicator where applicable, and the total item count. For long lists, show a short preview plus “and N more.”
- Do not show absolute paths in the default card preview. The item details may expose the stored paths so users can distinguish files with the same name.
- The item’s **Copy** action restores the references to the system clipboard. The user can then paste them with the target application’s normal shortcut.
- Where an existing history action pastes directly, it first restores the file references and then uses the existing paste/focus flow. Respect the existing auto-paste and hide-on-copy settings; do not introduce a separate file-specific setting.
- Replaying an item always means **copy**, never move or delete. Do not restore cut/move markers.
- Use a file-specific success message (for example, “Copied 3 file references to clipboard”). Do not imply the files themselves were copied into CipherClipboard.

## 3. Supported Clipboard Data

Read and write the native copied-files representation through a platform abstraction:

| Platform | First-version input/output |
| --- | --- |
| Windows | Existing filesystem paths from `CF_HDROP`. |
| macOS | File URLs from `NSPasteboard`’s file-URL representation. |
| Linux | `file://` entries from `text/uri-list`; support desktop-specific copy metadata only as needed to safely identify ordinary file lists. |

Accept file and folder references. Convert them into a platform-neutral, ordered list of canonical `file://` URLs for storage, and convert that list back to the platform’s native representation when replaying it. Preserve duplicates and order.

Only accept valid filesystem file references. Reject non-file URI schemes, malformed entries, and oversized lists as a whole—never silently truncate a list. Do not fall through and capture a rejected file-list payload as plain text.

### Clipboard precedence

When the clipboard contains a recognized native file list, capture it as a **Files** item instead of separately capturing textual path/URI representations of the same copy. Otherwise, retain the existing text and image capture behavior. A file copied from a file manager is a file reference even if its extension is an image; image pixels copied from an image editor remain an image item.

## 4. Persistence and Data Model

- Add `ItemKind::Files`.
- Store the ordered canonical URL list in the existing encrypted `content` field using a versioned, unambiguous serialization format (for example, a JSON array). Do not add a new plaintext sidecar or a filesystem cache.
- Keep the database encrypted under the existing SQLCipher configuration. Existing annotations, pinning, pruning, and clear-history behavior should continue to apply to file items.
- Include file items in existing database backup/restore behavior. Ensure the item kind and serialized payload round-trip without reordering or losing entries.
- Apply explicit limits before allocation or persistence: at most **1,024 references** and **1 MiB of serialized URL data per clipboard operation**. If either limit is exceeded, skip the file item entirely.
- Repeated identical file lists should follow the existing duplicate-history behavior rather than creating unbounded identical entries.

## 5. Explicit Non-Goals

The first version does **not**:

- Copy, snapshot, hash, inspect, thumbnail, preview, or otherwise read file contents or file metadata.
- Guarantee a reference will remain usable after the original file is moved, deleted, unmounted, or made inaccessible.
- Support macOS file promises, Windows virtual-file formats such as `CFSTR_FILEDESCRIPTOR` / `CFSTR_FILECONTENTS`, non-file URI objects, or other lazily generated content.
- Preserve cut/move semantics. Replaying a history item must never delete or move the original.
- Add file items to Paste Next / Paste Stack.
- Open files from the history item.

If an original reference is stale, CipherClipboard may still restore it to the clipboard; the target application/OS determines whether it can paste it. Do not access the path merely to test whether it still exists.

## 6. Platform and Architecture Requirements

- Keep OS-specific clipboard decoding/encoding in `src/platform/{windows,macos,linux}.rs`, exposed through an OS-agnostic API in `src/platform/mod.rs`.
- Keep all platform `#[cfg]` branches within `src/platform/`. Keep `unsafe` FFI confined to the existing macOS and Windows backend files; keep the façade and Linux implementation safe Rust.
- The current monitor uses `arboard` for text and image reads. File-list support must not assume those methods expose native file references; add platform-native file-list access where required.
- Integrate detection with the existing monitor so it runs only when the clipboard changes where a change token is available, handles transient clipboard contention using the existing retry behavior, and does not start another polling thread.
- Add a matching native write path for replay. Do not stringify file URLs and write them as ordinary text.
- Handle clipboard read/write failures without claiming success. Do not log paths, filenames, or raw clipboard payloads.

## 7. Privacy and Safety

- File paths and names can reveal usernames, projects, customers, and other sensitive information. Store them only in the encrypted database; never emit them to logs or diagnostics.
- Display filenames by default; require an intentional details view to reveal absolute paths.
- Parse and validate file URLs before storing or restoring them. Only accept the `file` scheme; do not open URLs, launch processes, or access the referenced files.
- Apply entry-count and byte-size limits before building large UI or database values. Reject an entire invalid/oversized list rather than replaying a partial selection.
- Do not alter clipboard concealment handling for text/secrets. A Files item is not a secret item, but its contents still must not be logged.

## 8. Acceptance Criteria

1. Copying one ordinary file in each supported platform’s file manager produces one Files history item; copying a folder does the same.
2. Copying several files together produces one Files item that preserves the complete list, order, and duplicates.
3. Copying a path as text continues to produce a text item, not a Files item.
4. Copying image pixels continues to produce an image item; copying an image file in a file manager produces a Files item.
5. A Files item displays an understandable filename/count summary without exposing absolute paths in the default card.
6. **Copy** on a Files item restores a native file list. Pasting from the system clipboard into the platform’s file manager creates/uses the referenced files as an ordinary copy operation.
7. The existing direct-paste action, where available, restores the native file list before invoking the existing paste flow and respects existing focus/auto-paste safeguards.
8. Replaying a file item never moves or deletes its source, even if the original clipboard operation involved cut semantics.
9. CipherClipboard does not read file bytes or probe path existence while capturing, displaying, persisting, or replaying a file item.
10. Non-file URIs, malformed entries, and lists over either configured limit are not partially captured or replayed and are not misclassified as text.
11. Paths and filenames do not appear in release logs. File items persist encrypted, survive restart, and round-trip through supported backups.
12. Deleting or clearing a history item removes only the history record; it never deletes or modifies a referenced file.

## 9. Test Plan

- **Platform-neutral unit tests:** canonical URL parsing/serialization, order and duplicate preservation, rejection of non-file schemes and malformed values, and both size limits.
- **Monitor tests:** file-list precedence over accompanying text representations, unchanged-list deduplication, ordinary path text remaining text, and no partial capture on invalid/oversized data.
- **Database/UI tests:** Files item persistence, backup round-trip, kind rendering, list summary, and copy-action dispatch.
- **Platform tests:** native file-list read/write helpers where testable without a desktop session.
- **Manual release smoke tests:** On macOS Finder, Windows File Explorer, and Linux X11/Wayland file managers where available, copy one file, a folder, and a multi-selection; select the history item; paste it into a destination folder; verify the correct references are pasted as copies. Separately copy a path string and image pixels to verify existing behavior remains unchanged.

## 10. Repository Evidence and Open Questions

Current implementation evidence:

- `src/monitor.rs` reads only text and image payloads through `arboard`.
- `src/db.rs` has no Files item kind; the history database is already encrypted.
- `src/app/history_view.rs` dispatches existing text/image actions, and `src/app/mod.rs` writes those formats through the clipboard writer.
- `docs/windows/WINDOWS_TESTING.md` currently says “file paths” are captured; implementation and future checklist wording should distinguish a path copied as text from a file copied in Explorer.

Open implementation detail: confirm the exact native file-list type/serialization available from each supported Linux clipboard backend (X11 and Wayland), and exercise it on a live desktop. Linux has not yet been tested in real-world use according to the README.
