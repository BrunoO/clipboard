# Changelog

All notable user-facing changes to **CipherClipboard** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres (loosely) to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

### Changed

### Fixed

## [1.3.0] - 2027-01-01

### Added

- **Cursor-positioned window summoning (macOS & Windows):** The history window now opens next to your pointer — on the monitor under it — when summoned with **Toggle Window** from a hidden state, instead of at its last position. Placement is clamped to the monitor's work area (never under the menu bar/Dock/taskbar, never off-screen), centers windows larger than the screen, and uses the window's current (possibly resized) dimensions. An already-visible window never jumps (tray Show and reopen-on-focus do not reposition). Turn it off in **Settings → General → Behavior → Open at cursor position** to keep the previous remembered-position behavior. Linux keeps the remembered position: Wayland does not expose the global cursor position to client apps.

### Changed

- **Dependencies:** Updated compatible crates in `Cargo.lock` (notably `jiff` 1.2, `rhai` 1.28.1, and the vendored `openssl-src` 4.1.1 on Windows) and upgraded `rqrr` to 0.12 (QR decoding; runtime QR tests pass). `zbus` 6 remains deferred: it removes the blocking API the Linux StatusNotifier tray is built on, so upgrading requires an async rewrite of that module.

### Fixed
- **Linux AZERTY `Ctrl+ù` global hotkey:** Quote-key bindings now resolve to the physical `ù` key on X11 via the keymap-aware listener instead of `global-hotkey`'s `apostrophe` keysym (which lands on the `4` key on AZERTY), and the Settings hotkey UI displays `ù` on AZERTY layouts.
- **Linux window recovery and Alt+Tab visibility:** The window stays visible and listed in the taskbar/window switcher on Linux. Dismiss-on-blur is disabled and hidden from Settings, dismiss actions no longer minimize or unmap the window (keeping it visible in Alt+Tab, including under XFCE), `--autostart` starts the window visible, window close quits cleanly, and hotkey summons plus second-instance launches reactivate the existing X11 window.
- **Linux tray-loss recovery and legacy settings migration:** If the `StatusNotifier` tray host disappears while the window is hidden, the window is shown again instead of remaining stranded; hidden `--autostart` is gated on the constructed tray actually being live; the SNI `WindowId` now reports the registered X11 window ID; and legacy Linux `hide_on_blur: true` settings persisted by older builds are migrated to `false` once.

## [1.2.0] - 2026-12-25

### Added
- **Formatted text preservation (macOS & Windows):** Copied text now also captures its RTF/HTML representations (capped at 2 MiB each, stored opaquely inside the encrypted vault) and re-publishes them on copy, so styled text, hyperlinks, and tables paste with their original formatting into rich-text apps while terminals and editors still receive plain text. Cards with stored formats show a subtle `Formatted` badge; formats are never stored for secret-classified items, `Shift+Enter` (Copy Raw) always stays plain, and the behavior can be switched off in **Settings → General → Behavior**. Paste Next/Form Mode and outbound drag-and-drop also carry RTF/HTML formats (concealed payloads always drop them), and Ditto `Ditto.db` imports preserve `Rich Text Format`/`HTML Format` payloads for text clips. Linux capture/copy remains plain-text as before.

### Changed
- **Calmer UI chrome:** Flattened the top brand accent to a single solid color, replaced repetitive per-card kind pills with quiet metadata (keeping stateful Secret, Form Mode, Paste Next, and warning badges), moved cipher implementation details out of the status bar, About, and Security subtitles into a status tooltip, and tightened empty-state copy.
- **Dependencies:** Updated compatible crates in `Cargo.lock`.

## [1.1.0] - 2026-12-18

### Added
- **Built-in image actions:** Image cards, Quick Look, and the Transform Workbench now offer one-click image actions—Downscale Retina 50%, Fit to Max 1280/800 px, Auto-Trim Borders, Presentation Frame, Flatten White/Dark, Rotate 90° CW/CCW, Flip Horizontal, Grayscale, Whiteboard B&W, Invert Colors, color-blindness simulation/daltonization presets, and **Copy as Base64 Data URI**—without overwriting the stored original.
- **Chained image Workbench steps:** Image stages in the Transform Workbench now chain built-in actions and custom Rhai image scripts with full Undo/Redo and timeline navigation that restore each staged raster snapshot, name, and toast. No-op actions report no changes without adding a step, failures surface inline, image actions/scripts are hidden after switching to a text/OCR stage, and **Copy as Base64 Data URI** pushes a text step and clears the staged image.
- **Quick Transform image actions and scripts:** The **Quick Transform** global shortcut setting now accepts either a built-in image action (`builtin:<id>`) or a custom image script (`script:<filename>`) for images and handles both image and text outputs (including Base64 data URIs).
- **Expanded built-in text transforms:** Added Extract URLs, URL Encode/Decode, List → SQL `IN`, Split to Lines, JSON Escape/Unescape, Unix Timestamp ↔ ISO-8601, Sentence case, PascalCase, SCREAMING_SNAKE_CASE, Sort JSON Keys, HTML Entities Encode/Decode, and SHA-256 Hash.
- **Quick Look transform menus:** Quick Look now exposes the **Transforms** menu for text, code, URL, and color items, plus an image scripts menu for images; image script menus are grouped by category in cards and Quick Look.
- **Accessibility and motion controls:** Added `Escape` dismissal to modal dialogs and Quick Look, visible keyboard focus rings on toggle switches, standardized 44 px dialog button/touch targets, and a **Reduce motion** setting in **Settings → Behavior**.
- **Workbench image preview & staging:** Opening an image in the **Transform Workbench** now displays the source image canvas alongside **Extract Text (OCR)**, and running a Rhai image script stages and previews the transformed result (**Transformed / Original** toggle and **Clear preview**) before copying or saving as a new history entry.

### Changed
- **Top-bar Workbench tab & leaner UI chrome:** Clicking the **Workbench** tab from History now loads the currently selected item instead of opening empty; removed the standalone lock icon on compact headers, the `ESC` pill from the search input and empty-state tips, and duplicate image stage labels/hints in Workbench.
- **Settings sidebar breakpoint and dialog sizing:** The Settings sidebar now switches to its compact layout below 480 px instead of 520 px, and dialog buttons use consistent 44 px sizing.
- **Background CPU efficiency:** Removed the unconditional hidden-window 100 ms repaint timer and reduced clipboard/search-highlight hot-path allocations, avoiding needless wakeups and large-text copies while minimized or processing clipboard text.
- **Documentation and starter cards:** Updated README, feature docs, and English/French starter cards for Workbench image chaining, built-in image actions/scripts, Quick Look transform menus, and Quick Transform image support.

### Fixed
- **Email addresses flagged as secrets:** Excluded standard `local@domain.tld` email addresses from the high-entropy secret heuristic in `src/secret.rs` while continuing to catch high-entropy passwords containing `@`.
- **Instant scroll-to-top on window reopen:** Snapped the History scroll offset directly to the top (`0.0`) when summoning a hidden window instead of triggering an animated `scroll_to_me` transition on Windows.
- **Quick Look overlay backdrop layering:** Moved the modal backdrop to `Order::Middle` with `.movable(false)` and pinned the Quick Look overlay modal (`movable(false)`) so the dimmed backdrop can no longer render on top of or block interaction with the `Space` Quick Look modal.
- **macOS Font family description:** Hid the Windows-only `Tahoma` mention from the **Settings → Appearance → Font family** description whenever `Tahoma` is not available on the current OS.
- **Workbench image history and copy/close behavior:** Image transform/script steps now appear in step history, chained actions operate on the current staged image, image stages remain active after image steps, and Workbench Copy/Copy & Close honor explicit close/keep-open behavior and only return to History after a successful copy with close requested.
- **Image action/script applicability and errors:** Image actions/scripts now use staged image dimensions for applicability (refreshed when the staged image changes), surface failures inline instead of as detached toasts, and are gated to image stages.
- **Quick Transform error and payload handling:** Quick Transform now resolves built-in image action IDs, handles text-producing image actions, validates PNG loading, and reports unavailable image scripts/configuration errors through localized messages.
- **Random key generation failure handling:** Cryptographic RNG failures now propagate as errors instead of panicking during key setup.
- **Log sanitization:** Release builds now redact filesystem paths and truncate oversized messages in `app.log` and stderr error output, while user-facing dialogs keep actionable detail.

## [1.0.0] - 2026-12-15

### Added
- **Font family selector & bundled Inter Medium:** Added a live **Font family** picker in **Settings → Appearance** (`System`, bundled `Inter Medium` 107 KB subset with tabular numerals and automatic system fallback for non-Latin scripts, and `Tahoma` on Windows for crisp 96-DPI rendering) with atomic icon-font reloading.
- **Font weight & Interface zoom (`90%–150%`, `Cmd/Ctrl + +/-/0`) with sharper Windows text rendering:** Added **Font weight** (`Auto`, `Regular`, `Semibold` — `Auto` automatically selects `Segoe UI Semibold` on standard-DPI Windows displays `≤ 125%` scaling such as 32" 1440p monitors) and **Interface zoom** (`90%–150%`, also adjustable via `Cmd/Ctrl++`, `Cmd/Ctrl+-`, `Cmd/Ctrl+0`) in **Settings → Appearance**, enabled Light-mode glyph stem-darkening gamma (`0.68`) + pixel-snapped stems on Windows, and deepened Light-mode secondary text contrast.
- **Automatic numerical statistics (`Sum`, `Avg`, `Min`, `Max`, `Median`, `Count`):** Cards containing numeric lists or spreadsheet tables now automatically compute cached statistics (supporting EN/FR decimal and thousands separators, NBSP/NNBSP, consistent currency symbols, percentages, and accounting negatives while rejecting dates, IPs, phones, leading-zero IDs, mixed currencies, and secrets). Full-mode History cards show compact clickable `Sum`, `Avg`, and `Count` pills (with `Min`/`Max`/`Median` in the hover tooltip); Split Preview / Quick Look shows the full 6-metric bar for numeric lists and per-column `Sum` / `Avg` summary footer rows in rendered tables. Clicking any pill copies the clean raw number (matching the input's decimal separator) to the clipboard.
- **Responsive Split Preview & `Space` Quick Look inspector:** Added a right-hand detail inspector on wider windows (`≥ 720 px`) and an on-demand Quick Look modal via `Space` (or `Cmd/Ctrl+Space` when typing in search) featuring full syntax-highlighted code with auto-prettified JSON (**Pretty / Raw** toggle) and a **Wrap** toggle, rendered TSV/CSV/Excel tables, zoomable screenshots with selectable OCR text, copyable secret reveal (`Reveal Secret` / `Hide Secret`), and quick action buttons.
- **Floating overlay toasts with 5-second lossless Delete Undo (`Cmd/Ctrl+Z`):** Replaced layout-shifting banner toasts with floating overlay pills and added one-click / `Cmd/Ctrl+Z` undo for deleted entries (restoring content, image bytes, OCR/QR metadata, pins, labels, and notes, and clearing the undo buffer on window hide, quit, or clear history).
- **Settings live search filter:** Added a quick-filter input in the Settings sidebar that narrows both categories and individual setting cards live as you type.
- **Ditto Database Import (`Ditto.db`):** Added **Settings → Vault & Security → Import from Ditto…** with a 2-step read-only preview & options modal (`Sticky & Grouped`, `Last 500`, `Last 2,000`, `All`) running on a named background worker. Imports text (`CF_UNICODETEXT` / `CF_TEXT` with Windows-1252 fallback), screenshots (`PNG` and `CF_DIB`/`CF_DIBV5` BMP converted to lossless PNG with `MAX_IMAGE_PIXELS` bounds), sticky pins, `QuickPasteText` labels, and nested group paths into Notes; tags entries with `via Ditto`; auto-masks detected secrets; triggers automatic background OCR/QR indexing for imported images; skips existing duplicates untouched; rejects older/incompatible Ditto schemas with a clear message; and warns before import when estimated unpinned size exceeds the configured storage budget.

### Changed
- **Stable 4-tab navigation & calmer card hierarchy:** Replaced dual Back/History buttons with a persistent 4-tab top navigation bar (**History**, **Workbench**, **Forge**, **Settings**), moved card actions into a floating hover/selected action bar with quiet metadata footers, moved **Scan QR** out of the image card header button row (keeping it in the `⋯` / right-click menu and Quick Look), added temporal date section dividers (`Today`, `Yesterday`, `Earlier this week`, `Earlier this month`, `Older`), placed **Pinned** second in the Full-mode filter bar while hiding zero-count type tabs, and tightened the typography scale (`15/13/11/10 px`).

### Fixed
- **Narrow split-pane card hover overflow and jitter:** Constrained card headers to exact clipped row bounds, switched kind-specific extra header buttons (`Extract text`, `Prettify`, `Raw`, `Open`) to compact icon-only buttons with tooltips on narrow columns, and clamped image thumbnail widths to the card column so hovering an image card in Split Preview never shifts cards off the left edge of the window or triggers OCR layout oscillation.
- **Workbench Find & Replace narrow-window layout:** Pinned the Close (`×`) button to the top-right corner of the Find/Replace bar at all window widths and cleanly stacked Find and Replace control strips below their respective inputs on narrow panes (`< 480 px`) so buttons never wrap awkwardly beneath the inputs.
- **Minimal Mode `⋯` button vertical alignment:** Matched the floating overflow pill's height and vertical alignment to the `Ctrl+1` shortcut badge so it sits centered on the row.
- **Rhai `fill_rect` image type guard:** Ensured `fill_rect` fails closed with an error if the first argument is not a `ScriptImage`.

## [0.9.5] - 2026-12-14

### Added
- **Transform Workbench Find & Replace (`Cmd/Ctrl+H`):** Added an inline Find & Replace bar to the Workbench output buffer with match-case (`Aa`) and special-token (`\n`, `\r`, `\t`, `\\`, `\u{XXXX}`) modes, `+ Special` quick-insert pickers on both fields, clickable auto-detected special/invisible character chips (`NBSP`, `NNBSP`, `Tab`, `CRLF`, `CR`, `ZWSP`, `ZWNJ`, `ZWJ`, `BOM`, `SHY`) with clean replacement suggestions, in-editor match highlighting, `Prev`/`Next` navigation, `Swap`, atomic **Replace** / **Replace All** steps in Undo/Redo history, and `Zeroizing` + masked-secret guards.
- **Form Mode for multiline text:** Queue an ordinary multi-line text entry as one value per line and paste the lines sequentially with **Paste Next**.
- **Open link in card overflow/context menu:** Added **Open** to the `⋯` and right-click menus on URL items so links remain one click away in Minimal Mode.

### Changed
- **1-row Minimal Mode cards with floating hover actions:** Compacted Minimal Mode across all item kinds (Links, Code, Colors, Secrets, Images, Files, and Text — omitting embedded color palettes, notes, extra action rows, and helper hints) into a single-row layout with floating `[👁]` / `[⋯]` pills that appear on hover or selection without adding vertical height.
- **French localization & documentation:** Clarified French Workbench terminology, restructured `README.md` with user-first installation, 4 thematic feature pillars, signature workflows, and collapsible transform reference, and documented the Windows `Windows.Media.Ocr` underscore recognition limitation.

### Fixed
- **Ultra-wide/tall image preview GPU crash (`wgpu` validation panic):** Downscaled decoded RGBA preview textures to `max_texture_side` (capped at `2048 px`) before uploading to the GPU so captures wider or taller than `8192 px` (for example `32,766 px` wide) never panic `Device::create_texture`, while keeping full lossless PNGs untouched in SQLCipher.
- **Microsoft Store (MSIX) crash dialog log path:** Resolved `app.log` through the MSIX-aware user-visible path helper in the Windows panic dialog so Microsoft Store installs report the real `LocalCache\Local\cipherclipboard\app.log` path instead of hardcoded `%LOCALAPPDATA%\cipherclipboard\app.log`.
- **AZERTY `Ctrl+1..9` quick-copy shortcuts:** Accepted optional `Shift` on `Cmd/Ctrl+1..9` quick-copy shortcuts so French AZERTY top-row digits work both shifted (`Ctrl+Shift+&`..`Ctrl+Shift+ç`) and unshifted without intercepting `AltGr` (`Ctrl+Alt`), and clarified in the Keyboard Shortcuts reference that in-app shortcuts require window focus.

## [0.9.0] - 2026-12-13

### Added
- **English and French localization:** Added embedded compile-time catalogs with OS locale detection and live language switching in **Settings → Appearance**. Localized the core UI, Settings, dialogs, hotkeys, Password Forge, Shell History Import, Transform Workbench, transform categories, Windows tray menu, and starter cards.
- **Identical re-copy badge (`• ✓ Identical`):** When a new clipboard copy is byte-for-byte identical to the latest entry (via OS clipboard change counters on macOS and Windows) or promotes an older history entry, CipherClipboard keeps history deduplicated and displays a green `• ✓ Identical` (or `×N`) badge on that card until a distinct new item is copied, making it immediately obvious whether a second copy matched or differed.
- **Rhai string & array toolbox helpers:** Registered `lines(s)`, `words(s)`, `join(arr, sep)`, `trimmed(s)`, `trim_start(s)`, `trim_end(s)`, `strip_prefix(s, prefix)`, `strip_suffix(s, suffix)`, and `repeat(s, n)` in the sandboxed Rhai scripting engine (all enforcing collection/string size caps) and updated the bundled Rhai script prompt.
- **Rhai image toolbox helpers:** Registered `resize_to_fit(max_w, max_h)`, `pad(px, r, g, b, a)`, `flatten(r, g, b)`, `auto_crop(tolerance)`, `fill_rect(x, y, w, h, r, g, b, a)`, `pixelate_rect(x, y, w, h, block)`, `sharpen(sigma, threshold)`, `round_corners(radius)`, and `get_pixel(x, y)` for custom Rhai image scripts and documented the full image API in `docs/RHAI_SCRIPT_PROMPT.md`.
- **Password Forge keyboard regeneration:** Added `Cmd/Ctrl+R` (and `Space` when not typing) to regenerate a fresh password or passphrase directly from the keyboard.

### Changed
- **Shell History Import search polish:** Upgraded the shell history picker search to multi-term AND + `"quoted phrase"` matching with match highlighting, shifted collapsed previews around matches, and a live match count inside the search bar; also updated the bundled **Keyboard Shortcuts** starter card with Transform Workbench and Password Forge shortcuts.
- **Dependencies:** Upgraded `rusqlite` to `0.44` (`libsqlite3-sys 0.41.0`, bundled `SQLCipher 4.21.0`) and refreshed compatible crates in `Cargo.lock`.
- **Password generator controls:** Made slider tracks visibly draggable, kept the value editor within the card, and wrapped controls when the window is narrow.
- **Icon buttons:** Centered icon-and-label alignment consistently while preserving normal button text sizing.

### Fixed
- **Narrow card header overlap:** Slimmed the card **Copy** button to icon-only below 680 px and automatically wrapped overflowing card header metadata (timestamp, `via <app>`, hidden-character alerts, and `✓ Identical` badges) onto a clean second strip below the header so metadata never overlaps action buttons and no information is hidden.
- **Password generator value clipping:** Reserved space for the editable slider value so it no longer overlaps the window edge or pushes settings controls out of the card.

## [0.8.1] - 2026-12-11

### Added
- **In-app Changelog in Settings → About:** Embedded `CHANGELOG.md` at compile time and rendered it as inline collapsible release sections (with the latest release expanded by default and styled section headings and inline code spans).
- **Native monospace fonts, live OS accent color, and window chrome sync:** Added native system monospace fonts (macOS SF Mono / Menlo, Windows Cascadia Mono / Consolas) for code and workbench views, synced the UI accent color with the live OS accent (with WCAG AA contrast enforcement), and aligned macOS/Windows 11 title bar chrome with the active theme.

### Fixed
- **Windows freeze after outbound drag-and-drop to a folder:** Prevented `drag_dispatched_for_press` from resetting before `egui` observes pointer release (`!pointer_down && !native_drag_active`), guarded `DoDragDrop` against re-entry when the physical left mouse button is already up (`GetAsyncKeyState(VK_LBUTTON)`), and dropped COM drag objects before `OleUninitialize()`. Previously, an immediate post-drop repaint could re-enter `DoDragDrop` before the synthetic `WM_LBUTTONUP` was processed, consuming it in an infinite modal loop.
- **Microsoft Store (MSIX) data paths in Settings:** Detected MSIX package identity via `GetCurrentPackageFamilyName` and resolved `%LOCALAPPDATA%` paths to `%LOCALAPPDATA%\Packages\<PackageFamilyName>\LocalCache\Local\...` in **Diagnostics & Logs**, **Custom Transform Scripts (Rhai)**, and **Open Folder** (while leaving non-Store Windows, macOS, and Linux installs unchanged).
- **Code language detection prose/Markdown false positives:** Strengthened language detectors (including requiring JS/TS declaration syntax) so ordinary prose and Markdown snippets are not misclassified as code.
- **Escape hotkey guard:** Prevented `Escape` from being accidentally bound as a global shortcut.

## [0.8.0] - 2026-12-10

### Added
- **DAX & Power Query (M) language detection and syntax highlighting:** Added dedicated detection and zero-dependency in-tree syntax highlighting (with WCAG AA contrast enforcement) for Power BI **DAX** (`.dax`, ```` ```dax ````) and **Power Query (M)** (`.pq`, ```` ```powerquery ````). Decoupled outbound drag-and-drop file extensions from `syntect` syntax names and moved the loose shell-operator fallback (`&&`, `||`, `>`) after programming-language detectors so DAX and Power Query snippets are not misclassified as Shell, TypeScript, or YAML.
- **Power BI offline transformations:** Added a **Power BI** transform category (available in the card menu, Transform Workbench, and Quick Transform settings, plus a one-click **Prettify** header button on DAX and Power Query cards) with **Format / Prettify DAX**, **Extract DAX Columns & Measures**, **Wrap as DAX `DEFINE` / `EVALUATE`**, **Format / Prettify Power Query**, **Sanitize Power Query Data Sources**, and **Extract Power Query Step Outline**, plus **Table → Power Query `#table`** under **Excel / Table**.
- **Table badge (`R×C`) on spreadsheet cards:** Text cards containing copied tables (from Google Sheets, Excel, SQL clients, or consistent CSV/TSV) now display an emerald **Table** badge with cached `rows×cols` dimensions (e.g. `• 3×2`) instead of a generic **Text** pill.
- **Reveal invisible & special characters (display-only) & hidden-character alert:** Added a 3-mode **Invisible & special characters** setting (`Off`, `Special & Invisibles`, `All Whitespace`) in **Settings → General → Appearance**, plus a quick **`¶`** cycle button in the History header toolbar (and `⋯` app menu in Minimal mode). Visually highlights tabs (`→`), line endings (`↵`, `[CRLF]`), trailing or all spaces (`·`), and hidden/control/non-standard characters (`[NBSP]`, `[ZWSP]`, `[BOM]`, `[SHY]`, `[RLO]` bidi overrides, `[ESC]`, `[NUL]`, etc.) across Text, Table, Code (preserving syntax highlighting), URL, and revealed Secret cards without ever modifying copied content or exposing masked secrets. Cards containing sneaky hidden/control characters also show a cached amber **`• ⚠ N hidden`** header alert (with a hover tooltip listing the detected character types) even when reveal mode is off.
- **Start at logon (Windows, macOS, Linux):** Added a per-user **Start at logon** toggle in **Settings → General → Window & Clipboard Behavior** that launches CipherClipboard quietly in the background (`--autostart`) when you sign in — no administrator privileges required. Uses per-user `HKCU\...\Run` on Windows (with `StartupApproved\Run` Task Manager override detection), `~/Library/LaunchAgents/com.cipherclipboard.app.plist` on macOS, and `$XDG_CONFIG_HOME/autostart/cipherclipboard.desktop` on Linux, plus an optional **Start at logon** checkbox in the Windows Inno Setup installer.

### Changed
- **Responsive OCR image card layout:** Image cards with extracted OCR text or QR payloads now use a side-by-side 2-column layout when horizontal space allows, placing wrapped multi-line OCR previews to the right of the thumbnail and scaling the character budget dynamically to the available pane width (up to 480 characters instead of a fixed 60-character single line), while preserving secret-OCR suppression and narrow-window stacked fallback.
- **Improved on-device OCR accuracy (macOS & Windows):** On macOS (Apple Vision), enabled automatic multi-language detection on macOS 13+ (`setAutomaticallyDetectsLanguage`) and removed the default small-text height floor (`setMinimumTextHeight: 0.0`) so French/non-English accents and small UI/table text are recognized reliably. On Windows (`Windows.Media.Ocr`), added dark-mode luminance inversion + 2× bicubic upscaling for small/low-DPI captures before OCR and switched to `OcrResult::Lines()` joined with `\n` to preserve line breaks.
- **Transform Workbench keyboard flow & catalog polish:** Added `Cmd/Ctrl+F` to focus the transform filter box, `Enter` in the filter box to run the top matching transform or script, `Cmd/Ctrl+Enter` to Copy & Close from anywhere in the Workbench, and multi-term search highlighting on filtered catalog transform and script names.
- **UI framework & icon font footprint:** Upgraded `eframe` and `egui_extras` to `0.38.0`, replaced `egui_material_icons` with in-tree subsetted Material Symbols Rounded fonts (`20.3 KB` total vs. `2.9 MB` previously) plus a regeneration script (`scripts/subset-material-icons.sh`), and updated compatible lockfile crates and SHA-pinned GitHub Actions.

### Fixed
- **Shell false positives on tables and prose:** Tightened the fallback shell-operator detector in `src/code.rs` to ignore tab-separated tables (such as transposed Excel/Google Sheets ranges) and require a plausible lowercase shell command token (after skipping leading `NAME=value` env assignments) plus a valid redirection target, preventing prose and UI menu paths like `Format > Mise en forme conditionnelle` or `Settings > General` from being misclassified as **Shell**.
- **Filter tab label wrapping:** Prevented quick-filter tab labels from wrapping vertically on narrow widths.
- **Windows layout-aware punctuation hotkeys & repeated Paste Next:** Resolved punctuation keys (`,`, `-`, `=`, `+`, `.`, `/`, `?`, `;`, `:`, `\`, `|`, `[`, `]`, `` ` ``) against the active Windows keyboard layout via `VkKeyScanExW` for all three global hotkeys (**Toggle Window**, **Paste Next**, and **Quick Transform**), displayed actual printed Windows keycap labels via `MapVirtualKeyExW` (including `*` on AZERTY), kept the shortcut recorder open with inline errors for unsupported (`!`/`VK_OEM_8`) or `AltGr`-only keys, and preserved a physically held `Ctrl` key during repeated Paste Stack presses.
- **Text selection contrast in editors:** Fixed selected text becoming invisible inside `TextEdit` fields (including the Transform Workbench editor and search bars) when `selection.stroke.color` matched `selection.bg_fill`; updated dark and light selection palettes to meet WCAG AA (`>= 4.5:1`) contrast and added an automated contrast audit check.
- **Transform Workbench output toolbar overlap:** Prevented `Wrap`, `Mono`, and line/character metrics from overlapping the `• Uncommitted edit` indicator on narrower panes by cleanly wrapping the toolbar onto two rows when space is tight.
- **Windows autostart build & code quality:** Fixed Windows module visibility for `autostart_status`/`set_autostart` (`pub(in crate::platform)`) and reduced cognitive complexity in `render_search_bar` to satisfy SonarQube `rust:S3776`.

## [0.7.2] - 2026-12-08

### Added
- **Multi-term (AND) search with quoted phrases:** History search now splits space-separated terms and requires every term to match across an entry's searchable fields (e.g., `chrome invoice` matches source app + content, while `"connection refused"` matches an exact contiguous phrase). All matched terms are highlighted, overlapping spans are merged cleanly, code previews center on the line matching the most terms, and masked secret values remain unsearchable.
- **Quick Transform global hotkey:** Added an optional global shortcut in **Settings → Global Shortcuts** (disabled by default) to run a preferred transform on the latest clipboard entry (or the selected card when the window is open) and auto-paste the result without recording a duplicate in history. Supports separate pickers for **Text / code / URL** entries (default: **Prepare Code for AI**, selectable across all built-in transforms and custom text Rhai scripts) and **Image** entries (optional custom image Rhai script), while skipping masked secrets and file references.

### Changed
- **Search & highlight UX:** Highlighted matching `via <app>` source metadata on cards, added a live match count (`N matches`) in the search bar, added per-entry match counts on Text/Code cards and exact line numbers (`// ... (line N)`) on shifted code previews, and switched long-entry preview shifting to O(`max_chars`) UTF-8 slicing without full-string `Vec<char>` allocations.

## [0.7.1] - 2026-12-08

### Added
- **Search match highlighting and long-entry preview shifting:** History search now highlights matching text in visible cards (plain text, URLs, syntax-highlighted code, colors, file lists, image OCR snippets, QR payloads, labels, and notes) using WCAG AAA contrast colors in both dark and light modes. When a match falls beyond the normal preview cutoff in long text, long URLs, multi-line or minified code, or multi-file entries, the card preview automatically shifts around the match so users can verify matches at a glance. Secret content, OCR secret warnings, and static fallback labels are never highlighted.
- **Single-line OCR snippet on image cards:** Image cards with indexed OCR text now show a single-line preview (`🔍 <snippet…>`) centered around the active search match (suppressed whenever `ocr_looks_secret` is set, falling back to `Searchable text` for QR-only images).
- **macOS arm64 release packaging:** Added macOS Apple Silicon `.dmg` and `.zip` release artifacts and documented Gatekeeper quarantine removal in the README.

### Fixed
- **Windows font rendering and DPI scaling:** Embedded a `PerMonitorV2` DPI-awareness application manifest in Windows builds, replaced the `segoeuil.ttf` (Light) fallback with `seguisb.ttf` (Semibold), registered Windows symbol/emoji fallback fonts (`seguisym.ttf`, `seguiemj.ttf`), applied a 4% optical font scale adjustment on Windows for unhinted `egui` rasterization, and logged loaded fonts and display scaling metrics at startup.
- **Windows FFI build:** Wrapped Win32 FFI calls inside `unsafe` blocks in `activate_found_window`.

## [0.7.0] - 2026-12-06

### Added
- **Source application tracking:** Each new capture best-effort records the app that owned the clipboard (macOS frontmost app, Windows clipboard owner with foreground fallback, X11 active window/selection owner; `NULL` on Wayland). Cards show a subtle `via <app>` segment merged into the existing metadata line (hidden in Minimal mode, deduplicated across consecutive same-source cards, hidden for self-copies), the value is searchable, and it is stored encrypted in the vault. Settings → Vault & Security adds **Record source application**, **Show source app on cards**, and a confirmed **Clear stored source apps**.
- **Searchable image text and QR index:** A silent `clipboard-image-indexer` worker extracts OCR text (macOS and Windows) and QR payloads from clipboard images in the background, stores them encrypted in the vault, and lets History search match content inside screenshots. The newest 2,000 images are indexed by default, with a 4 KiB per-row cap and a 32 MiB vault budget. Image cards show a searchable-text badge (with a possible-secret warning) and offer **Re-index image** / **Forget extracted text**; settings expose QR/OCR/index-all toggles and a confirmed **Clear image index**.
- **QR code scanning for image cards:** Decode QR payloads on demand from an image card's `⋯` menu or the **Scan QR** button. Detected `http`/`https` links expose explicit **Open** and **Copy** actions (nothing opens automatically), scanning runs on a bounded background worker, and decoding reuses the guarded PNG path so decompression limits still apply. Decoded payloads are persisted in the encrypted vault so cards can reuse them and search can match them.

### Changed
- **JSON card rendering:** The **Prettify** action now parses and pretty-prints JSON only when clicked, reusing cached language metadata instead of doing the work on every frame.
- **Local preflight:** `scripts/preflight.sh` now matches CI with `--locked` and `--all-targets` for both Clippy and tests.
- **Dependencies:** Upgraded `rfd` to `0.18` (fixing macOS/Windows save-dialog extension sync and dropping 14 Linux async/random transitive crates) and updated compatible lockfile dependencies (`jiff 1.1`, `webbrowser 1.2.8`).

### Fixed
- **Masked secrets and custom scripts:** A script's `applies_to(text)` probe is no longer evaluated against a secret's plaintext until the entry is revealed.
- **Clipboard monitor memory hygiene:** The monitor's last-copied text buffer is now zeroized when replaced or dropped.
- **Shortcut clearing and storage compaction:** Clearing a hotkey now warns when the change cannot be persisted, and reducing the storage limit reports a distinct warning when database compaction fails after pruning.
- **Schema migration:** The legacy pin-column migration now checks for the old column and propagates unexpected rename failures instead of discarding them.
- **Platform hardening:** Added the missing macOS `NSError` safety rationale and switched Win32 clipboard file-count conversions to checked `usize` conversions.
- **SonarQube cognitive complexity fixes:** Reduced cognitive complexity in `activate_existing_instance` (windows/mod.rs), `copy_generated_password` (mod.rs), and `render_workbench_undo_redo_controls`/`render_workbench_header` (workbench_view.rs) to meet S3776 thresholds.

## [0.6.2] - 2026-12-04

### Added
- **Beginner starter cards:** First-run empty vaults now include pinned Quick Start, Keyboard Shortcuts, and Rhai script-generation prompt cards. Users can delete cards when they no longer need them.
- **Windows Remote Desktop (RDP) clipboard capture exemption:** Added **"Allow Remote Desktop clipboard capture"** (enabled by default) under **Settings → Privacy & Secret Protection** on Windows so copies from Remote Desktop / VDI clients (`mstsc.exe`, `msrdc.exe`, `windowsapp.exe`, Citrix, VMware Horizon, Remote Desktop Manager, mRemoteNG, Royal TS, RustDesk, AnyDesk, TeamViewer, Parsec) are captured even when the client attaches Windows exclusion markers, while password managers remain ignored.
- **Metadata-only clipboard diagnostics:** Added privacy-safe diagnostic entries to `cipherclipboard.log` (sequence numbers, owner executable basename, format availability flags, and Win32 error codes — never clipboard contents or secrets) to aid troubleshooting.

### Changed
- **Transform Workbench:** When **"Show all transforms"** is enabled, non-matching transforms now render with muted text and a second-line hover tooltip (*"Not auto-detected for this text — click to try anyway."*) instead of a `(force)` label suffix.
- **UI & search performance:** Eliminated a per-frame full-history SQLCipher scan in the History view, moved search filtering to zero-DB in-memory matching (preserving Secret/Files privacy rules), added O(1) incremental DB refreshes on new copies, added a zero-allocation byte fast-path for embedded color extraction, lowered the initial visible card batch from 150 to 50, switched static toast and copy-pulse repaints to timed `request_repaint_after`, cached per-card code language/line counts, bounded masked secret scans, and removed per-frame buffer cloning and line/character rescans in the Transform Workbench.

### Fixed
- **Transform Workbench image scripts:** Loaded image entries now list and run applicable `Image Scripts (Rhai)` (such as the bundled *Black & White* demo) directly from the Transform Workbench catalog.
- **Windows Remote Desktop (RDP) bidirectional copy/paste:**
  - Native Win32 text, image, file (`CF_HDROP`), clear, and concealed-marker clipboard operations now bind the application's real main window `HWND` so RDP delayed-rendering (`WM_RENDERFORMAT`) and clipboard redirection work reliably in both directions.
  - Added bounded retry loops for delayed-rendered remote clipboard transfers and brief clipboard lock contention, plus a Windows-scoped self-write settle window.
- **Windows clipboard image transparency:** Native clipboard image writes now publish both `"PNG"` and `CF_DIBV5` formats, preserving alpha transparency across apps and RDP sessions.

## [0.6.0] - 2026-12-03

### Added
- **Transform Workbench:** Interactive multi-step transformation view supporting chained text/image transforms, undo/redo history, secret masking parity, and OCR text ingestion.

### Changed
- **Performance & architecture:** Cached filtered history indices, bounded background OCR worker concurrency, added database deduplication indexes, trimmed unused crate dependencies, and split monolithic UI/platform/transform modules for maintainability.

### Fixed
- **Security & stability:** Hardened Windows/macOS FFI handle lifetimes, backup export validation, card rendering, and secret buffer zeroization in the Transform Workbench; surfaced Paste Next and hotkey registration notices in the UI.

## [0.5.0] - 2026-12-02

### Added
- **Excel / Table transformations & Sequential Form Mode:** Native Excel clipboard detection on macOS & Windows, table transforms (*Transpose*, *Trim & Clean Cells*, *Deduplicate Rows*, *List → Excel Column/Row*, *Markdown Table → Excel*, *Join Lines with Semicolon*), and **Form Mode** to queue individual cells for sequential **Paste Next**.
- **File Clipboard History (macOS & Windows):** Encrypted capture and copy-only replay of copied file and folder references from Finder and Windows File Explorer (`CF_HDROP`).
- **Outbound native drag-and-drop (macOS & Windows):** Drag text, images, and file references directly out of CipherClipboard cards into other apps.

### Fixed
- Preserved internal empty cells in single-column Excel selections, tightened Excel list detection, guarded unclosed TSV quotes, fixed NBSP cleanup counts, and improved decoded filename search and compact Minimal mode cards.

[Unreleased]: https://github.com/BrunoO/clipboard/compare/v1.3.0...HEAD
[1.3.0]: https://github.com/BrunoO/clipboard/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/BrunoO/clipboard/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/BrunoO/clipboard/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/BrunoO/clipboard/compare/v0.9.5...v1.0.0
[0.9.5]: https://github.com/BrunoO/clipboard/compare/v0.9.0...v0.9.5
[0.9.0]: https://github.com/BrunoO/clipboard/compare/v0.8.1...v0.9.0
[0.8.1]: https://github.com/BrunoO/clipboard/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/BrunoO/clipboard/compare/v0.7.0...v0.8.0
[0.7.2]: https://github.com/BrunoO/clipboard/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/BrunoO/clipboard/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/BrunoO/clipboard/compare/v0.6.2...v0.7.0
[0.6.2]: https://github.com/BrunoO/clipboard/compare/v0.6.0...v0.6.2
[0.6.0]: https://github.com/BrunoO/clipboard/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/BrunoO/clipboard/compare/v0.3.2...v0.5.0
