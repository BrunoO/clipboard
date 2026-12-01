# Shell History Import — First-Version Specification

**Status:** Draft
**Scope:** Detect common shell-history files, let the user choose a source, review its commands, and add only selected commands as pinned history items.

## 1. Problem and Goal

Shell history is a useful record of past work, but it is chronological and noisy: useful commands sit among one-offs, typos, and repeated experiments. Users may want to promote a few complex or hard-to-remember commands into CipherClipboard’s durable, searchable pinned list.

The feature should make that curation easy without requiring users to know shell history filenames or formats. CipherClipboard should automatically find common history files, offer a file browser when it cannot find the user’s history, and show a review step before importing anything.

This is a **curation workflow**, not a replacement for a terminal’s history search or a general shell-history archive.

## 2. Product Decisions

- **Detection is automatic; import is not.** Opening the import flow may discover and list common history files. It must not import or pin commands until the user chooses a source, reviews the preview, selects commands, and confirms.
- **Selected commands are pinned.** Unselected commands are not added as unpinned history.
- **Use the existing pinned history for v1.** Store selected command text as existing Text/Code history items, retaining normal search, annotations, copy, and pin behavior. Do not add a separate command library or command-execution feature.
- **Never execute commands.** Importing, previewing, copying, or selecting a command must not invoke a shell or run the command.
- **Read source files only.** Never modify, truncate, clear, or rewrite shell-history files.

## 3. User Flow

1. The user chooses **Import Shell History** from History or the Pinned view.
2. CipherClipboard checks common locations and displays detected sources by shell name, file path, and basic file metadata such as size. If no source is detected, explain that custom history locations are possible and offer **Browse…**.
3. The user selects one detected source or chooses a file with **Browse…**. Do not combine several sources automatically; the user can repeat the flow for another shell.
4. CipherClipboard parses the file and opens a preview. Show commands as read-only rows with available timestamp, duplicate count, and a sensitive-content warning.
5. The user searches, filters, and checks the commands to keep. Start with **no commands selected**. Provide explicit actions such as **Select visible** and **Select newest 50**; always show the selected count.
6. On confirmation, add only selected commands as pinned history items. Report how many were added, promoted from existing unpinned entries, already pinned, or skipped.

If parsing fails or the source changes while being read, show an actionable error and do not import partial results.

## 4. Automatic Source Detection

Detection checks standard locations for the current user, using known environment paths when available. It must be bounded and non-recursive: do not search the whole disk, other users’ home directories, mounted volumes, or shell configuration trees.

| Shell / format | Common candidate locations |
| --- | --- |
| Bash | `$HISTFILE` if available to the app; otherwise `~/.bash_history`. |
| Zsh | `$HISTFILE` if available; `$ZDOTDIR/.zsh_history` when `ZDOTDIR` is available; otherwise `~/.zsh_history`. Optionally recognize the common `~/.zhistory` fallback. |
| Fish | `${XDG_DATA_HOME:-~/.local/share}/fish/fish_history`. If the directory contains fish session history files, list those as separate candidates rather than merging them without review. |
| PowerShell / PSReadLine | Windows: `%APPDATA%/Microsoft/Windows/PowerShell/PSReadLine/*_history.txt`. Other platforms: `${XDG_DATA_HOME:-~/.local/share}/powershell/PSReadLine/*_history.txt`. Prefer `ConsoleHost_history.txt` when present. |

Discovery only checks candidate paths and basic file metadata. Read and parse contents only after the user picks a source in the importer. Do not execute shell startup files to discover custom `HISTFILE` values; a desktop app may not inherit shell variables, and startup files are executable user configuration.

When there are multiple candidates, show them as a short list with shell/host labels and paths, so the user can choose the relevant history. **Browse…** must allow selecting a custom history file. For a browsed file, auto-detect the parser where possible and allow choosing among supported parsers if detection is ambiguous. An unknown format must not be silently treated as a supported shell format.

### Initial parser support

The first release should support Bash, Zsh, Fish, and PowerShell/PSReadLine, covering common shells across macOS, Windows, and Linux. Add other shells only with fixtures and an explicit format parser.

- Bash may contain optional timestamp marker lines and multiline commands.
- Zsh may use basic or extended history; extended entries encode start time and duration.
- Fish uses a structured history format and can have separate session files.
- PSReadLine history is host-specific; preserve multiline commands according to the supported file format. PowerShell may filter some sensitive entries, but that filtering is not a guarantee that the file contains no secrets.
- If an entry contains invalid UTF-8 bytes, skip that entry rather than importing a lossy replacement. Keep other valid entries available and show a count of skipped entries; do not modify the source file.

If a selected file does not match the chosen parser, explain the mismatch and offer a different supported parser or cancellation. Do not fall back to executing a shell to interpret it.

## 5. Preview and Selection

- Preserve command text and meaningful whitespace. Normalize only file-format line endings and parser-specific escapes needed to recover the original command.
- Treat a multiline command as one selectable item.
- Collapse exact duplicate command text in the preview into one row, with an occurrence count and newest timestamp when the source provides timestamps. Do not trim or normalize command syntax to manufacture matches.
- Provide text search and basic filters such as **All**, **Recent**, **Repeated**, and **Potentially sensitive**. Sort by recency when source timestamps exist; otherwise preserve file order and label it as such.
- Do not select any commands by default. “Select all” actions must be explicit, scoped to the current filter, and display their count before confirmation.
- Limit the number of commands committed in a single import batch (proposed v1 cap: **500**). If the user selects more, explain the limit and let them import another batch. Never silently truncate a selection.
- Bound source-file size, parsed entry count, individual command size, and preview allocations. On exceeding a limit, stop with a clear message; do not import a partial or truncated command.

## 6. Persistence and Pinning

- Persist each selected command as one existing Text/Code history record and set `is_pinned = true`.
- Use one dedicated database import operation/transaction for the selected batch. Do not implement pinning as a sequence of non-transactional inserts followed by toggles.
- Exact matches already in history should be promoted to pinned rather than duplicated. Preserve existing labels and notes. Already-pinned matches count as unchanged.
- Existing secret detection may flag some imported command strings. Flag such rows in the preview and leave them unselected by default; pinning a secret-like command requires explicit user selection and confirmation. Do not convert a warning into an automatic pin.
- v1 does not introduce a new `Command` item kind, a separate command tab, shell metadata columns, or command execution. Whether to retain source shell/original execution time as persistent metadata is deferred. Do not fabricate execution timestamps when a history format has none.
- Pinned imported commands follow existing pin semantics: they are protected from automatic pruning and ordinary **Clear All**. The final confirmation must disclose how many durable pinned items will be added.

## 7. Privacy and Safety

Shell history can contain credentials, tokens, private URLs, hostnames, and sensitive filesystem paths. Some shells attempt to exclude sensitive commands, but that behavior is configurable and incomplete.

- Never import or pin automatically, and never write commands to logs, telemetry, crash messages, or debug output.
- Do not inspect shell runtime state, command output, shell configuration, or referenced files. Well-known process environment variables may be used only to resolve standard history-file paths; read and parse only the history file the user chooses.
- Preview potentially sensitive commands with a clear warning and a safe default (unselected). Redaction may assist recognition, but must not silently alter the command that would be saved.
- Do not send history contents to a network service or use them to populate external AI services.
- Keep imported command text in the existing encrypted database. Deleting a history item affects only CipherClipboard’s record.

## 8. Acceptance Criteria

1. On a fresh install with a common history file, the importer detects and lists it without importing any commands.
2. If no candidate is detected—or the user uses a custom location—**Browse…** lets them choose a file and select a supported parser.
3. When multiple supported history files exist, each is individually identified and selectable; the importer never merges or imports all of them silently.
4. Bash, Zsh, Fish, and PSReadLine fixtures parse into correct command entries, including supported multiline and timestamp formats.
5. Opening a preview does not write to the database. Cancelling leaves the database and source files unchanged.
6. The user can search and select a subset; no entries are selected by default; selected counts and the batch cap are visible before commit.
7. Duplicate commands in the source are represented once in the preview with a count. Selecting a command already in history promotes it without duplication and preserves annotations.
8. Only selected commands are added, and all newly imported entries are pinned.
9. Potentially sensitive commands are visibly flagged, unselected by default, and never logged.
10. Importing does not execute commands, modify shell files, invoke shell startup files, or change the OS clipboard.
11. Invalid-encoding entries are skipped with a warning while other valid entries remain selectable. Malformed files and over-limit imports fail safely without partial database changes.
12. Imported pinned items appear in the existing pinned view, can be searched and copied, survive pruning and ordinary **Clear All**, and can still be deleted individually.

## 9. Test Plan

- Parser fixtures for each supported shell: empty file, normal entries, duplicates, timestamps, multiline commands, unusual quoting/escapes, invalid-encoding entries being skipped, and malformed records.
- Detection tests for default paths, environment-based candidates, multiple fish sessions, missing files, unreadable files, and custom file selection.
- Preview tests for no default selection, scoped “select visible,” occurrence counts, sensitive warnings, size/entry limits, and the 500-item batch cap.
- Database tests for atomic batch insertion, exact-match promotion, annotation preservation, no duplicate rows, and all imported rows pinned.
- Privacy tests verifying that command content does not appear in logs and that cancel/failure leaves source files untouched.
- Manual tests on macOS, Windows, and Linux: detect the installed shell’s default file, browse to a custom file, select a small subset from a large history, and copy a selected command without executing it.

## 10. Repository Fit and References

Current code already has per-item pinning, a pinned filter, annotations, encrypted storage, and a native file-picker dependency. Pinning protects items from pruning and ordinary clear operations (`src/db.rs`); history item actions are currently single-item actions (`src/app/mod.rs`, `src/app/history_view.rs`). `Database::insert` classifies text and carries existing pin state through deduplication, but a dedicated pinned batch-import path is needed for the behavior above.

External format/product references:

- [Bash history facilities](https://www.gnu.org/software/bash/manual/html_node/Bash-History-Facilities.html)
- [Zsh history options](https://zsh.sourceforge.io/Doc/Release/Options.html#History)
- [Fish history command and file location](https://fishshell.com/docs/current/cmds/history.html)
- [PowerShell PSReadLine history location and filtering](https://learn.microsoft.com/en-us/powershell/module/psreadline/about/about_psreadline?view=powershell-7.6)
- [Atuin importing existing shell history](https://docs.atuin.sh/latest/reference/import/)
- [Pet command snippet manager and saving a command from history](https://github.com/knqyf263/pet)

### Open questions for implementation planning

1. Should import require one source file per batch, as specified here, or allow selecting several files for a combined preview?
2. Should v1 remember that an item originated from a shell history file? The current history model has no source field.
3. Is a 500-command per-batch cap appropriate, or should the cap be lower/higher after UX testing?
