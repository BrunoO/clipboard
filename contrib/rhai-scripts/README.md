# Community Rhai Scripts

This folder is a curated place for community-contributed **Rhai** scripts that
work with CipherClipboard’s sandboxed custom transform engine.

> **Review before installing.** Scripts run inside CipherClipboard’s Rhai
> sandbox (no filesystem/network/env access, bounded limits), but you should
> still read a script before using it. Only install scripts you understand and
> trust.

## How to install a script

1. Download/copy a `.rhai` file from this folder.
2. Place it in your CipherClipboard transforms directory:
   - **macOS:** `~/Library/Application Support/cipherclipboard/transforms/`
   - **Windows:** `%APPDATA%\cipherclipboard\transforms\`
   - **Linux:** `~/.local/share/cipherclipboard/transforms/`
3. In CipherClipboard, open **Settings → Developer Tools → Custom Transform
   Scripts (Rhai)** and click **Reload scripts** (or restart the app).

The script will appear in the transform menu when its `applies_to(...)` (if any)
matches the current clipboard item.

## Script format (required)

CipherClipboard loads `*.rhai` files (see `src/script.rs` and
[`docs/RHAI_SCRIPT_PROMPT.md`](../../docs/RHAI_SCRIPT_PROMPT.md)).

Text scripts:

```rhai
// @name: My Transform
// @category: Custom
// @tooltip: One-line description shown on hover

fn applies_to(text) {
    // optional: return true when this script should be offered
    true
}

fn transform(text) {
    // return the transformed string
    text
}
```

Image scripts:

```rhai
// @name: My Image Transform
// @category: Custom
// @tooltip: One-line description shown on hover

fn applies_to(width, height) {
    true
}

fn transform_image(img) {
    // img is a sandboxed Image handle
    img
}
```

## Constraints (must follow)

- Pure transformation only: **no file I/O, no network, no env vars, no imports**.
- Script file size limit: **64 KB** (`*.rhai`).
- Bounded execution: operation/memory/call-depth/collection limits apply (and
  image scripts are bounded by image pixel limits).
- Keep `applies_to(...)` fast (it runs for menu previews).
- Do not include secrets, tokens, personal data, or proprietary text in
  examples.

## Contributing a script

Please submit a PR adding your `.rhai` file under a category folder:

```text
contrib/rhai-scripts/
  ai-prompt/
  cleanup/
  developer/
  excel-table/
  image/
  powerbi/
```

Include in the PR description:

- What the script does and when to use it.
- Example input/output (redacted, no secrets).
- Confirmation that you tested it locally (copied into `<app_data>/transforms/`
  and reloaded).
- License confirmation: you have the right to contribute it, and you agree to
  license your contribution under this repository’s MIT license.

For small ideas (no PR), open a “Script contribution / idea” issue using the
GitHub issue template.
