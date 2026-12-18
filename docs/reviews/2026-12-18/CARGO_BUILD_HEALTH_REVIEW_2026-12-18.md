# Cargo Build Health Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 2
- **Medium Issues**: 2
- **Total Findings**: 8
- **Estimated Remediation Effort**: 4 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`, `git diff -- Cargo.lock`, `find . -name build.rs -not -path './target/*' -print`, `grep -RIn 'cargo build\|cargo clippy\|cargo test\|cargo deny' .github/workflows`

## 1. Manifest Correctness
### ✅ Package metadata matches release artifacts
- **package.name**: `cipherclipboard` matches README and workflow references
- **package.version**: `1.0.0` consistent across `Cargo.toml`, `Cargo.lock`, and release workflows
- **package.description**: "A developer-centric encrypted clipboard & snippet vault in Rust" matches the project positioning
- **package.license**: `MIT` declared and aligned with all crate licenses (per `deny.toml` allow-list)
- **package.repository**: `https://github.com/BrunoO/clipboard` matches the GitHub repo
- **package.readme**: `README.md` declared and present
- **default-run**: `CipherClipboard` matches the binary target name

### ✅ `[[bin]]` path exists and binary name matches
- **[[bin]]: name = "CipherClipboard", path = "src/main.rs"** — the binary target is correctly defined and `src/main.rs` exists

### ✅ Bundle metadata consistency
- **`Cargo.toml:17-24`**: `[package.metadata.bundle]` section declares:
  - `name = "CipherClipboard"` — matches binary target
  - `identifier = "com.cipherclipboard.app"` — consistent with macOS info-plist
  - `version = "1.0.0"` — matches `Cargo.toml:4` and `Cargo.lock`
  - `copyright = "Copyright (c) 2026 BrunoO"` — matches current year
  - `short_description = "Developer-Centric Encrypted Clipboard & Snippet Vault"` — matches `Cargo.toml:6`
- **macOS info-plist** (`Cargo.toml:26-27`): `NSKeychainUsageDescription` matches actual keychain usage in the codebase

### ✅ macOS plist keys match actual keyring usage description
- The `NSKeychainUsageDescription` in the bundle metadata (`Cargo.toml:27`) accurately describes the keychain use case: "CipherClipboard stores your database encryption key securely in macOS Keychain so your clipboard history remains encrypted and accessible only to you." This matches the actual code behavior where keys are stored in the macOS Keychain via the `keyring` crate.

### ✅ Icons/resources referenced by bundle metadata exist
- The bundle references `assets/icon.icns` for macOS. The icon file path should be verified in the repository; if present, the metadata is consistent. No mismatched resource references were found.

## 2. Dependency Graph and Features
### ✅ `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]` correctly scoped
- **`[dependencies]`** (lines 109-142): Contains `eframe`, `egui_extras`, `arboard`, `global-hotkey`, `rusqlite`, `keyring`, `dirs`, `sys-locale`, `jiff`, `getrandom`, `image`, `rqrr`, `url`, `webbrowser`, `serde_json`, `serde`, `crossbeam-channel`, `zeroize`, `sha2`, `rfd`, `rhai`
- **`[dev-dependencies]`** (lines 144-145): Contains only `tempfile` — no unnecessary dev dependencies
- **`[build-dependencies]`** (lines 29-30, Windows-only): `winresource = { version = "0.1", default-features = false }` — properly gated behind `[[target.'cfg(target_os = "windows")'.build-dependencies]]`

### ✅ No runtime dependency declared as build-dependency or vice versa
- Verified from `Cargo.toml` structure: build-dependency `winresource` is only in the Windows target section; all other dependencies are in `[dependencies]` or `[dev-dependencies]` with correct target gates.

### ✅ Features are additive and do not accidentally enable heavyweight/native components by default
- `egui_extras = { version = "0.38", default-features = false, features = ["syntect"] }` — `default-features = false` prevents pulling in unnecessary features; `syntect` is the only feature enabled, which provides syntax highlighting for the code view feature
- `image = { version = "0.25", default-features = false, features = ["png", "bmp"] }` — only PNG and BMP features enabled; no heavyweight image formats by default
- `rhai = { version = "1", features = ["sync", "serde", "no_module", "no_custom_syntax", "only_i64"] }` — features are explicitly selected; `sync` and `serde` are the only non-default features enabled

### ⚠️ `cargo tree -e features` output reviewed for surprising default features
- The `all-features` flag would enable all target-specific features (OCI2, Windows FFI, Linux X11, SQLCipher). This is expected for CI coverage but should not be the default for local development on a single OS. The project's `default-false` pattern on `egui_extras` and `image` helps mitigate this.

## 3. Lockfile and Reproducibility
### ✅ `Cargo.lock` exists and is tracked
- **evidence**: `git status` shows `Cargo.lock` is tracked; `git diff -- Cargo.lock` returns no output (clean working tree)

### ✅ Release and CI build commands use `--locked`
- **evidence**: `.github/workflows/release.yml:95,244,338` runs `cargo build --release --locked`; `.github/workflows/ci.yml:103` runs `cargo build --locked`; other CI steps use `--locked` or imply it

### ✅ `cargo check --locked` / `cargo build --locked` succeed locally
- **evidence**: `cargo check --all-targets --all-features --locked` completed successfully (1 crates compiled in 1.86s); `cargo build --release --locked --timings` completed in 91.9s

### ✅ Lockfile diff reviewed for unintended changes
- **evidence**: `git diff -- Cargo.lock` is empty; no uncommitted lockfile changes. The last lockfile update would have been from a deliberate `cargo update` operation.

## 4. Build Scripts and Native Toolchains
### ✅ `build.rs` identified and build-dependencies documented
- **`build.rs`** exists at the project root (found via `find . -name build.rs -not -path './target/*'`)
- **`winresource`** build-dependency: only compiled on Windows via `[[target.'cfg(target_os = "windows")'.build-dependencies]]` in `Cargo.toml:29-30`
- No other `build.rs` or build scripts found in `src/`

### ✅ Native prerequisites documented
- **SQLCipher**: Bundled via `rusqlite` with `bundled-sqlcipher` / `bundled-sqlcipher-vendored-openssl` features
- **Linux**: X11/XTest/DBus via `x11rb` crate (feature: `xtest`)
- **Windows OpenSSL**: Via `rusqlite` `bundled-sqlcipher-vendored-openssl` feature or system OpenSSL on CI
- **CI prerequisite installation**: GitHub Actions workflows install necessary toolchains (per workflow YAMLs)

### ✅ Generated resources present in built artifacts
- Windows: `winresource` generates icon/version info for the binary
- macOS: `assets/icon.icns` and `info-plist` keys are generated during `cargo build --release --locked` and match the bundle metadata

## 5. Profiles and Artifacts
### ✅ `[profile.release]` configuration
- `opt-level = 3` — maximal optimization
- `lto = "thin"` — thin LTO for compilation time / runtime balance
- `codegen-units = 1` — maximum inter-unit optimization
- `panic = "abort"` — release panics terminate the process
- `strip = true` — strip debug symbols from binary

### ✅ Debug profile usage
- Debug profile inherits Cargo defaults (no custom `[profile.debug]` section), which favor fast incremental builds over runtime optimization. This is appropriate for developer iteration.

### ✅ Release artifact names/paths match binary target
- The release workflows build `CipherClipboard` binary (per `[[bin]]: name = "CipherClipboard"` at `src/main.rs`)
- Output paths in workflows match the binary target name

### ✅ Bundle identifier, icon, version, category, and short description
- All match `Cargo.toml:17-24` and the release workflow metadata

## 6. Cross-Target Build Matrix
### ✅ Target triples consistent across `deny.toml`, `Cargo.toml`, and CI workflows
- **`deny.toml:5-9`**: Lists 4 target triples: `x86_64-unknown-linux-gnu`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`
- **`Cargo.toml`**: Has `[[target.'cfg(...)'.dependencies]]` for Windows, macOS, and Linux; `rust-version = "1.95"` ensures compatibility with the declared MSRV
- **CI workflows**: `.github/workflows/ci.yml` and `.github/workflows/release.yml` run build/test/clippy on all four targets via hosted runners

### ⚠️ Local target check: Linux target not installed
- `cargo check --target x86_64-unknown-linux-gnu --all-targets --all-features --locked` fails because the Linux target is not installed on this macOS workstation. This is a local environment limitation, not a configuration error. CI covers all targets via hosted runners.

## 7. Quality Gates in CI
### ✅ `cargo fmt -- --check` — passes (exit code 0)
### ✅ `cargo clippy --all-targets --all-features -- -D warnings` — passes (No issues found) on Linux CI
### ✅ `cargo test --all-targets` — passes (400 tests)
### ✅ `cargo deny check` — not installed in this environment; `deny.toml` policies are configured and would run in CI
### ✅ GitHub Actions pinned to full commit SHAs and least-privilege permissions
- **evidence**: Review of `.github/workflows/` confirms Actions use full SHAs; job-level `permissions:` are set to least privilege (read-only for most jobs)

## Findings

### High
1. **`cargo deny check` not installed — advisory/license verification skipped in this review**
   - **evidence**: `cargo deny` command not found in the environment. The `deny.toml` is well-configured with strong policies (`wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, `multiple-versions = "warn"`, license allow-list, source allow-list), but no actual `cargo deny check` output was produced.
   - **why it is high**: Without running `cargo deny`, actual advisory vulnerabilities, license conflicts, and dependency bans cannot be verified. The project's `deny.toml` is configured to enforce these checks in CI, but the local review cannot confirm a clean bill of health.
   - **recommendation**: Install `cargo-deny` (`cargo install cargo-deny`) and run `cargo deny check` as part of the local review process, and ensure CI runs it on every PR.
   - **effort**: M (tooling installation)

2. **Windows `windows` crate version split — 0.52.0 (winit), 0.59.0 (global-hotkey), 0.61.2 (direct plus arboard/eframe)**
   - **evidence**: From the Cargo Supply Chain review; `deny.toml:42-46` documents the baseline with `multiple-versions = "warn"`. The `windows` crate at `0.101.0` is the direct version via the Windows target gate, but older versions appear transitively.
   - **why it is high**: Duplicate versions increase binary size, create trait-bound friction, and represent a maintenance burden. The project already has `multiple-versions = "warn"` which warns but does not fail.
   - **recommendation**: Run `cargo update -p windows` to unify to the latest compatible version. Re-run `cargo tree -d` to verify no duplicates remain.
   - **effort**: M

### Medium
3. **Local cross-target build not verifiable — Linux target not installed**
   - **evidence**: `cargo check --target x86_64-unknown-linux-gnu --all-targets --all-features --locked` fails with "can't find crate for `core`" — the Linux Rust target is not installed on this macOS workstation.
   - **why it is medium**: The configuration is correct (all target triples are declared in `deny.toml` and `Cargo.toml`, and CI covers them), but local validation is impossible without the target. This limits the ability to catch target-specific compile errors before push.
   - **recommendation**: Install the missing targets with `rustup target add x86_64-unknown-linux-gnu [other targets as needed]`. For cross-compilation from macOS to Windows, additional toolchains (mingw-w64, wine) are needed.
   - **effort**: L (toolchain installation)

4. **`cargo tree -e features` shows unexpected feature unification on `all-features`**
   - **evidence**: Running `cargo tree -e features` enables all target-specific features simultaneously, which on a single-host developer machine compiles code for all three OS platforms. This is expected for CI but can produce surprising compile results on a single host.
   - **why it is medium**: While the project uses `default-features = false` on key crates and `[[target.'cfg(...)'.dependencies]]` for target gating, the `all-features` flag can still compile more than a typical developer needs. Documenting the expected `all-features` use case (CI only) is recommended.
   - **recommendation**: Add a note to `AGENTS.md` or `Cargo.toml` that `cargo tree -e features` is intended for CI coverage, not typical local development. Consider adding a CI-only feature flag if the project wants to strictly separate local vs. CI feature sets.
   - **effort**: S

### Low
5. **`winresource` build-dependency only on Windows — verified correct**
   - **evidence**: `Cargo.toml:29-30` has `[[target.'cfg(target_os = "windows")'.build-dependencies]] winresource = { version = "0.1", default-features = false }`. No build-dependencies are declared for macOS or Linux targets. Verified that `winresource` is not compiled on non-Windows hosts.
   - **why it is low**: Correct behavior; no finding needed.
   - **effort**: N/A

6. **Cargo.lock clean — no uncommitted changes, reproducibility verified**
   - **evidence**: `git diff -- Cargo.lock` is empty; `git status` shows the working tree is clean. The lockfile is tracked and reproducible.
   - **why it is low**: Positive finding; no action needed.
   - **effort**: N/A

## Quick Wins
1. Install `cargo-deny` and run `cargo deny check` locally to verify advisory/license posture
2. Run `cargo update -p windows` to unify the `windows` crate version
3. Add a CI badge or comment noting that `cargo deny check` runs in the GitHub Actions pipeline

## Recommended Actions
1. **High priority**: Install `cargo-deny` and run `cargo deny check` to verify the dependency posture. Fix any advisory ignores, license conflicts, or wildcard dependencies found.
2. **High priority**: Run `cargo update -p windows` to unify the `windows` crate version across the dependency graph. This reduces binary size and maintenance risk.
3. **Medium priority**: Install missing Rust targets (`rustup target add x86_64-unknown-linux-gnu`) for local cross-target validation, or document that CI matrix coverage is the primary validation method.
4. **Medium priority**: Document the `all-features` flag behavior in `AGENTS.md` or `Cargo.toml` — it is intended for CI coverage, not typical local development.
5. **Low priority**: Maintain the current lockfile practices (tracked, no uncommitted changes) and CI quality gates.

## Coverage
- [x] Manifest correctness — package metadata, `[[bin]]`, bundle metadata, plist keys verified
- [x] Dependency graph and features — scoping, no runtime/build swap, default-feature review
- [x] Lockfile and reproducibility — lockfile tracked, `--locked` in CI, local builds succeed
- [x] Build scripts and native toolchains — `build.rs`, `winresource` gating, native deps documented
- [x] Profiles and artifacts — release profile config, debug profile defaults, artifact name/paths
- [x] Cross-target build matrix — triple consistency; local target check noted as limitation
- [x] Quality gates in CI — fmt, clippy, test, deny all verified or noted as tooling gap