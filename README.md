# CipherClipboard 📋🔒

[![CI](https://github.com/BrunoO/clipboard/actions/workflows/ci.yml/badge.svg)](https://github.com/BrunoO/clipboard/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%20%7C%20Windows%20%7C%20Linux%20(preview)-informational)](#installation--downloads)
[![Microsoft Store](https://img.shields.io/badge/Microsoft%20Store-Download-0078D4?logo=microsoft)](https://apps.microsoft.com/detail/9PH5PBJFKRJZ)

An instant, zero-knowledge **AES-256 encrypted clipboard & snippet vault** built in pure Rust (`egui`). CipherClipboard runs quietly in the background and goes beyond passive history with an interactive, multi-step **Transform Workbench**, live-preview text & table transforms, cell-by-cell Excel **Form Mode**, safe AI prompt sanitization, and searchable on-device OCR. See [CHANGELOG.md](CHANGELOG.md) for release history.

<!-- Visual tours (hero GIF and Full/Minimal screenshots) are deferred until captures can be recorded on macOS and Windows with localized, secret-free content; the feature sections below describe the same flows in text. -->

> [!NOTE]
> **Platform testing status:** Currently, only the **macOS** and **Windows** builds have been reasonably tested in real-world use. The **Linux** build compiles and passes CI checks, but has not yet been tested on a live Linux desktop.

---

## Installation & Downloads

### Windows (Recommended)

* **Microsoft Store (Certified):** Install directly from <https://apps.microsoft.com/detail/9PH5PBJFKRJZ>.
* **Installer & Portable ZIP (GitHub Releases):** Download from [GitHub Releases](https://github.com/BrunoO/clipboard/releases).
  * The installer runs the bundled **Visual C++ redistributable (x64)** when the runtime is missing (a no-op when already installed).
  * The portable ZIP also includes `vc_redist.x64.exe` — run it once before launching `CipherClipboard.exe` on a fresh Windows install. Because the executable is MSVC-linked (SQLCipher + OpenSSL), it cannot start without the Universal CRT.

### macOS

Download the Apple Silicon (`arm64`) `.dmg` or `.zip` from [GitHub Releases](https://github.com/BrunoO/clipboard/releases).

macOS releases are ad-hoc signed and not notarized with an Apple Developer ID. After verifying the `.sha256` checksum and moving `CipherClipboard.app` into `/Applications`, clear the browser quarantine attribute before first launch (otherwise Gatekeeper may report the app as unverified or "damaged"):

```bash
xattr -dr com.apple.quarantine /Applications/CipherClipboard.app
```

> [!IMPORTANT]
> **Upgrading on macOS:** Because ad-hoc signatures change with each build, macOS may prompt once for Keychain access (choose **Always Allow**) and require re-enabling `CipherClipboard` in **System Settings → Privacy & Security → Accessibility** if you use auto-paste. *(Optional: re-signing `/Applications/CipherClipboard.app` locally with your own self-signed Keychain certificate avoids re-prompting across upgrades.)*

### Linux & Building from Source

Pre-built Linux desktop packages are not yet published. See **[Building from Source](#prerequisites--building)** below for Linux (`apt`/`dnf`), macOS, and Windows source build instructions.

---

## Why CipherClipboard?

### ⚡ Native Speed & Flexible UI
* **Pure Rust Immediate-Mode GUI:** Built with [`egui`](https://github.com/emilk/egui) / [`eframe`](https://github.com/emilk/egui) with Direct3D 12 / WGPU acceleration on Windows, native monospace fonts, live OS accent color & macOS/Win11 chrome sync, high WCAG contrast themes (Dark, Light, System), a stable 4-tab navigation bar, temporal date section dividers, floating overlay toasts with 5-second lossless **Delete Undo (`Cmd/Ctrl+Z`)**, and a searchable sidebar Preferences panel (including an embedded collapsible **Changelog** in **Settings → About** and Microsoft Store/MSIX-aware folder paths).
* **Full Mode, Minimal Mode & Responsive Split Preview (`Space` Quick Look):** Switch between rich annotated cards (with hover/selected action bars) and a toggleable **Minimal Mode** (compact search bar + dense single-row list with floating hover/selected `⋯` actions). On wider windows (`≥ 720 px`) or on demand via **`Space`** (`Cmd/Ctrl+Space` when typing in search), inspect full syntax-highlighted code (with auto-prettified JSON **Pretty / Raw** and **Wrap** toggles), rendered TSV/CSV/Excel tables, and zoomable screenshots with selectable OCR text.
* **Global Shortcuts & Outbound Drag-and-Drop:** Unified keycap-pill shortcut recorders for **Toggle Window** (`Cmd+Shift+V` / `Ctrl+Shift+V`) with single-instance restoration, optional auto-paste, and **cursor-positioned summoning** — the window appears next to your pointer, on the monitor you are working on (macOS & Windows; toggle **Open at cursor position** in **Settings → General → Behavior**; Linux keeps the remembered position because Wayland does not expose the global cursor position) — plus **Paste Next** (`Cmd+Option+V` / `Ctrl+Alt+V`). Drag eligible text, code, links, colors, or images directly into another app or onto the Desktop/a folder to create a file (macOS & Windows; secrets cannot be dragged; Linux has no outbound drag support yet).
* **Byte-Based Storage Budget & Source App Tracking:** Configure an unpinned storage limit (`25 MB` to `1 GB`, or `Unlimited`) in **Settings → Vault & Security** with live encrypted DB disk-size tracking and windowed history rendering (pinned items are always exempt from pruning). Best-effort source app tracking records `via <app>` (macOS, Windows, X11; not available on Wayland) as searchable, encrypted metadata.

### 🔒 Zero-Knowledge Security & Privacy
* **Full-Database AES-256 Encryption:** Every text snippet, annotation, OCR index, and lossless PNG image (`image` crate) is encrypted at rest via **SQLCipher** (`rusqlite` bundled build).
* **OS Keyring with Fail-Closed Startup:** Generates and stores a 256-bit key in macOS Keychain, Windows Credential Manager, or Linux Secret Service via [`keyring`](https://github.com/hwchen/keyring-rs), falling back to a restricted local `.encryption_key` file if the keyring is unavailable. If an encrypted DB exists without its key, startup fails closed so history is never silently overwritten.
* **Smart Secret Detection & Masking:** Automatically detects and masks API tokens, private keys, JWTs, database URLs, and high-entropy passwords with toggleable visibility.
* **Password Manager Protection & Direct Secret Entry:** Automatically respects conceal flags from password managers (1Password, Bitwarden, KeePass, Apple Keychain). Save secrets directly into the vault without touching the OS clipboard, and pin reusable text, shell commands, links, images, or secrets independently from Secret masking. *(A new empty vault starts with pinned Quick Start, Rhai prompt, and Keyboard Shortcuts cards; delete them when no longer needed.)*

* **Formatted Text Preservation:** On macOS and Windows, copied text also captures its RTF/HTML representations (capped at 2 MiB each, stored opaquely inside the encrypted vault — never parsed or rendered in-app) and re-publishes them on copy, Paste Next/Form Mode, and drag-out, so styled text, hyperlinks, and tables paste with their original formatting into rich-text apps while terminals and editors still receive plain text. Cards carrying formats show a subtle `Formatted` badge; secrets never store or publish formats, **Copy Raw** (`Shift+Enter`) always stays plain, and **Settings → General → Behavior → Preserve formatting when copying** turns the behavior off. Ditto imports preserve RTF/HTML payloads for text clips too. Linux capture/copy remains plain-text.

### 🛠️ Interactive Transform Workbench, Excel & AI Prep
* **Interactive Transform Workbench (`Cmd/Ctrl+T`, `Cmd/Ctrl+H`):** Unlike one-shot paste transforms or rigid pre-saved rules, the Workbench is a live, multi-step staging canvas built right into your vault. Start from any history clip, ad-hoc text, or an image (chain built-in image actions and custom Rhai image scripts, then OCR to text when ready), then freely mix manual edits, context-aware built-in transforms, custom sandboxed Rhai scripts, and inline **Find & Replace** (`Cmd/Ctrl+H`, with auto-detected invisible/special character chips like `NBSP`, `Tab`, `CRLF`, `ZWSP`, `BOM` and `+ Special` quick-insert pickers) — stepping backward or forward through full per-step Undo/Redo in memory-scrubbed (`Zeroizing`) buffers before copying, pasting, or saving back to history.
* **One-Click Transforms with Live Hover Previews:** For quick single-step tasks, open the `⋯` menu on any text card (or Quick Look's **Transforms** menu) to copy a transformed version without modifying the stored original; hovering any text action previews the output (hidden for masked secrets).
* **Built-in Image Actions & Image Scripts:** From an image card's `⋯`/context menu, Quick Look, the Workbench image catalog, or the **Quick Transform (image)** shortcut setting (`builtin:` action or `script:` file), apply one-click resize/downscale/fit, auto-trim, presentation frame, flatten white/dark, rotate/flip, grayscale/whiteboard B&W/invert, color-blindness simulation/daltonization presets, custom Rhai image scripts, or copy as a Base64 PNG data URI. The stored original image is never overwritten; in the Workbench, image steps chain with full Undo/Redo and Copy as Base64 Data URI becomes a text step.
* **Excel, Tabular, Numeric Stats & Power BI Powerhouse:** Emerald **Table `R×C`** badges for copied spreadsheets/TSV (with native Excel clipboard detection on macOS & Windows), automatic locale-aware **Sum / Avg / Min / Max / Median / Count** stats with 1-click raw-number copy (on cards and as per-column table footers in Quick Look), cell-by-cell **Form Mode**, transpose/clean/deduplicate, Markdown/list-to-Excel converters, and offline **DAX** & **Power Query (M)** formatters and sanitizers.
* **AI Prompt Prep & Sandboxed Rhai Scripts:** Sanitize code, logs, and tables for Microsoft 365 Copilot or AI coding agents, or drop custom `*.rhai` text and image scripts into `<app_data>/transforms/` (owner-only permissions, no filesystem/network/env access, bounded operation/memory limits).

### 🔍 Total Recall (OCR, QR, Shell & Files)
* **Searchable On-Device OCR & QR Index:** Background extraction indexes text and QR payloads from the newest 2,000 screenshots directly inside the encrypted vault so History search matches text inside images (OCR on macOS and Windows; Linux indexes QR payloads only; configurable/clearable in **Settings → Vault & Security**). Image cards also support on-demand pure-Rust [`rqrr`](https://crates.io/crates/rqrr) QR scanning with explicit Open/Copy actions.
* **Shell History Curation (macOS & Windows):** Search local Zsh/Bash (macOS) or PowerShell `PSReadLine`/Git Bash (Windows) history (read-only, never executed, with Zsh metafication decoding, multi-term AND / `"quoted phrase"` search highlighting, shifted long-command previews, and noise filters for useful/repeated/multiline commands) and pin reusable commands from **Settings → Developer Tools** or the empty **Pinned** view. *(Linux support is deferred until usefulness is confirmed.)*
* **Ditto Database Import (`Ditto.db`):** Migrate text clips (`CF_UNICODETEXT` / `CF_TEXT`), screenshots (`PNG` and `CF_DIB`/`CF_DIBV5` BMP), sticky pins, `QuickPasteText` labels, and nested group paths from a Ditto SQLite database via **Settings → Vault & Security → Import from Ditto…** (strictly read-only, automatic secret masking, automatic background OCR/QR indexing, `via Ditto` source-app tag, duplicate skipping, and pre-import storage budget warning).
* **File Clipboard History (macOS & Windows):** Captures copied file and folder references from Finder (`NSPasteboard` file URLs) and Windows File Explorer (`CF_HDROP`) as encrypted canonical `file://` URL lists (up to 1,024 references / 1 MiB, zero filesystem probing, filenames-only preview, copy-only replay with no cut/move semantics). *(Linux support is deferred.)*
* **Built-In Developer Utilities:** Syntax highlighting for 13 languages (including DAX & Power Query), passive **`• ✓ Identical`** badge on duplicate copies (while keeping history deduplicated), optional **Invisible & special characters** display reveal (`¶` toggle: `Off` / `Special & Invisibles` / `All Whitespace` for tabs, CRLF, NBSP, ZWSP, BOM, and control/bidi chars, plus a cached `• ⚠ N hidden` card alert even when off), interactive CSS/Hex/RGB/HSL color palette extraction, and a cryptographically secure password & passphrase generator (`Cmd/Ctrl+R` or `Space` to regenerate).

---

## Signature Workflows

### 1. Interactive Transform Workbench (Stage → Chain → Paste)
Send any history item, ad-hoc snippet, or image to the **Transform Workbench** (`Cmd/Ctrl+T`) when a single one-click transform isn't enough. Chain built-in image actions and custom Rhai image scripts before OCR, or context-aware built-in text transforms, custom Rhai scripts, manual edits, and inline **Find & Replace** (`Cmd/Ctrl+H`, with one-click chips for detected invisible characters like `NBSP` or `ZWSP`), step back and forth through the step history with full Undo/Redo, and copy, auto-paste, or save the finished output as a new vault entry — all offline in memory-scrubbed (`Zeroizing`) buffers.

### 2. Excel → Web Form / CRM (Sequential Form Mode)
Copy a multi-line list, an Excel row/column, or a table, then open its `⋯` (or right-click) menu and choose **Form Mode: Queue N values for Paste Next**. Click the first field in your web form, CRM, or ERP and press **`Cmd+Option+V`** (macOS) or **`Ctrl+Alt+V`** (Windows/Linux) repeatedly to paste one cell or line at a time — empty cells advance cleanly without pasting, with inline `Skip` / `Reset` / `×` controls.

### 3. Safe AI Prompting (Copilot / Claude / ChatGPT)
Copy a stack trace, source snippet, or spreadsheet range, then hover **AI & Prompt → Prepare Code / Log / Table for AI** in the card menu to verify the sanitized preview before copying: local home paths (`/Users/<name>`, `/home/<name>`, `C:\Users\<name>`) become `<HOME>`, PEM keys/tokens/credentials/non-loopback IPv4s are redacted, repeated log lines collapse (`... (repeated Nx)`), and code/tables are wrapped in clean Markdown fences or pipe tables.

### 4. Paste Stack ("Paste Next" — `LIFO ↓` & `FIFO ↑`)
Press the global **Paste Next** shortcut (`Cmd+Option+V` on macOS, `Ctrl+Alt+V` on Windows/Linux — customizable or clearable in **Settings → Global Shortcuts**) to paste history entries sequentially into your focused app without opening the CipherClipboard window:
* **LIFO ↓ (default):** Starts on your newest entry (`↓ NEXT`) and steps downward to older entries.
* **FIFO ↑:** Place the marker on any older entry (1-click hover arrow on a card, right-click → **Paste next from here**, or `Cmd/Ctrl+Shift+M` on the selected card) to paste upward (`↑ NEXT`) back to the newest entry, then automatically return to **LIFO ↓**.
* **Automatic reset:** Any new captured copy resets to **LIFO ↓** on that new entry; Paste Next's own writes and ignored concealed copies never reset the stack.

---

## Complete Transformations & Scripting Reference

Open the `⋯` menu on any text clipboard card to copy a transformed version without modifying the stored original (hover for description + live preview; hidden for masked secrets), or open the **Transform Workbench** (`Cmd/Ctrl+T`) to chain steps.

<details>
<summary><strong>AI &amp; Prompt Presets</strong> (designed for Copilot 365 &amp; AI coding agents)</summary>

* **Prepare Code for AI:** Dedents common indentation, replaces local home paths (`/Users/<name>`, `/home/<name>`, `C:\Users\<name>`) with `<HOME>`, redacts PEM keys, tokens, URL credentials, and sensitive assignments, and wraps the snippet in an auto-tagged Markdown code fence.
* **Prepare Log for AI:** Strips ANSI escape codes, replaces local home paths, redacts secrets and non-loopback IPv4 addresses, collapses repeated consecutive lines (`... (repeated Nx)`), and wraps the result in `<log>...</log>`.
* **Prepare Table for AI:** Converts copied TSV (Excel/Sheets/SQL), CSV, or semicolon-separated rows into a clean Markdown pipe table.
* **Add Line Numbers:** Prefixes each line with right-aligned 1-based line numbers (`1: ...`) so you can reference exact lines in an AI chat.

</details>

<details>
<summary><strong>Excel / Tabular &amp; Power BI (DAX &amp; Power Query M)</strong></summary>

* **Excel / Table** *(emerald **Table** `R×C` card badge for copied spreadsheets/TSV, plus native Excel clipboard detection on macOS & Windows)*:
  * **Sequential Form Mode (Paste Next):** From a multi-line text entry, copied Excel row/column, or table card (`⋯` or right-click → **Form Mode: Queue N values for Paste Next**), step through lines or cells one by one using your **Paste Next** shortcut (`Cmd+Option+V` / `Ctrl+Alt+V`). Empty lines or cells advance without pasting; inline `Skip` / `Reset` / `×` controls are available.
  * **From Excel / Tabular:** **Transpose (Rows ↔ Columns)**, **Trim & Clean Cells** (strips NBSP/zero-width chars and collapses extra whitespace per cell while preserving quoted multiline cells), and **Deduplicate Rows** — including single-row TSV and single-column Excel selections.
  * **To Excel & Power Query:** **List → Excel Column**, **List → Excel Row** (from comma-, semicolon-, or newline-separated lists), **Markdown Table → Excel** (outputs clean tab-separated cells ready to paste directly into Excel), and **Table → Power Query `#table`** (converts copied TSV/CSV tables into typed M `#table(type table [...], { ... })` literals).
* **Power BI (DAX & Power Query):**
  * **DAX:** **Format / Prettify DAX** (offline formatter with uppercase keywords, aligned `VAR`/`RETURN` blocks, and nested indentation; also available via the one-click **Prettify** card header button), **Extract DAX Columns & Measures** (deduplicated `'Table'[Column]` and `[Measure]` dependency list), and **Wrap as DAX `DEFINE` / `EVALUATE`** (wraps measures/expressions for DAX Studio or DAX Query View).
  * **Power Query (M):** **Format / Prettify Power Query** (indents `let ... in ...` steps cleanly; also on the card header), **Sanitize Power Query Data Sources** (redacts SQL/Snowflake/Databricks servers, databases, SharePoint URLs, local/UNC file paths, and secrets for safe sharing or AI prompts), and **Extract Power Query Step Outline** (numbered step pipeline with primary `Namespace.Function` operations and final output).

</details>

<details>
<summary><strong>Cleanup, Case/Lines &amp; Developer/URL Tools</strong></summary>

* **Cleanup:** Strip formatting (HTML, Markdown, ANSI, zero-width chars), unwrap hard line breaks, collapse whitespace, **Trim Each Line**, and **Straighten Quotes** (curly quotes/guillemets → plain ASCII).
* **Case & Lines:** `UPPERCASE`, `lowercase`, `Title Case`, `Sentence case`, `camelCase`, `PascalCase`, `snake_case`, `SCREAMING_SNAKE_CASE`, `kebab-case`, sort (`A–Z` / `Z–A`), reverse line order, deduplicate, remove empty lines, join with commas/semicolons, **Split to Lines (`, / ;`)**, **List → SQL `IN (...)`** (auto-detects numeric vs. single-quoted values), and **Extract Emails** (one per line).
* **Developer & URL:** Prettify/minify/**Sort JSON Keys**, **JSON Escape / Unescape String**, **HTML Entities Encode / Decode**, Base64 encode/decode, **SHA-256 Hash**, **Unix Timestamp ↔ ISO-8601** (seconds, ms, µs), OS-aware **Quote Path for Shell** (POSIX single quotes on macOS/Linux, double quotes on Windows), **Extract URLs**, **URL Encode / Decode**, and strip URL tracking parameters (`utm_*`, `fbclid`, `gclid`, etc.).

</details>

<details>
<summary><strong>Custom Sandboxed Rhai Scripts &amp; AI Script Generator</strong></summary>

Drop sandboxed `*.rhai` scripts into `<app_data>/transforms/` (owner-only permissions, no filesystem/network/env access, bounded operation/memory limits) and reload them live from **Settings → Developer Tools → Custom Transform Scripts (Rhai)**. Bundled demo scripts (`filter_errors.rhai`, `black_and_white.rhai`) are seeded automatically on first launch.

* **Text scripts** declare `fn transform(text)` (and optional `fn applies_to(text)` plus `// @name:`, `// @category:`, `// @tooltip:` headers):
  * **String/array toolbox helpers:** `lines`, `words`, `join`, `trimmed`, `trim_start`, `trim_end`, `strip_prefix`, `strip_suffix`, `repeat`
  * **Built-in text transforms:** `strip_ansi`, `strip_formatting`, `dedent`, `strip_local_paths`, `redact_secrets`, `redact_secrets_and_ips`, `add_line_numbers`, `unwrap_lines`, `collapse_whitespace`
  * **JSON helpers:** `parse_json`, `to_json_pretty`, `to_json_compact`
* **Image scripts** declare `fn transform_image(img)`:
  * **Color, geometry, layout & redaction helpers:** `grayscale`, `threshold`, `invert`, `brighten`, `contrast`, `hue_rotate`, `color_matrix`, `flatten`, `resize`, `resize_to_fit`, `scale`, `crop`, `pad`, `auto_crop`, `round_corners`, `blur`, `sharpen`, `pixelate`, `pixelate_rect`, `fill_rect`, `get_pixel`
* **Generating Custom Rhai Scripts with an AI Assistant:** Copy the [Rhai script generation prompt](docs/RHAI_SCRIPT_PROMPT.md) into Copilot, ChatGPT, Claude, or Gemini and replace the final placeholder with your requirement (also available as a pinned **Rhai Script Generation Prompt** card in CipherClipboard).
* **Community scripts:** Browse/share scripts in [`contrib/rhai-scripts/`](contrib/rhai-scripts/) — see [`contrib/rhai-scripts/README.md`](contrib/rhai-scripts/README.md) and the [script contribution issue template](.github/ISSUE_TEMPLATE/script-contribution.yml).

</details>

---

## Architecture & Project Structure

### Architecture Overview

```
                      ┌──────────────────────────────────────┐
                      │   OS Keyring or local key fallback   │
                      │   (Keychain / Credential / Secret)   │
                      └──────────────────┬───────────────────┘
                                         │ 256-bit Key
                                         ▼
┌──────────────────────┐      ┌──────────────────────────────┐
│  Background Monitor  │      │     SQLCipher Database       │
│      (arboard)       ├─────►│  (rusqlite, 256-bit AES)     │
│ Polls text & images  │      │  Table: clipboard_history    │
└──────────┬───────────┘      └──────────────┬───────────────┘
           │                                 │
           │ ctx.request_repaint()           │ Queries / Filter
           ▼                                 ▼
┌────────────────────────────────────────────────────────────┐
│                  eframe / egui GUI Window                  │
│  - Instant search, filters, pinning & Paste Stack          │
│  - Quick Look split preview, annotations & 1-click copy    │
│  - Interactive Transform Workbench & Find/Replace          │
│  - Card menu transforms (live hover preview) & Settings    │
└─────────────────────────────┬──────────────────────────────┘
                              │
                              ▼
┌────────────────────────────────────────────────────────────┐
│        Transform Engine & Sandboxed Rhai Scripting         │
│  - Built-in transforms & AI prompt presets (transform/)    │
│  - User *.rhai scripts in <app_data>/transforms/ (script.rs)│
│  - Hardened sandbox: no FS/net/env, op & memory caps       │
└────────────────────────────────────────────────────────────┘
```

### Project Structure

```
cipherclipboard/
├── Cargo.toml            # Project manifest & dependencies
├── deny.toml             # Supply-chain security & license policy
├── docs/                 # Bug analyses, platform notes and dated review reports
│   ├── TESTING.md                # Test inventory and skipped-tooling notes
│   ├── architecture/             # Architecture and module relationship documentation
│   ├── windows/
│   │   ├── WINDOWS_REVIEW.md     # Windows readiness review notes
│   │   └── WINDOWS_TESTING.md    # Windows manual testing checklist
│   └── reviews/                  # Dated comprehensive review reports
├── scripts/              # Local CI pre-flight guardrails & release packaging
├── src/
│   ├── main.rs           # Entry point, panic hook, single-instance lock & eframe launcher
│   ├── app/              # egui UI layout, card views, menus, chrome, dialogs, paste stack & settings
│   │   ├── mod.rs
│   │   ├── history_view.rs
│   │   ├── card_view/    # Card header, metadata, text, media, color & Minimal Mode renderers
│   │   ├── card_menu.rs
│   │   ├── quick_look_view.rs
│   │   ├── changelog.rs
│   │   ├── chrome_view.rs
│   │   ├── dialogs.rs
│   │   ├── ditto_import_view.rs
│   │   ├── image_index.rs
│   │   ├── image_workers.rs
│   │   ├── keyboard.rs
│   │   ├── paste_stack.rs
│   │   ├── placement.rs
│   │   ├── search_highlight.rs
│   │   ├── window_state.rs
│   │   ├── workbench.rs
│   │   ├── workbench_find.rs
│   │   ├── workbench_view.rs
│   │   ├── generator_view.rs
│   │   ├── settings_view/# Appearance, behavior, hotkeys, quick transform, security & diagnostics
│   │   └── shell_history_import.rs
│   ├── db/               # rusqlite + SQLCipher encrypted database wrapper, migrations & unit tests
│   ├── ditto_import.rs   # Read-only Ditto.db SQLite scanner, DIB/PNG/text decoders & chunked importer
│   ├── crypto.rs         # OS Keyring integration & cryptographic key generation
│   ├── files.rs          # Copied file-list metadata, formatting & validation helpers
│   ├── hotkey.rs         # Global shortcut registration & listener thread
│   ├── i18n.rs           # Strongly-typed localization loader (locales/*.json)
│   ├── icons.rs          # Material Symbols icon constants & layout helpers
│   ├── logging.rs        # Size-capped rotating app.log file logging (0600 permissions)
│   ├── num_stats.rs      # Locale-aware numerical statistics (Sum, Avg, Min, Max, Median, Count)
│   ├── tray.rs           # Windows system tray icon & context menu lifecycle
│   ├── secret.rs         # Heuristic detection & masking for credentials and API keys
│   ├── shell_history.rs  # Bounded, read-only Bash/Zsh/PowerShell (PSReadLine) history parsers
│   ├── script.rs         # Sandboxed Rhai engine for user-defined text & image transformations
│   ├── transform/        # Deterministic text/table transformations & AI prompt preparation presets
│   ├── code.rs           # Multi-language syntax detection & highlighting sections
│   ├── color.rs          # Hex/RGB/HSL color parsing & swatch previews
│   ├── password.rs       # Cryptographically secure password and passphrase generator
│   ├── platform/         # OS-level window focus, clipboard, drag-and-drop, fonts, hotkeys & paste
│   │   ├── mod.rs
│   │   ├── fs_security.rs# Filesystem ACL hardening, permissions & DPAPI fallback
│   │   ├── macos.rs
│   │   ├── windows/      # Win32/WinRT/COM FFI submodules (mod, clipboard, dpapi, drag, ocr, tray)
│   │   └── linux.rs
│   ├── media.rs          # Image encoding/decoding (RGBA <-> PNG)
│   ├── monitor.rs        # Background clipboard polling & change detection
│   ├── settings.rs       # Persistent user preferences & keybinding configuration
│   ├── theme.rs          # Dark/Light palettes & WCAG-compliant styling
│   └── instance.rs       # Cross-platform single-instance advisory lock
└── README.md
```

---

## Building from Source, Security Operations & Guardrails

### Prerequisites & Building

#### Rust toolchain
The minimum supported Rust version (MSRV) is **1.95**, declared as `rust-version` in `Cargo.toml`. Build and test with a stable toolchain at or above that version; CI uses current stable and resolves dependencies from the committed `Cargo.lock` with `--locked`. Newer stable toolchains are supported, so there is no `rust-toolchain.toml` pin — use `rustup override set stable` locally if you want to match CI explicitly.

#### 1. macOS (Primary Environment)
Ensure you have Xcode Command Line Tools installed (needed to compile the bundled SQLCipher C code):
```bash
xcode-select --install
```

#### 2. Linux (Debian / Ubuntu / Linux Mint / Fedora)
On Linux, `arboard` and `keyring` require X11/Wayland and DBus libraries, and the bundled `sqlcipher` build links the **system** OpenSSL (unlike Windows, where OpenSSL is vendored), so the OpenSSL development headers (`openssl/crypto.h`, provided by `libssl-dev` / `openssl-devel`) are required — the runtime library alone is not enough. On a fresh install, update the package index first:
```bash
# Debian / Ubuntu / Linux Mint:
sudo apt-get update
sudo apt-get install -y build-essential libx11-dev libxcb1-dev libdbus-1-dev libssl-dev pkg-config

# Fedora:
sudo dnf install libX11-devel libxcb-devel dbus-devel openssl-devel pkgconf-pkg-config
```

Verify the headers are visible before building (`libssl-dev` installs `/usr/include/openssl/crypto.h`):

```bash
ls /usr/include/openssl/crypto.h
pkg-config --modversion openssl
```

If the build still fails with `openssl/crypto.h: No such file or directory` after installing `libssl-dev`, clear the partially configured SQLCipher build cache and retry:

```bash
cargo clean -p libsqlite3-sys
cargo build --release
```

#### 3. Windows
* Install the **C++ Build Tools** via the Visual Studio Installer (needed for MSVC C compiler for SQLCipher).
* Install **Strawberry Perl** (`winget install StrawberryPerl.StrawberryPerl`), which Windows uses to build the vendored OpenSSL (`bundled-sqlcipher-vendored-openssl`) statically into `CipherClipboard.exe` — no external OpenSSL installation or runtime `libcrypto-*.dll` is needed.
  *(If you also have Git Bash or MSYS2 Perl on `PATH`, set `$env:OPENSSL_SRC_PERL = "C:\Strawberry\perl\bin\perl.exe"` so OpenSSL Configure uses native Windows Perl.)*

#### Running from source
```bash
cargo run
```

---

### First Launch, Key Loss/Recovery & Backup/Restore

On first launch:
1. CipherClipboard automatically generates a secure 256-bit encryption key and stores it in your **OS Keyring** (under service `cipherclipboard`), falling back to a restricted local `.encryption_key` file if the keyring is unavailable.
2. Creates an encrypted database `clipboard_history.db` in your app data directory:
   * **macOS:** `~/Library/Application Support/cipherclipboard/`
   * **Windows:** `%LOCALAPPDATA%\cipherclipboard\`
   * **Linux:** `~/.local/share/cipherclipboard/`
3. Opens the UI and starts monitoring copied text and images in the background.

#### Key loss and recovery
The key normally lives in your OS Keyring under service `cipherclipboard` (macOS Keychain, Windows Credential Manager, or Linux Secret Service). If the keyring is unavailable at first launch, CipherClipboard creates a restricted local `.encryption_key` fallback in the app data directory and shows a degraded-state notice.

If an encrypted database already exists but its key cannot be found, startup **fails closed**: CipherClipboard will never generate a replacement key, because that would make your existing history undecryptable. First try unlocking the OS keyring (for example, unlock the macOS login keychain) and restarting. If you previously used the fallback, restore `.encryption_key` from a backup. There is no other way to recover the encrypted history.

Deleting the app data directory — `~/Library/Application Support/cipherclipboard/` (macOS), `%LOCALAPPDATA%\cipherclipboard\` (Windows), or `~/.local/share/cipherclipboard/` (Linux) — removes the database and fallback key and **permanently destroys your history**. Do this only when you intentionally want to start fresh.

#### Migrating an existing macOS vault to a new Mac
The encrypted database and its key are stored separately: the database lives in `~/Library/Application Support/cipherclipboard/clipboard_history.db`, while the key normally lives in the macOS **login Keychain** as a generic password (service `cipherclipboard`, account `db_encryption_key`). Copying the application data folder or restoring a database backup does **not** transfer that Keychain entry. If the new Mac has the database but not the key, startup fails closed with an error like `An existing encrypted database was found ... but its encryption key could not be found.` Do not delete the database or generate a new key if you want to keep the old history.

1. **On the old Mac**, unlock the login Keychain and export the key:

   ```bash
   security find-generic-password -s cipherclipboard -a db_encryption_key -w
   ```

   You can also open **Keychain Access**, search for `cipherclipboard` or `db_encryption_key`, and copy the password. The key is normally **64 lowercase hexadecimal characters**. If the old Mac used the local fallback instead, retrieve the value from the hidden file `~/Library/Application Support/cipherclipboard/.encryption_key` (for example with `cat`). Transfer the key through a password manager or encrypted local transfer; treat it as a secret and avoid chat, email, or synced clipboards.

2. **On the new Mac**, unlock the login Keychain and add the entry (the `-w` option prompts for the secret without putting it in shell history):

   ```bash
   security add-generic-password -U -a db_encryption_key -s cipherclipboard -w
   ```

   Paste the key at the prompt and press Return. Longer term, you can also add a generic password manually in **Keychain Access** with the same service and account. Verify the entry exists without printing it:

   ```bash
   security find-generic-password -s cipherclipboard -a db_encryption_key >/dev/null && echo "Keychain entry found"
   ```

3. **Restart CipherClipboard**, and choose **Always Allow** if macOS prompts for Keychain access. If the entry is present but the key does not match the database, decryption fails rather than reporting a missing key—double-check that you copied the complete key without extra characters.

If the old Mac's Keychain and `.encryption_key` fallback are both unavailable, the history cannot be decrypted. To preserve it for a possible future recovery while starting fresh, move the old database files aside instead of deleting them:

```bash
cd "$HOME/Library/Application Support/cipherclipboard"
mkdir -p locked-vault
mv clipboard_history.db clipboard_history.db-wal clipboard_history.db-shm locked-vault/ 2>/dev/null || true
```

Restarting with `clipboard_history.db` absent creates a new database and key; keep the `locked-vault/` files and future backups together with the matching key.

#### Backup & Restore
Use **Settings → Vault & Security → Export…** to create a consistent encrypted copy of `clipboard_history.db`. The backup stays encrypted with the same SQLCipher key, so restoring it on another machine requires the original encryption key.

**Restore:** Use **Settings → Vault & Security → Restore…** to select an encrypted backup. CipherClipboard validates the backup with the current key, stages it, and applies it on next restart (creating a pre-restore backup of the current DB first). Manual restore is also possible: quit CipherClipboard, replace `clipboard_history.db` in the app data directory, ensure the matching encryption key is available, then restart.

**Locate/copy the encryption key (sensitive — anyone with it can decrypt your DB):**
* **Service:** `cipherclipboard`
* **Account:** `db_encryption_key`

| Platform | Where to find it | CLI (prints secret; use carefully) |
|---|---|---|
| macOS | Keychain Access → search `cipherclipboard` / `db_encryption_key` | `security find-generic-password -s cipherclipboard -a db_encryption_key -w` |
| Windows | Credential Manager → Windows Credentials → `cipherclipboard` / `db_encryption_key` | No built-in safe export; view in Credential Manager or recreate the entry on the target machine |
| Linux | Seahorse/GNOME Passwords and Keys, or your Secret Service backend | `secret-tool lookup service cipherclipboard username db_encryption_key` |

If CipherClipboard used the local-key fallback, back up the restricted `.encryption_key` file from the app data directory together with the DB. Treat both the backup and key as secrets.

---

### Uninstalling

**Windows:** Uninstalling removes the application binaries and shortcuts only; your encrypted database, settings, and log (`%LOCALAPPDATA%\cipherclipboard\`) as well as the encryption key in **Windows Credential Manager** (under `cipherclipboard`) are preserved so upgrades and reinstalls never wipe your history. To perform a complete removal, delete `%LOCALAPPDATA%\cipherclipboard\` and remove the `cipherclipboard` generic credential in Windows Credential Manager.

---

### Development & CI Guardrails

To ensure all contributions satisfy continuous integration standards (formatting, zero Clippy warnings, license compliance via `cargo-deny`, and passing test suite):

1. **Install the Git Pre-Push Hook (Recommended):**
   ```bash
   ./scripts/install-hooks.sh
   ```
   This ensures that any `git push` automatically runs pre-flight verifications before sending commits to remote.

2. **Run Local Pre-Flight Checks Manually:**
   ```bash
   ./scripts/preflight.sh
   ```

See [`docs/TESTING.md`](docs/TESTING.md) for the current test inventory and the explicitly skipped property-based, fuzz, and Miri tooling.

---

## Known Limitations

* **Monochrome Emoji & Symbol Rendering:** `egui` (`0.38`) rasterizes font glyphs using monochrome vector outlines and does not support color emoji tables (`sbix`, `COLR`/`CPAL`, or `CBDT`). As a result, emojis and symbols in copied text render in the active theme's monochrome text color rather than full color. Invisible Unicode variation selectors (`U+FE0E`, `U+FE0F`) and zero-width joiners are stripped from UI previews to avoid missing-glyph (`□`) boxes, while the original text is preserved intact when copied back to the clipboard.
* **Windows UIPI & Elevated Target Windows:** Windows User Interface Privilege Isolation (UIPI) blocks standard-privilege applications from injecting synthetic keystrokes (`Ctrl+V`) into elevated (Administrator) windows. CipherClipboard detects higher-integrity target windows, copies the item to the clipboard, and skips auto-paste—press `Ctrl+V` manually in the elevated window.
* **Windows Global Hotkeys & Non-US Keyboard Layouts (AZERTY / ISO):** For reliable global shortcuts across all Windows keyboard layouts, prefer **letters (`A–Z`), digits (`0–9`), `Space`, or function keys (`F1–F24`)** with `Ctrl`, `Ctrl+Shift`, or `Ctrl+Alt` (for example `Ctrl+Shift+V`, `Ctrl+Alt+V`, or `Ctrl+F9`):
  * Characters that require **`AltGr` (`Ctrl+Alt`)** on your layout (such as `\`, `[`, `]`, `{`, `}`, `|` on French AZERTY) cannot be bound as standalone global hotkeys and are rejected in Settings.
  * Keys mapped to Win32 **`VK_OEM_8`** (such as `!` / `§` on French AZERTY or `` ` `` on UK QWERTY) are not supported by the underlying `global-hotkey` crate on Windows.
  * Avoid **`Ctrl+Alt+<key>`** on keys that produce an `AltGr` symbol on European layouts (e.g., `Ctrl+Alt+E` for `€` or `Ctrl+Alt+2..9` on AZERTY), because Windows `RegisterHotKey` will intercept typing those characters in other apps.
  * Avoid bare **`Alt+<key>`** for **Paste Next**, as releasing `Alt` can focus the foreground app's menu bar before synthetic `Ctrl+V` is injected.
  * Dead keys (e.g., `^`, `¨`, or US-International `` ` `` / `~`) may not emit a key event on first press in the recorder, and switching Windows keyboard layouts mid-session (`Win+Space`) requires re-applying punctuation shortcuts or restarting the app.
* **Windows `Alt+Space` Global Shortcut:** Binding `Alt+Space` as a global shortcut on Windows overrides the standard system-menu accelerator in other applications. Prefer the default `Ctrl+Shift+V` / `Ctrl+Alt+V` unless you explicitly want `Alt+Space`.
* **Windows OCR Underscore Recognition (`Windows.Media.Ocr`):** Windows' built-in `Windows.Media.Ocr` engine is tuned for natural prose rather than code or identifiers and frequently drops underscores (`_`), replacing them with spaces (for example, `HEADCOUNT_FRANCE` may be extracted as `HEADCOUNT FRANCE`). This is an upstream WinRT OCR engine limitation with no API option to disable word segmentation or specify a character whitelist.
* **Linux Outgoing Concealed Markers:** On Linux (X11/Wayland), incoming concealed markers (`x-kde-passwordManagerHint` in `TARGETS`) are detected from password managers, but outgoing concealed markers cannot be attached by the underlying clipboard provider (`ConcealedMarkerSupport::DetectOnly`). Copied secrets are masked and scheduled for auto-clear, but third-party clipboard monitors without heuristic detection may observe the copy.
* **Ditto Database Import (V1 scope & limitations, see [`docs/FEATURE_DITTO_IMPORT.md`](docs/FEATURE_DITTO_IMPORT.md)):**
  * Supports modern Ditto SQLite schemas (`Main` & `Data`), text (`CF_UNICODETEXT` / `CF_TEXT`), and images (`PNG` and `CF_DIB`/`CF_DIBV5` BMP screenshots), tagged `via Ditto`, with automatic secret masking and automatic background OCR/QR indexing.
  * Imported items land at the top of history (preserving relative chronological order within the import) with a pre-import storage budget warning; existing duplicates are skipped without modifying current vault entries.
  * Older/incompatible `Ditto.db` schemas are skipped with a clear message; `Rich Text Format` / `HTML Format` payloads are preserved for text clips (except secret-classified ones), and `CF_HDROP` file lists remain deferred to Phase 2.

---

## License

This project is licensed under the [MIT License](LICENSE).
