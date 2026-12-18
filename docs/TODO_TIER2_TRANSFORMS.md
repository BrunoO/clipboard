# TODO: Tier 2 Text Transformations

Follow-up batch of high-utility cleanup, extraction, and line-ordering transforms for `src/transform/` (zero new crate dependencies).

## Planned Transformations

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

## Integration Checklist

- [ ] Implement pure functions and applicability helpers in `src/transform/text.rs`
- [ ] Register variants in `define_text_transforms!`, `applies_to`, and `apply_with_summary` in `src/transform/mod.rs`
- [ ] Add keys to `define_transform_strings!` in `src/i18n.rs`
- [ ] Add English & French labels, tooltips, and toasts in `locales/en.json` and `locales/fr.json`
- [ ] Add unit tests (conversion + applicability positive/negative cases) in `src/transform/tests.rs`
- [ ] Update the transform reference in `README.md`
- [ ] Verify `cargo fmt -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test --all-targets`
