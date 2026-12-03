# Cargo Build Health Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 8 (0 Critical, 0 High, 4 Medium, 4 Low)
- **Estimated Remediation Effort**: 3–5 hours
- **Evidence Commands Run**:
  - `cargo metadata --no-deps --format-version 1`
  - `cargo tree --locked --depth 1 -e features`
  - `cargo tree --locked --target x86_64-pc-windows-msvc --depth 1`
  - `cargo tree --locked --target aarch64-apple-darwin --depth 1`
  - `cargo tree --locked --target all -i winresource`
  - `cargo tree --locked --target x86_64-pc-windows-msvc -i openssl-src`
  - `find . -maxdepth 3 -name 'build.rs' -o -name 'rust-toolchain*' -o -name 'Cargo.lock' | grep -v './target/'`
  - `git ls-files Cargo.lock && head -n 20 Cargo.lock && wc -l Cargo.lock`
  - `grep -RIn 'cargo build\|cargo clippy\|cargo test\|cargo deny\|cache\|sccache\|--locked\|all-features' .github/workflows`
  - `grep -rn 'uses:' .github/workflows/`
  - `grep -rn 'allow(unsafe_code)\|#!\[allow' src/`
  - `grep -rn 'debug_assertions' src/`
  - `command -v cargo-deny && cargo deny --version || echo "cargo-deny: not installed"`
  - Baseline evidence from `baseline_evidence.txt` (HEAD `16fd0e4`, `rustc 1.100.0`, `cargo 1.100.0`): `cargo fmt -- --check` (EXIT=0), `cargo check` (8.78s, EXIT=0), `cargo clippy` (6.89s, EXIT=0), `cargo test` (217 passed, 0 failed, 15.01s, EXIT=0).
  - **Skipped commands**: `cargo build --release --locked` (skipped to avoid concurrent builds in the shared review pass), `cargo deny check` (`cargo-deny` is not installed in the local VM).

---

## Build Configuration Summary

| Dimension | Configuration | Evidence |
|---|---|---|
| Package / Binary | `cipherclipboard` v0.5.0 / `[[bin]] name = "CipherClipboard"` (`src/main.rs`) | `Cargo.toml:1-15`, `cargo metadata` |
| Edition / MSRV | Rust Edition `2021`, `rust-version = "1.95"` | `Cargo.toml:4-5` |
| Lockfile | `Cargo.lock` (format v4, 5,651 lines, tracked in Git) | `git ls-files Cargo.lock`, `Cargo.lock:1-3` |
| Crate Features | None declared (`"features": {}`) | `cargo metadata --no-deps --format-version 1` |
| Build Script | Single `build.rs` (Windows-only `winresource` embedding `assets/icon.ico` + version info) | `build.rs:1-22`, `Cargo.toml:29-30` |
| Release Profile | `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true` | `Cargo.toml:158-163` |
| Lint Policy | `unsafe_code = "deny"`, `missing_debug_implementations = "warn"`, `unreachable_pub = "warn"`, `clippy::{all,pedantic,nursery} = "warn"` | `Cargo.toml:143-155` |
| Target Config | `.cargo/config.toml` sets `rustflags = ["-A", "linker-messages"]` for `windows` + `msvc` | `.cargo/config.toml:5-6` |
| Bundling / Packaging | macOS `[package.metadata.bundle]` + `scripts/install-macos.sh`; Windows Inno Setup (`scripts/windows/setup.iss`), portable ZIP, MSIX (`scripts/windows/package-msix.ps1`); Linux tarball (`release.yml`) | `Cargo.toml:17-27`, `.github/workflows/release.yml` |
| Target Matrix (`deny.toml`) | `x86_64-unknown-linux-gnu`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc` | `deny.toml:4-9` |

*Note: CMake, git submodules, PCH, and clang-tidy are not applicable to this Cargo-native Rust project (except for a leftover obsolete `scripts/windows/openssl/CMakeLists.txt` noted in Low-1).*

---

## Command Results Table

| Command | Status | Key Output |
|---|---|---|
| `cargo metadata --no-deps --format-version 1` | Pass | `cipherclipboard` 0.5.0, edition 2021, `rust_version: "1.95"`, `default_run: "CipherClipboard"`, `features: {}`, targets: `CipherClipboard` (`bin`), `build-script-build` (`custom-build`) |
| `cargo tree --locked --depth 1 -e features` | Pass | Clean locked resolution; 20 direct host deps + 1 dev-dep (`tempfile`) |
| `cargo tree --locked --target x86_64-pc-windows-msvc --depth 1` | Pass | Resolves `windows-sys v0.61.2`, `windows v0.62.2`, `windows-core v0.62.2`, `raw-window-handle v0.6.2`, `rusqlite v0.43.0` (`bundled-sqlcipher-vendored-openssl`) |
| `cargo tree --locked --target aarch64-apple-darwin --depth 1` | Pass | Resolves `block2 v0.6.2`, `dispatch2 v0.3.1`, `objc2 v0.6.5`, `objc2-app-kit v0.3.2`, `objc2-foundation v0.3.2`, `raw-window-handle v0.6.2` |
| `cargo tree --locked --target all -i winresource` | Pass | `winresource v0.1.34` scoped strictly under `[build-dependencies]` for Windows |
| `cargo fmt -- --check` (baseline) | Pass | `EXIT=0` |
| `cargo check` (baseline) | Pass | `Finished dev profile [unoptimized + debuginfo] target(s) in 8.78s` (`CHECK_EXIT=0`) |
| `cargo clippy` (baseline) | Pass | `Finished dev profile [unoptimized + debuginfo] target(s) in 6.89s` (`CLIPPY_EXIT=0`) |
| `cargo test` (baseline) | Pass | `217 passed; 0 failed; 0 ignored` in `15.01s` (`TEST_PIPESTATUS=0`) |
| `cargo build --release --locked` | Skipped | Skipped to avoid concurrent Cargo builds during shared review pass |
| `cargo deny check` | Skipped | `cargo-deny: not installed` in VM (enforced in CI via `EmbarkStudios/cargo-deny-action` at `.github/workflows/ci.yml:125`) |

---

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### [M-1] `build.rs` omits `cargo::rerun-if-changed` directives
1. **Build control**: `build.rs` incremental rebuild triggers.
2. **Severity**: Medium
3. **Evidence**: `build.rs:1-22`
   ```rust
   fn main() {
       #[cfg(target_os = "windows")]
       {
           let mut res = winresource::WindowsResource::new();
           res.set_icon("assets/icon.ico");
           ...
           res.compile().unwrap_or_else(|e| { ... });
       }
   }
   ```
4. **Failure mode**: When a build script emits no `cargo::rerun-if-changed=` directives, Cargo defaults to re-running the build script whenever *any* file in the package changes. On Linux/macOS this needlessly re-invokes `build-script-build` on every edit; on Windows it can redundantly re-run `rc.exe`/resource compilation and does not explicitly document `assets/icon.ico` as the sole asset input.
5. **Impact**: Unnecessary build-script re-executions on every incremental build across all platforms and fragile cache invalidation semantics for `assets/icon.ico`.
6. **Recommendation**: Emit explicit directives at the top of `build.rs`:
   ```rust
   println!("cargo::rerun-if-changed=build.rs");
   #[cfg(target_os = "windows")]
   println!("cargo::rerun-if-changed=assets/icon.ico");
   ```
   Verify with `cargo check -vv` (confirming `build-script-build` is not re-executed after editing an unrelated `.rs` file).

#### [M-2] Cross-target release matrix omits macOS and `install-macos.sh` builds without `--locked`
1. **Build control**: `.github/workflows/release.yml` release jobs and `scripts/install-macos.sh`.
2. **Severity**: Medium
3. **Evidence**:
   - `.github/workflows/release.yml:21-22,183-185`: only two jobs exist — `release-windows` (`runs-on: windows-latest`) and `release-linux` (`runs-on: ubuntu-22.04`). No macOS release job is defined despite `deny.toml:6-7` (`x86_64-apple-darwin`, `aarch64-apple-darwin`), `Cargo.toml:17-27` (`[package.metadata.bundle.macos]`), and `.github/workflows/ci.yml:45` (`macos-latest`).
   - `scripts/install-macos.sh:15-16`:
     ```bash
     echo "📦 Building ${APP_NAME} v${APP_VERSION} in release mode..."
     cargo build --release
     ```
4. **Failure mode**: Tagged releases (`v*`) produce attested Windows and Linux artifacts but no automated macOS `.app`/`.dmg`/tarball release artifact; manual macOS builds via `scripts/install-macos.sh` omit `--locked`, permitting silent `Cargo.lock` mutation or dependency drift.
5. **Impact**: Asymmetric release pipeline across the three supported OSes and non-reproducible local macOS release bundles.
6. **Recommendation**: Add `--locked` to `scripts/install-macos.sh:16` (`cargo build --release --locked`). Consider adding a `release-macos` job (or explicitly documenting in `release.yml`/`README.md` that macOS releases are local-only). Verify with `bash -n scripts/install-macos.sh`.

#### [M-3] Declared MSRV (`rust-version = "1.95"`) is not enforced in CI
1. **Build control**: `Cargo.toml:5` MSRV declaration vs `.github/workflows/ci.yml`.
2. **Severity**: Medium
3. **Evidence**:
   - `Cargo.toml:5`:
     ```toml
     rust-version = "1.95"
     ```
   - `.github/workflows/ci.yml:29-32,73-76`:
     ```yaml
     - name: Set up Rust toolchain
       uses: actions-rust-lang/setup-rust-toolchain@a188e68d0fd2bd36ad51dccb2b07ba6e75105f30 # v2
       with:
         components: rustfmt, clippy
     ```
     (No `toolchain: "1.95"` job exists anywhere in `.github/workflows/`.)
4. **Failure mode**: CI builds exclusively on floating `stable` (currently `1.100.0` in this environment). Any code using post-1.95 stdlib APIs or a `Cargo.lock` dependency update requiring Rust >1.95 will pass CI while breaking users on Rust 1.95.
5. **Impact**: Silent MSRV breakage and inaccurate `rust-version` metadata.
6. **Recommendation**: Add an `msrv` CI job in `.github/workflows/ci.yml` running `cargo check --all-targets --locked` with `toolchain: "1.95"` (or update `rust-version` whenever bumping dependencies). Verify via CI run on PR.

#### [M-4] `scripts/preflight.sh` diverges from CI quality gates (`--locked` and `--all-targets`)
1. **Build control**: Local pre-flight script `scripts/preflight.sh`.
2. **Severity**: Medium
3. **Evidence**:
   - `scripts/preflight.sh:32`:
     ```bash
     if cargo clippy --all-targets --all-features -- -D warnings; then
     ```
   - `scripts/preflight.sh:54`:
     ```bash
     if cargo test; then
     ```
   - Compare with `.github/workflows/ci.yml:38,83`:
     ```yaml
     run: cargo clippy --all-targets --all-features --locked -- -D warnings
     run: cargo test --all-targets --locked --verbose
     ```
4. **Failure mode**: Developers running `scripts/preflight.sh` before pushing can silently update `Cargo.lock` (missing `--locked`) or skip compilation/execution of non-default test targets (missing `--all-targets` on `cargo test`).
5. **Impact**: Local pre-flight passes while CI fails on lockfile mismatch or target test errors.
6. **Recommendation**: Update `scripts/preflight.sh:32` to pass `--locked` and line 54 to `cargo test --all-targets --locked`. Verify by running `./scripts/preflight.sh`.

### Low

#### [L-1] Obsolete unreferenced Windows OpenSSL setup scripts remain in repository
1. **Build control**: `scripts/windows/setup-openssl-ci.ps1` and `scripts/windows/openssl/CMakeLists.txt`.
2. **Severity**: Low
3. **Evidence**:
   - `Cargo.toml:62` uses vendored static OpenSSL on Windows:
     ```toml
     rusqlite = { version = "0.43", default-features = false, features = ["bundled-sqlcipher-vendored-openssl", "backup"] }
     ```
   - `.github/workflows/release.yml:95-98` explicitly rejects external `libcrypto-*.dll` linkage.
   - `grep -rn 'setup-openssl-ci\|openssl' .github/ scripts/ README.md Cargo.toml` confirms neither `scripts/windows/setup-openssl-ci.ps1` nor `scripts/windows/openssl/CMakeLists.txt` is invoked by any workflow or documentation.
4. **Failure mode**: Maintainers may mistakenly edit or invoke obsolete OpenSSL scripts that configure dynamic `libcrypto-*.dll` linking, contradicting `release.yml:95-98`.
5. **Impact**: Maintenance confusion and stale packaging scripts in tree.
6. **Recommendation**: Remove `scripts/windows/setup-openssl-ci.ps1` and `scripts/windows/openssl/CMakeLists.txt` (or archive them if kept for historical reference). Verify with `git grep setup-openssl-ci`.

#### [L-2] Redundant `RUSTFLAGS=-A linker-messages` in Windows CI/release overrides `.cargo/config.toml`
1. **Build control**: `.github/workflows/ci.yml:71`, `.github/workflows/release.yml:70`, and `.cargo/config.toml:5-6`.
2. **Severity**: Low
3. **Evidence**:
   - `.cargo/config.toml:5-6`:
     ```toml
     [target.'cfg(all(target_os = "windows", target_env = "msvc"))']
     rustflags = ["-A", "linker-messages"]
     ```
   - `.github/workflows/ci.yml:71` and `.github/workflows/release.yml:70`:
     ```powershell
     "RUSTFLAGS=-A linker-messages" >> $env:GITHUB_ENV
     ```
4. **Failure mode**: Cargo's `RUSTFLAGS` environment variable completely overrides `[target.<cfg>].rustflags` in `.cargo/config.toml`. Currently both specify the identical flag, but any future flag added to `.cargo/config.toml` would be silently ignored in Windows CI and release builds.
5. **Impact**: Config drift between local Windows builds and CI/release Windows builds.
6. **Recommendation**: Remove the `RUSTFLAGS=-A linker-messages` lines from `ci.yml:71` and `release.yml:70` so `.cargo/config.toml` is the single source of truth. Verify on a Windows CI run.

#### [L-3] Redundant explicit `"wgpu"` feature on `eframe`
1. **Build control**: `Cargo.toml:108`.
2. **Severity**: Low
3. **Evidence**:
   - `Cargo.toml:108`:
     ```toml
     eframe = { version = "0.37", features = ["wgpu"] }
     ```
   - `cargo metadata --format-version 1 | jq '.packages[] | select(.name == "eframe") | .features.default'`:
     ```json
     ["accesskit", "clipboard", "default_fonts", "links", "system_fonts", "wayland", "web_screen_reader", "wgpu", "winit/default", "x11"]
     ```
4. **Failure mode**: `"wgpu"` is already enabled by `eframe 0.37`'s default features (alongside WASM-only `"web_screen_reader"`). Leaving `default-features = true` makes the explicit `features = ["wgpu"]` redundant and obscures which default features are actually needed.
5. **Impact**: Minor manifest clutter; potential unintentional retention of unused default features (e.g., `web_screen_reader`, `links` if unused).
6. **Recommendation**: Either drop the redundant `features = ["wgpu"]` or switch to `default-features = false` with an explicit minimal feature list (`wgpu`, `accesskit`, `clipboard`, `default_fonts`, `system_fonts`, `wayland`, `x11`) per `AGENTS.md` Dependency Hygiene. Verify with `cargo tree --locked -p eframe --depth 1 -e features` and `cargo check --all-targets`.

#### [L-4] Asymmetric Cargo caching in `release.yml` (`release-linux` sets `cache: false`)
1. **Build control**: `.github/workflows/release.yml:78` vs `.github/workflows/release.yml:200-202`.
2. **Severity**: Low
3. **Evidence**:
   - `.github/workflows/release.yml:77-78` (`release-windows`):
     ```yaml
     - name: Set up Rust toolchain
       uses: actions-rust-lang/setup-rust-toolchain@a188e68d0fd2bd36ad51dccb2b07ba6e75105f30 # v2
     ```
   - `.github/workflows/release.yml:199-202` (`release-linux`):
     ```yaml
     - name: Set up Rust toolchain
       uses: actions-rust-lang/setup-rust-toolchain@a188e68d0fd2bd36ad51dccb2b07ba6e75105f30 # v2
       with:
         cache: false
     ```
4. **Failure mode**: `release-linux` explicitly disables Cargo caching without a comment explaining why (e.g., clean release isolation vs runner cache issue), whereas `release-windows` keeps caching enabled.
5. **Impact**: Slower Linux release builds or inconsistent clean-build guarantees between Windows and Linux releases.
6. **Recommendation**: Either standardize both release jobs on `cache: false` (for clean-room release builds, with a comment) or remove `cache: false` from `release-linux` to speed up release builds. Verify on next `workflow_dispatch` release run.

---

## Quick Wins
1. **Add `cargo::rerun-if-changed` to `build.rs`** (`build.rs:1-22`) — 2-line fix preventing unnecessary build-script reruns on every incremental build.
2. **Add `--locked` to `scripts/install-macos.sh:16` and `scripts/preflight.sh:32,54` (plus `--all-targets` on line 54)** — 3-line fix aligning local scripts with CI reproducibility.
3. **Remove obsolete `scripts/windows/setup-openssl-ci.ps1` and `scripts/windows/openssl/CMakeLists.txt`** — eliminates dead packaging code contradicting static vendored OpenSSL.
4. **Remove duplicate `RUSTFLAGS=-A linker-messages` from `ci.yml:71` and `release.yml:70`** — keeps `.cargo/config.toml` as the single source of truth.

---

## Recommended Actions
1. **Immediate (0.5h)**: Apply Quick Wins 1–4 (`build.rs`, `scripts/install-macos.sh`, `scripts/preflight.sh`, remove obsolete OpenSSL scripts, deduplicate `RUSTFLAGS`).
2. **Short-term (1–2h)**: Add an MSRV check job (`toolchain: "1.95"`, `cargo check --all-targets --locked`) to `.github/workflows/ci.yml`, and decide/document whether `release.yml` jobs should both use `cache: false` or both use Cargo caching.
3. **Medium-term (2h)**: Evaluate adding an automated `release-macos` job to `.github/workflows/release.yml` (matching `deny.toml` targets) and tighten `eframe` features to `default-features = false` with an explicit feature list.

---

## Coverage
- **1. Manifest correctness**: Reviewed `Cargo.toml`, `README.md`, `assets/` (`icon.icns`, `icon.ico`, `icon.png`, `wordlist.txt`), `src/` lint attributes, and `cargo metadata`. `Cargo.toml:3` and `Cargo.toml:21` both match `0.5.0`; `[[bin]]` path `src/main.rs` and `default-run = "CipherClipboard"` match release artifacts; `NSKeychainUsageDescription` matches `scripts/install-macos.sh:58-59`; `#![allow(unsafe_code)]` is strictly confined to `src/platform/windows/mod.rs:1` and `src/platform/macos.rs:1`. See [L-3].
- **2. Dependency Graph and Features**: Reviewed `Cargo.toml:29-141`, `cargo tree --locked --depth 1 -e features`, and cross-target `cargo tree`. Target-gated dependencies (`windows-sys`/`windows`/`windows-core`/`rusqlite` vendored OpenSSL on Windows; `objc2*`/`block2`/`dispatch2` on macOS; `x11rb` on Linux; `winresource` under Windows `build-dependencies`) are properly scoped. See [L-3].
- **3. Lockfile and Reproducibility**: Reviewed `Cargo.lock` (v4, 5,651 lines, Git-tracked), `ci.yml`, `release.yml`, `sonarcloud.yml`, `scripts/install-macos.sh`, and `scripts/preflight.sh`. All workflow Cargo commands pass `--locked`. See [M-2], [M-4].
- **4. Build Scripts and Native Toolchains**: Reviewed `build.rs`, `.cargo/config.toml`, `README.md:177-203`, `ci.yml`, `release.yml`, `scripts/windows/*`. Native prerequisites (`libx11-dev libxcb1-dev libdbus-1-dev libssl-dev pkg-config` on Linux; Strawberry Perl + vendored OpenSSL on Windows; Xcode CLT on macOS) are documented and installed in CI. Windows resource verification and static OpenSSL check are enforced in `release.yml:83-99`. See [M-1], [L-1], [L-2].
- **5. Profiles and Artifacts**: Reviewed `[profile.release]` (`Cargo.toml:158-163`), `debug_assertions` usage (`src/crypto.rs`, `src/main.rs`, `src/monitor.rs`, `src/hotkey.rs`, `src/app/mod.rs`, `src/platform/mod.rs`), `setup.iss`, `package-msix.ps1`, `install-macos.sh`, and `release.yml` artifact naming/checksums/attestations. No findings in this category.
- **6. Cross-Target Build Matrix**: Reviewed `deny.toml:4-9`, `ci.yml:44-45`, and `release.yml`. See [M-2], [M-3].
- **7. Quality Gates in CI**: Reviewed `ci.yml`, `release.yml`, `sonarcloud.yml`, `sonar-project.properties`, and `deny.toml`. All 19 `uses:` actions are pinned to 40-char commit SHAs with least-privilege `permissions:`; `fmt`, `clippy --all-targets --all-features --locked -- -D warnings`, `test --all-targets --locked`, `cargo-deny`, macOS quit smoke test, and SonarCloud coverage (`cargo llvm-cov --all-targets --locked`) are all configured. See [M-3], [M-4], [L-4].
