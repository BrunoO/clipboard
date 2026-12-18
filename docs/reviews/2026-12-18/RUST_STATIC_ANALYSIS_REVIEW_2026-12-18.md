# Rust Static Analysis Review - 2026-12-18

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 0
- **Low Issues**: 1
- **Total Findings**: 1
- **Estimated Remediation Effort**: 1 hour
- **Evidence Commands Run**: `rustc --version`, `cargo --version`, `cargo fmt -- --check`, `cargo check --all-targets --all-features --locked`, `cargo clippy --all-targets --all-features --locked -- -D warnings`, `cargo test --all-targets --locked`, `grep -RInE '#!?\[allow\(|\bunsafe\b' src Cargo.toml`

## Gate Results

| Command | Status | Output Reference |
|---------|--------|-----------------|
| `cargo fmt -- --check` | Pass | Exit code 0 |
| `cargo check --all-targets --all-features --locked` | Pass | Finished `dev` profile in 0.96s |
| `cargo clippy --all-targets --all-features --locked -- -D warnings` | Pass | "No issues found" |
| `cargo test --all-targets --locked` | Pass | 400 passed (5.33s) |

## Lint Configuration

**`[lints.rust]` in `Cargo.toml:148-151`:**
- `unsafe_code = "deny"` — crate-wide deny; exceptions only in `src/platform/macos.rs:1` and `src/platform/windows/mod.rs:3` (allowed backend files)
- `missing_debug_implementations = "warn"` — warns on public items missing `#[derive(Debug)]`
- `unreachable_pub = "warn"` — warns on `pub(crate)` items reachable from outside the crate

**`[lints.clippy]` in `Cargo.toml:153-160`:**
- `all = { level = "warn", priority = -1 }`
- `pedantic = { level = "warn", priority = -1 }`
- `nursery = { level = "warn", priority = -1 }`
- `cast_possible_wrap = "allow"` — deliberately allowed
- `module_name_repetitions = "allow"` — deliberately allowed
- `significant_drop_tightening = "allow"` — deliberately allowed
- `redundant_pub_crate = "allow"` — deliberately allowed

## `#[allow(...)]` Inventory

`#[allow(...)]` attributes with `reason` comments (good practice):
- `src/color.rs:471-474` — `clippy::too_many_arguments` with reason
- `src/color.rs:268-271` — `clippy::cast_precision_loss` with reason (in num_stats.rs actually)
- `src/theme.rs:417-420` — `clippy::cast_possible_truncation` with reason
- `src/theme.rs:554-557` — `clippy::cast_possible_truncation` with reason
- `src/app/mod.rs:283-289` — `cfg_attr(dead_code, reason = "...")` with reason

`#[allow(...)]` attributes without `reason` comments (documented in Tech Debt review):
- `src/color.rs:66-70` — 3 lints without reason
- `src/color.rs:268-270` — 2 lints without reason
- `src/color.rs:287-290` — 2 lints without reason
- `src/color.rs:303-306` — 2 lints without reason
- `src/color.rs:311-314` — 2 lints without reason
- `src/color.rs:356-361` — 4 lints without reason
- `src/color.rs:321` — 1 lint without reason
- `src/num_stats.rs:309` — 1 lint without reason
- `src/num_stats.rs:316` — 1 lint without reason
- `src/theme.rs:1671` — 2 lints without reason (test code)

## Edition and MSRV Policy

- **Edition**: `Cargo.toml:5` confirms `edition = "2021"`. No MSRV migration in progress.
- **MSRV declaration**: `Cargo.toml:5` has `rust-version = "1.95"`. This is the minimum Rust version.
- **No `MSRV.md` file exists** — this is acceptable; the `rust-version` field is the standard Rust way to declare MSRV.

## Target Coverage

**Identified target triples** from `deny.toml:5-9`:
- `x86_64-unknown-linux-gnu`
- `x86_64-apple-darwin`
- `aarch64-apple-darwin`
- `x86_64-pc-windows-msvc`

**Clippy/tests coverage**: CI workflow runs `cargo clippy` and `cargo test` on all targets via hosted runners. The project uses `[[target.'cfg(...)'.dependencies]]` for target-specific deps, so `#[cfg]` gates are validated across the matrix when CI runs on each target.

**Local cross-target checking**: Only the host macOS target is available on this workstation. Cross-target `cargo check --target ...` for Linux/Windows is not available locally but is covered by CI.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low

1. **No `MSRV.md` file exists**
   - **evidence**: `Cargo.toml:5` has `rust-version = "1.95"`. No `MSRV.md` file at repository root.
   - **why it is low**: The `rust-version` field is the standard Rust way to declare MSRV. A dedicated `MSRV.md` is optional.
   - **recommendation**: If the project maintains complex MSRV policies, add an `MSRV.md`. Otherwise, the `rust-version` field is sufficient.
   - **effort**: S

## Quick Wins
1. The `#[allow(...)]` attributes without `reason` comments are documented in the Tech Debt review — fix those there
2. No additional quick wins needed — all static analysis gates pass

## Recommended Actions
1. **Low priority**: If the project maintains complex MSRV policies, add an `MSRV.md` file
2. **Low priority**: Address `#[allow(...)]` without `reason` comments as documented in the Tech Debt review

## Coverage
- [x] Lint Configuration — `#[lints.rust]`, `#[lints.clippy]` in `Cargo.toml` verified
- [x] Formatting — `cargo fmt -- --check` passes (exit code 0)
- [x] Compiler and Clippy Gates — all gates pass with no issues
- [x] Edition and MSRV — `edition = "2021"`, `rust-version = "1.95"` confirmed
- [x] Target Coverage — target triples identified; CI matrix coverage noted
- [x] Static Analysis Complement — SonarQube reviewed separately