# Feature Ideas & High-Value Use Cases

Product backlog of high-value user workflows beyond basic clipboard capture and text search, aligned with **CipherClipboard**'s core strengths: offline-first privacy, encrypted local storage (`SQLCipher`), developer ergonomics, and lightweight Rust/egui execution.

---

## High-Value Use Cases (Ordered by Impact vs. Effort)

### 1. Offline Diff — *"What changed between these two things I just copied?"*
- **User pain:** Comparing two versions of a JSON payload, config file, SQL query, or paragraph currently requires pasting into an online diff tool (risking data leaks) or creating scratch files in an editor.
- **Proposed UX:** On any text/code card's `⋯` menu (or `Cmd/Ctrl+D`), offer **Compare with latest** and **Compare with previous**, opening an inline line-by-line unified diff (additions/removals highlighted) 100% offline.
- **Implementation notes:** Self-contained pure-Rust LCS/Myers line diff (~60–100 lines, zero new crate dependencies); block or require explicit reveal for masked `Secret` entries.

### 2. Quick Look (`Space`) — *"Let me read this long clip or zoom this screenshot without opening Workbench"*
- **User pain:** History cards cap previews (~180 chars / 8 code lines) to keep the list scannable. Users often want to read a full 80-line log, copy a specific sub-selection, or inspect a screenshot closely without launching the Transform Workbench.
- **Proposed UX:** Pressing `Space` on the selected card opens a fast read-only preview modal (full syntax-highlighted code / scrollable selectable text / zoomed image + extracted OCR text + QR payloads); `Space` or `Esc` closes it immediately.
- **Implementation notes:** Reuses existing `code::highlight_code`, `search_highlight`, and `ImageTextureCache`; respects `Secret` masking unless revealed.

### 3. Offline Smart Inspectors — *"Decode this without pasting secrets into random websites"*
- **User pain:** Developers routinely paste JWTs, Unix timestamps (`1733684400`), URL-encoded query strings, or Base64 blobs into public web tools (`jwt.io`, `epochconverter.com`, `crontab.guru`), leaking tokens and internal data.
- **Proposed UX:** Just as cards already enrich **Colors** (swatches + RGB/HSL) and **URLs** (host + Open), surface compact offline inline details:
  - **Unix timestamp (seconds/milliseconds):** Local + UTC human-readable timestamp and relative time with one-click copy.
  - **JWT:** Decoded header/payload JSON preview + expiry status (`Expires in 42m` / `Expired 2h ago`), gated behind reveal when classified as `Secret`.
  - **Base64 / URL query params:** Offline decoded preview or parameter breakdown.
- **Implementation notes:** Reuse `jiff` (already in `Cargo.toml`) for timestamp formatting and `serde_json` + in-tree Base64 decoding (`src/transform/text.rs`) for JWT inspection.

### 4. Parameterized Snippets — *"Reuse my pinned commands/prompts with fill-in-the-blanks"*
- **User pain:** Pinned items (`ssh`, `kubectl`, SQL queries, AI prompts, email replies) often need 1–2 small substitutions each time (`{{env}}`, `{{branch}}`, `{{ticket}}`, `{{date}}`, `{{clipboard}}`).
- **Proposed UX:**
  - Built-in dynamic tokens (`{{date}}`, `{{iso_date}}`, `{{uuid}}`, `{{clipboard}}`) expand automatically on copy.
  - Named placeholders (`{{host}}`, `{{env}}`) pop a lightweight inline fill-in dialog, then copy/auto-paste the expanded result.
- **Implementation notes:** Builds directly on the **Pinned** tab and existing `PasteNext` / `auto_paste` flow.

### 5. Multi-Select Merge — *"Combine several clips I just copied into one paste"*
- **User pain:** Copying 4–5 items from different tabs or documents and pasting them one by one (or assembling them in a scratchpad) just to build a list.
- **Proposed UX:** `Shift+Click` / `Cmd/Ctrl+Click` to select multiple cards → **Copy Combined** (newline, comma, or bullet-list separator), **Pin Selected**, or **Delete Selected**. Complements **Paste Next** (sequential pasting) with "paste all at once."

### 6. Date Section Headers & Search Filter Tokens — *"That thing I copied yesterday afternoon"*
- **User pain:** Scrolling a flat list when you remember *when* or *where* you copied something rather than the exact words.
- **Proposed UX:**
  - Subtle inline date dividers (**Today**, **Yesterday**, **This Week**, **Older**) in the History list.
  - Optional structured search tokens (`is:pinned`, `has:ocr`, `has:qr`, `from:chrome`) layered cleanly on top of multi-term AND search.

### 7. Redacted Image Copy — *"Safe screenshot sharing"*
- **User pain:** Code/log transforms already redact secrets (`Prepare Code/Log for AI`), and image indexing already flags `ocr_looks_secret`, but sharing a screenshot containing an API key or email still requires an external image editor to blur sensitive regions.
- **Proposed UX:** A quick **Blur / Pixelate region** tool (or one-click redaction of OCR-detected secret bounding boxes on macOS/Windows) inside the Transform Workbench.

---

## Remaining Quick Polish Items

- **Shell History Import search polish** (`src/app/shell_history_import.rs`): Reuse `search_highlight` (multi-term AND / `"quoted phrases"`) to highlight matches in command cards, shift long collapsed commands around the match, and display a live match count in the search bar.
- **Password Forge keyboard regeneration** (`src/app/generator_view.rs`): Add `Cmd/Ctrl+R` (or `Space` when not typing) to regenerate a fresh password/passphrase without reaching for the mouse.
- **Keyboard Shortcuts starter card** (`docs/KEYBOARD_SHORTCUTS.md`): Document the new Transform Workbench shortcuts (`Cmd/Ctrl+F`, `Enter` in filter box, `Cmd/Ctrl+Enter`).

---

## Top 3 Recommended Starting Points

1. **Quick Look (`Space`)** — Eliminates the primary friction of truncated cards immediately.
2. **Offline Diff (`Compare with latest/previous`)** — High-value developer utility with zero external dependencies.
3. **Offline Smart Inspectors (Unix timestamps + JWTs)** — Reinforces CipherClipboard's offline, privacy-first positioning.
