# Minimum Supported Rust Version (MSRV)

CipherClipboard's Minimum Supported Rust Version is declared in [`Cargo.toml`](Cargo.toml):

```toml
rust-version = "1.95"
```

## Policy

- **MSRV: 1.95.** The project compiles and its test suite passes on Rust **1.95** and newer.
- The `rust-version` field is the single source of truth. Cargo and `rustup` use it to warn or
  fail when a toolchain older than the MSRV is selected, and it is what CI and release tooling
  rely on. A separate toolchain pin is intentionally **not** committed (there is no
  `rust-toolchain.toml`), so contributors use whatever stable toolchain they have as long as it
  is at or above the MSRV.
- **Bumping the MSRV** is a deliberate change: it must be reflected in `Cargo.toml`
  (`rust-version`), justified in the PR/commit description, and verified across the CI matrix
  (Linux, macOS, Windows) before merge. A version that drops support for a toolchain still in
  common use is avoided.
- **Dependencies** follow the same rule: a dependency may only be added or upgraded if it still
  builds on the MSRV. `cargo tree` / `cargo deny` are used to keep the graph free of MSRV-breaking
  pulls.

## Verifying locally

```bash
# Confirm the declared MSRV matches this document
grep -n 'rust-version' Cargo.toml

# Build and test with the current toolchain (must be >= 1.95)
cargo build --locked
cargo test --all-targets --locked
```

To test against the exact MSRV toolchain:

```bash
rustup toolchain install 1.95
rustup run 1.95 cargo build --locked
rustup run 1.95 cargo test --all-targets --locked
```
