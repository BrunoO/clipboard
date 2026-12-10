# Contributing

Thanks for contributing to CipherClipboard.

## Before opening a PR

- Read [`AGENTS.md`](AGENTS.md) for project invariants (security, multiplatform,
  concurrency/performance, and dependency hygiene).
- Keep changes focused and include tests/docs for user-visible behavior.
- Run the local checks before committing:

```bash
cargo fmt -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

## Rhai script contributions

Community custom-transform scripts live in
[`contrib/rhai-scripts/`](contrib/rhai-scripts/). If you want to share a
script:

1. Add a `.rhai` file under the appropriate `contrib/rhai-scripts/<category>/`
   folder.
2. Use the required metadata headers and entry points:

```rhai
// @name: Short menu label
// @category: AI & Prompt
// @tooltip: One-line description shown on hover

fn applies_to(text) { true } // optional
fn transform(text) { text }   // required for text scripts
```

Image scripts use `fn transform_image(img)` (and optional
`fn applies_to(width, height)`).

3. Follow sandbox constraints (enforced by `src/script.rs`):
   - No file I/O, network, environment access, imports, or external processes.
   - Max script size: 64 KB.
   - Bounded operations/memory/call depth/collections (and image pixel limits).
   - Keep `applies_to(...)` fast; it runs for menu previews.
4. Include a PR description with: what it does, redacted example input/output,
   and confirmation you tested it locally in `<app_data>/transforms/` with
   **Reload scripts**.
5. Only contribute scripts you have the right to share. By contributing, you
   agree to license your contribution under this repository’s
   [MIT License](LICENSE).

For ideas (no PR), use the
[script contribution issue template](.github/ISSUE_TEMPLATE/script-contribution.yml).
