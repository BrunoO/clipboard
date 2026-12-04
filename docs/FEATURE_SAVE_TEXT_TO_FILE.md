# Save Clipboard Text to File — Feature Specification

**Status:** Superseded as a standalone feature by [Outbound Drag-and-Drop](FEATURE_DRAG_AND_DROP.md).
**Scope:** Save the text content of a history entry directly to a user-selected file.
**Platforms:** Windows, macOS, and Linux, using the existing native file-dialog dependency.

> **Product decision:** The implemented drag-and-drop flow covers the core use case of
> creating a file from a history entry by dropping it onto the Desktop or a folder. It
> uses a generated filename and does not provide a Save dialog or editable filename.
> Do not implement this separate action unless an explicit Save-dialog workflow is
> requested; the detailed requirements below are retained as design history.

## 1. Problem and Goal

Users sometimes copy a useful passage—especially a code snippet—with the intention of keeping it
in a file. Today they must switch to another application, paste the content, and save it there.

Add a **Save to File…** action to eligible clipboard-history entries. The user should be able to
choose a destination and filename without opening another application or changing the system
clipboard.

## 2. User Experience

- The action is available from the entry’s `⋯` menu, alongside the existing copy and delete actions.
- Selecting **Save to File…** opens the platform’s native Save dialog.
- The dialog starts in the Downloads folder when available; otherwise use the platform’s usual
  user-facing documents/home location. Do not silently save into CipherClipboard’s application
  data directory.
- Suggest a descriptive, timestamped filename, such as
  `clipboard-snippet-20261201-143015.rs`.
  - For recognized code, suggest the detected language’s conventional extension.
  - For other eligible text, suggest `.txt`.
  - The suggestion is editable. Preserve a filename or extension the user enters.
- Offer an appropriate file-type filter when known; filters are advisory, not a restriction on
  the chosen filename.
- Respect the native dialog’s overwrite confirmation. If the user cancels, make no changes and
  show no success message.
- After a successful save, show a brief toast such as **Saved snippet.rs**. On failure, show a
  clear error toast without including clipboard content.
- Opening or dismissing the native dialog must not cause the app to hide before the result toast
  can be seen. Follow the existing file-dialog focus-grace handling.

The action writes the entry’s original content as UTF-8. It does not apply transformations, strip
formatting, trim whitespace, or change line endings.

## 3. Supported Entries

- **Supported:** Text, Code, URL, and Color entries. These are stored as text and can all be saved
  as ordinary text files. For v1, non-Code entries use a `.txt` suggestion.
- **Not supported:** Images. Image export is a separate feature with different file formats and
  encoding requirements.
- **Not supported in v1:** Secrets. A saved file is outside the encrypted history database and
  may be plaintext. Do not offer this action for a Secret entry, including one whose content is
  currently revealed.

Saving an entry means saving the original captured content, not its rendered preview, annotation,
or transformed output.

## 4. File Naming and Content

- Derive the suggested code extension from the detected code language using the application’s
  existing language mapping (for example, Rust → `rs`, Python → `py`, JSON → `json`).
- Use a timestamp in the suggested basename so repeated saves are less likely to collide.
- Do not derive a filename from clipboard text, source paths, or annotations. This avoids
  surprising names and unnecessary disclosure of copied data.
- Write the exact string content encoded as UTF-8. A successful save must preserve all characters,
  whitespace, and trailing newlines.
- Do not put clipboard content in logs, error messages, or success toasts. A success toast may
  display only the saved basename.

## 5. Architecture and Implementation Requirements

- Add an item action to the existing per-entry action flow in `src/app/history_view.rs`.
- Keep file-dialog and file-writing behavior in the application layer, following the existing
  backup export pattern in `src/app/mod.rs`.
- Reuse the existing `rfd` dependency and native Save dialog; do not add a dependency or introduce
  OS-specific code for this feature.
- Keep the action unavailable for `ItemKind::Image` and `ItemKind::Secret`.
- Write only after the user selects a destination. Do not change the clipboard, history database,
  annotations, or source entry.
- Report filesystem errors to the user. Do not log the content; avoid logging the full destination
  path.
- Clipboard text capture is already bounded by the monitor’s text-size limit. The save operation
  should not add an unbounded copy or retain another content buffer longer than necessary.
- Add no database schema, migration, persistence, settings, or background-worker changes in v1.

## 6. Privacy and Safety

- Treat saving as an explicit user export from the encrypted vault to a normal user-selected file.
  The resulting file is not protected by CipherClipboard’s database encryption.
- Never save Secret entries in v1. Do not reveal them, bypass masking, or add a confirmation that
  implicitly enables their export.
- Never log clipboard contents or include them in diagnostics.
- Do not execute, open, or otherwise interpret the saved file.
- Do not overwrite a file without the native dialog’s normal confirmation behavior.
- If the dialog is cancelled or writing fails, leave the history entry and clipboard unchanged.

## 7. Acceptance Criteria

1. A Text or Code entry offers **Save to File…** from its `⋯` menu.
2. URL and Color entries can also be saved as plain text; their suggested extension is `.txt`.
3. Image and Secret entries do not offer the action.
4. The Save dialog opens with a useful suggested filename and destination, and the user can edit
   both.
5. Saving writes the entry’s original content exactly as UTF-8, including leading/trailing
   whitespace and newlines.
6. Saving does not alter the clipboard, database, or history entry.
7. Canceling the dialog writes no file and shows no success toast.
8. A successful save displays a concise confirmation without exposing clipboard content or the
   full destination path.
9. A write failure displays an actionable error and does not claim success.
10. Existing files are subject to the native dialog’s overwrite confirmation.
11. The app remains available after the dialog closes, and the result toast remains visible despite
    the app’s hide-on-blur behavior.
12. No clipboard content is written to application logs or diagnostics.

## 8. Test Plan

- **Unit tests:** Verify writing exact UTF-8 content to a temporary path, including blank content,
  Unicode, trailing newline, and whitespace preservation.
- **Unit tests:** Verify the suggested extension and filename behavior for each supported code
  language and for ordinary text kinds.
- **UI/action tests:** Verify that supported textual kinds expose the save action and Image/Secret
  kinds do not.
- **Error-path tests:** Verify a failed write reports failure without modifying the entry or
  clipboard.
- **Manual platform checks:** On Windows, macOS, and Linux, test dialog opening, filename editing,
  cancellation, overwrite confirmation, successful save, write failure where practical, and
  hide-on-blur/toast behavior.
- **Privacy check:** Confirm that neither clipboard content nor the full saved path is added to
  logs.

## 9. Non-Goals

- Saving images or exporting rendered/prettified/transformed content.
- Saving Secrets, encrypting exported files, or changing their filesystem permissions.
- Choosing a destination automatically without showing a Save dialog.
- Remembering a per-user export folder or adding export settings.
- Adding a keyboard shortcut in v1.
- Adding file export to the system clipboard or changing clipboard-monitor behavior.
