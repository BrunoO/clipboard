# TODO: Planned Text & Image Transformations

Follow-up batch of high-utility text and image transformations (zero new crate dependencies; image actions reuse existing primitives in `src/script.rs` / `image` crate).

## Text Transformations (Tier 2)

- [ ] **Extract URLs** (`extract_urls` · Category: `Url`)
  - **Behavior:** Extracts all `http://` and `https://` URLs from free-form text or logs (trimming trailing sentence punctuation like `.`, `,`, `)`, `]`, `;`), preserving first-seen order, one URL per line. Return a count summary (e.g. `4 URLs`).
  - **Applicability:** Applies when text contains `http://` or `https://` and extraction yields at least 1 valid URL (and the input is not already a single bare URL).
  - **Workbench chain example:** *Extract URLs → Deduplicate Lines → Strip Tracking Parameters*.

- [ ] **Extract Emails** (`extract_emails` · Category: `Cleanup` or `Lines`)
  - **Behavior:** Extracts email addresses from free-form text, headers, or notes, preserving first-seen order, one address per line. Return a count summary (e.g. `3 emails`).
  - **Applicability:** Applies when text contains `@` and extraction yields at least 1 valid email address (and the input is not already a single bare email).
  - **Workbench chain example:** *Extract Emails → Deduplicate Lines → Join Lines with Semicolon*.

- [ ] **Trim Each Line** (`trim_each_line` · Category: `Cleanup`)
  - **Behavior:** Strips leading and trailing horizontal whitespace from every line while preserving line breaks and internal spacing/alignment (distinct from `CollapseWhitespace`, which flattens newlines).
  - **Applicability:** Applies when at least one line starts or ends with whitespace (so it never clutters already-clean text).

- [ ] **Smart Quotes → Straight Quotes** (`straighten_quotes` · Category: `Cleanup`)
  - **Behavior:** Converts typographic curly quotes and guillemets (`“`, `”`, `„`, `«`, `»` → `"` and `‘`, `’`, `‚` → `'`) into plain ASCII quotes for pasting from documents or chat apps into code, JSON, or SQL.
  - **Applicability:** Applies only when the text contains at least one smart/typographic quote character.

- [ ] **Sort Lines (Z–A)** (`sort_lines_desc` · Category: `Lines`)
  - **Behavior:** Case-insensitive reverse alphabetical sort of lines (direct companion to `SortLinesAsc`).
  - **Applicability:** Multiline text (`text.contains('\n')`).

- [ ] **Reverse Line Order** (`reverse_lines` · Category: `Lines`)
  - **Behavior:** Reverses the order of lines top-to-bottom (useful for chronological logs or pasted lists).
  - **Applicability:** Multiline text (`text.contains('\n')`).

## Image Transformations — Tier A (Built-In 1-Click Actions)

Expose a built-in `ImageTransform` catalog in the image card `⋯` / context menu (reusing the pixel/geometry primitives already implemented in `src/script.rs`, bounded by `MAX_IMAGE_PIXELS` and keeping the stored original unchanged).

- [ ] **Resize & Optimize**
  - [ ] **Downscale Retina (50%)** — halves 2× HiDPI captures with light `sharpen()` so UI text stays crisp *(only shown when `width >= 1200` or `height >= 1200`)*.
  - [ ] **Fit to Max 1280px (PR / Docs)** — proportionally downscales wide captures for tickets, PRs, and documentation *(only shown when `width > 1280` or `height > 1280`)*.
  - [ ] **Fit to Max 800px (Chat / Email)** — compact downscale for messaging and email *(only shown when `width > 800` or `height > 800`)*.
- [ ] **Cleanup & Framing**
  - [ ] **Auto-Trim Uniform Borders** — strips uniform solid-color margins around cropped UI elements (`auto_crop`).
  - [ ] **Presentation Frame (Pad + Rounded Corners)** — adds clean padding and rounded corners in 1 click (`pad` + `round_corners`).
  - [ ] **Flatten onto White / Dark Background** — composites transparent PNGs onto an opaque background so they render cleanly in slides, Word, or chat (`flatten`).
- [ ] **Orientation**
  - [ ] **Rotate 90° CW / CCW** (`rotate90` / `rotate270`).
  - [ ] **Flip Horizontal** (`flip_horizontal`, e.g., un-mirroring webcam snapshots).
- [ ] **Readability & Accessibility** *(see also `docs/FEATURE_IMAGE_TRANSFORMATIONS.md`)*
  - [ ] **Grayscale** & **Whiteboard / Print B&W** (`contrast` + `threshold`).
  - [ ] **Invert Colors** — quick light ↔ dark adaptation for slides and docs.
  - [ ] **Color-Blindness Preview & Daltonization Presets** (`color_matrix` for Deuteranopia / Protanopia / Tritanopia).
- [ ] **Developer Export**
  - [ ] **Copy as Base64 Data URI** — copies `data:image/png;base64,...` to the text clipboard for HTML/CSS/Markdown/email embeds.

## Image Transformations — Tier B (Interactive Redact & Crop in Quick Look)

Focused interactive tools inside the Quick Look image preview (or an Image Workbench mode) that cannot be expressed as 1-click presets:

- [ ] **Interactive Redact (Solid Blackout / Pixelate / Blur)**
  - Drag one or more rectangles over sensitive fields (emails, tokens, names, browser tabs) with Undo/Redo.
  - Default to **Solid Blackout** for true irreversible redaction (with Pixelate / Blur as softer visual options for low-risk context).
  - Flatten destructively into pixels on Copy or Save as New Card (never leaving removable overlays and never overwriting the original vault entry).
- [ ] **Interactive Crop**
  - Drag a crop rectangle directly in Quick Look with live pixel dimensions (`W×H`) and Copy / Save as New Card actions.
- [ ] **Future OCR Synergy: Auto-Redact Detected Secrets / Emails**
  - Leverage native OCR word bounding boxes (macOS Vision / Windows `Windows.Media.Ocr`) to suggest one-click solid blackout boxes over detected emails, phone numbers, or secret patterns.

## Integration Checklist

- [ ] Implement pure text functions and applicability helpers in `src/transform/text.rs` (Tier 2)
- [ ] Extract shared image pixel/geometry helpers from `src/script.rs` into a shared image transform module (Tier A/B)
- [ ] Register variants, applicability, and menu/Quick Look UI wiring
- [ ] Add English & French labels, tooltips, and toasts in `src/i18n.rs`, `locales/en.json`, and `locales/fr.json`
- [ ] Add unit tests (conversion + applicability positive/negative cases + bounds checks)
- [ ] Update the transform reference in `README.md`
- [ ] Verify `cargo fmt -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test --all-targets`
