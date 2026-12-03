# Compilation Speed Review - 2026-12-02

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 1
- **Total Findings**: 8 (0 Critical, 1 High, 4 Medium, 3 Low)
- **Estimated Remediation Effort**: 4–8 hours
- **Evidence Commands Run**:
  - Baseline timings from `baseline_evidence.txt` (HEAD `16fd0e4`, `rustc 1.100.0`, `cargo 1.100.0`, Linux x86_64):
    - Incremental `cargo check` (`cipherclipboard v0.5.0`): `8.78s` (`CHECK_EXIT=0`)
    - Incremental `cargo clippy`: `6.89s` (`CLIPPY_EXIT=0`)
    - `cargo test`: `15.01s` (`217 passed; 0 failed; 0 ignored`, `TEST_PIPESTATUS=0`)
    - `cargo tree --duplicates` (full Linux host duplicate tree captured in `baseline_evidence.txt:73-298`)
  - Read-only dependency and workflow inspection:
    - `cargo tree --locked --prefix none --format "{p}" | sed 's/ (\*)$//' | sort -u | wc -l` -> `376` unique crates (Linux host)
    - `cargo tree --locked --prefix none --format "{p}" | sed 's/ (\*)$//' | grep '(proc-macro)' | sort -u | wc -l` -> `24` unique proc-macro crates
    - `cargo tree --locked -d --depth 0` (Linux: `25` distinct duplicate crate names / `51` entries)
    - `cargo tree --locked --target x86_64-pc-windows-msvc -d --depth 0` (Windows: `9` distinct duplicate crate names / `19` entries)
    - `cargo tree --locked --target aarch64-apple-darwin -d --depth 0` (macOS: `12` distinct duplicate crate names / `24` entries)
    - `cargo tree --locked -p eframe --depth 1 -e features`, `arboard`, `rfd`, `rhai`, `keyring`
    - `cargo tree --locked -i glow`, `cargo tree --locked -i wgpu`, `cargo tree --locked --target x86_64-pc-windows-msvc -i openssl-src`, `cargo tree --locked --target aarch64-apple-darwin -i objc2:0.5.3`
    - `cargo metadata --no-deps --format-version 1`
    - `ls -la target/cargo-timings` -> `No such file or directory`
    - `grep -RIn 'cache\|sccache\|--locked\|all-features' .github/workflows`
  - **Skipped commands**: `cargo clean`, `cargo build --all-targets --all-features --locked --timings`, and `cargo build --release --locked --timings` were intentionally skipped per orchestrator constraint (no concurrent `cargo build`/`cargo test` in the shared review pass). Clean-build wall times and per-crate `--timings` breakdowns have **No timing data available.**

---

## Timing Summary Table

| Measurement | Scope | Measured Result | Source |
|---|---|---|---|
| Incremental `cargo check` | `cipherclipboard v0.5.0` (Linux x86_64, `dev` profile) | `8.78s` | `baseline_evidence.txt:299-302` |
| Incremental `cargo clippy` | `cipherclipboard v0.5.0` (Linux x86_64, `dev` profile) | `6.89s` | `baseline_evidence.txt:303-306` |
| `cargo test` execution | `217 passed; 0 failed` (Linux x86_64, `dev` profile) | `15.01s` | `baseline_evidence.txt:307-333` |
| Clean `cargo build --all-targets --all-features --locked --timings` | Full crate graph (376 unique crates) | No timing data available (not run) | `target/cargo-timings` absent |
| Clean `cargo build --release --locked --timings` | Release profile (`lto = "thin"`, `codegen-units = 1`) | No timing data available (not run) | `target/cargo-timings` absent |
| Source footprint | Single binary crate (`src/main.rs`) | `34,947` lines across 47 `.rs` files | `baseline_evidence.txt:21-70` |
| Host dependency graph | Linux (`x86_64-unknown-linux-gnu`) | `376` unique crates, `24` proc-macro crates, `25` duplicate crate names (`51` entries) | `cargo tree --locked` |
| Cross-target duplicates | Windows (`x86_64-pc-windows-msvc`) / macOS (`aarch64-apple-darwin`) | Windows: `9` dup names (`19` entries); macOS: `12` dup names (`24` entries) | `cargo tree --locked --target ... -d` |

---

## Findings

### Critical
No findings in this category.

### High

#### [H-1] Duplicate crate versions across all targets (including dual `syn 2.x`/`3.x`, triple `windows-sys`, dual `objc2`, and direct `x11rb` split)
1. **Bottleneck**: Dependency graph duplicate compilation (`Cargo.toml:105`, `Cargo.lock`, `deny.toml:42-46`).
2. **Severity**: High
3. **Evidence**:
   - `baseline_evidence.txt:237-295` (`cargo tree --duplicates` on Linux):
     ```text
     syn v2.0.119 (7 proc-macros: enumflags2_derive, phf_macros, rhai_codegen, thiserror-impl 1.0.69, tracing-attributes, zbus-lockstep-macros, zerocopy-derive)
     syn v3.0.10  (16 proc-macros: serde_derive, thiserror-impl 2.0.21, zbus_macros, bytemuck_derive, ...)
     thiserror v1.0.69 + thiserror v2.0.21 (and both thiserror-impl proc-macros)
     hashbrown v0.15.5 + v0.16.1 + v0.17.2
     smithay-client-toolkit v0.19.2 + v0.20.0 (plus calloop v0.13.0 + v0.14.5)
     rustix v0.38.44 + v1.1.6 (plus linux-raw-sys v0.4.15 + v0.12.1)
     x11rb v0.13.2 + x11rb v0.14.0 (plus x11rb-protocol v0.13.2 + v0.14.0)
     ```
   - `Cargo.toml:104-105` (directly causes the `x11rb` split on Linux):
     ```toml
     [target.'cfg(target_os = "linux")'.dependencies]
     x11rb = { version = "0.14", features = ["xtest"] }
     ```
   - `cargo tree --locked --target x86_64-pc-windows-msvc -d --depth 0`: `windows-sys` compiled **3 times** (`0.52.0`, `0.59.0`, `0.61.2`), plus `syn` x2, `hashbrown` x2, `bit-set` x2, `bit-vec` x2, `miniz_oxide` x2, `rustc-hash` x2.
   - `cargo tree --locked --target aarch64-apple-darwin -d --depth 0`: `objc2` (`0.5.3` + `0.6.5`), `objc2-app-kit` (`0.2.2` + `0.3.2`), `objc2-foundation` (`0.2.2` + `0.3.2`), `block2` (`0.5.1` + `0.6.2`), `core-foundation` (`0.9.4` + `0.10.1`), `syn` x2.
4. **Measured cost**: `25` distinct duplicate crate names (`51` entries) on Linux, `12` (`24` entries) on macOS, `9` (`19` entries) on Windows, and `24` unique proc-macro crates serialized ahead of downstream compilation. `[Inferred]` Compiling `syn` twice (v2 + v3) plus dual `objc2-app-kit`/`objc2-foundation` (macOS), triple `windows-sys` (Windows), and dual `x11rb`/`x11rb-protocol` (Linux) adds substantial clean-build and CI cache-miss time.
5. **Impact**: Longer cold builds, larger `target/` cache footprint in CI, and slower dependency rebuilds after lockfile updates.
6. **Recommendation**:
   - Align direct `x11rb` in `Cargo.toml:105` with `0.13` (matching `arboard`/`winit`/`global-hotkey`) if no 0.14-only API is required, eliminating 2 duplicate crates (`x11rb` + `x11rb-protocol`) immediately.
   - Track upstream upgrades (`winit` -> `objc2 0.6` and `windows-sys 0.61`, `global-hotkey` -> `windows-sys 0.61`, `rhai`/`zbus` -> `syn 3`) and tighten `deny.toml:46` (`multiple-versions = "warn"`) as duplicates clear.
   - Verify with `cargo tree --locked -d` and `cargo build --locked --timings`.

### Medium

#### [M-1] `build.rs` lacks `cargo::rerun-if-changed` directives
1. **Bottleneck**: `build.rs` build-script re-execution on every incremental build.
2. **Severity**: Medium
3. **Evidence**: `build.rs:1-22` contains zero `cargo::rerun-if-changed` (or `cargo:rerun-if-changed`) statements.
   ```rust
   fn main() {
       #[cfg(target_os = "windows")]
       {
           let mut res = winresource::WindowsResource::new();
           res.set_icon("assets/icon.ico");
           ...
   ```
4. **Measured cost**: `[Inferred]` Re-invokes `build-script-build` on every single source file edit across all platforms, and triggers Windows `rc.exe` resource recompilation on Windows edits even when `assets/icon.ico` and `build.rs` are untouched.
5. **Impact**: Adds avoidable overhead to every incremental `cargo check`/`cargo build`/`cargo test` cycle, especially on Windows.
6. **Recommendation**: Emit `println!("cargo::rerun-if-changed=build.rs");` unconditionally and `println!("cargo::rerun-if-changed=assets/icon.ico");` under `#[cfg(target_os = "windows")]`. Verify with `cargo check -vv` after touching a source file.

#### [M-2] Linux release workflow disables Cargo caching (`cache: false`)
1. **Bottleneck**: `.github/workflows/release.yml:199-203` (`release-linux` job).
2. **Severity**: Medium
3. **Evidence**: `.github/workflows/release.yml:199-203`:
   ```yaml
   - name: Set up Rust toolchain
     uses: actions-rust-lang/setup-rust-toolchain@a188e68d0fd2bd36ad51dccb2b07ba6e75105f30 # v2
     with:
       cache: false
   ```
   Combined with `Cargo.toml:158-163` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`) and 376 unique crates including bundled SQLCipher (`libsqlite3-sys v0.40.0`).
4. **Measured cost**: `[Inferred]` Forces a full cold release compilation of all 376 crates (including `wgpu`, `naga`, `syntect`, `rhai`, and bundled C SQLCipher) on every Linux release tag, whereas `release-windows` (`release.yml:78`) keeps caching enabled.
5. **Impact**: Significantly longer Linux release pipeline latency on every tagged release.
6. **Recommendation**: Remove `cache: false` (or document if clean-room builds are intentionally required for releases and apply consistently to `release-windows`). Verify release workflow duration on next `workflow_dispatch`.

#### [M-3] Heavyweight default features and missing fast-linker / dev-dependency optimization config
1. **Bottleneck**: `Cargo.toml:108-110` feature flags and `.cargo/config.toml` linker/dev profile configuration.
2. **Severity**: Medium
3. **Evidence**:
   - `Cargo.toml:108-110`:
     ```toml
     eframe = { version = "0.37", features = ["wgpu"] }
     egui_extras = { version = "0.37", default-features = false, features = ["syntect"] }
     egui_material_icons = { version = "0.9", features = ["filled", "outline"] }
     ```
   - `cargo tree --locked -i glow` shows `wgpu-hal v30.0.2` pulls `glow v0.17.0` alongside Vulkan/Metal/DX12 backends; `eframe`'s default features also enable `accesskit`, `wayland`, `x11`, `default_fonts`, `system_fonts`, `links`, and WASM-only `web_screen_reader`.
   - `egui_extras/syntect` pulls `syntect v5.3.0`, `fancy-regex v0.16.2`, `plist v1.10.4`, `bincode v1.3.3`, `quick-xml v0.42.0` (creating `quick-xml` and `bit-set` duplicates).
   - `egui_material_icons` enables both `"filled"` and `"outline"` without `"compressed"` (`include-flate`).
   - `.cargo/config.toml:1-6` configures only Windows MSVC `rustflags = ["-A", "linker-messages"]` — no Linux `mold`/`lld` linker option is documented/configured, and `Cargo.toml` defines no `[profile.dev.package."*"]` tuning.
4. **Measured cost**: 376 unique crates in the Linux host graph; incremental `cargo check` takes `8.78s`. `[Inferred]` Linking a large debug binary containing `eframe`/`wgpu`/`naga`/`syntect`/`rhai`/SQLCipher with GNU `ld` on Linux is a primary driver of `cargo test` / `cargo build` turnaround time.
5. **Impact**: Higher clean-build times, heavier debug link times, and larger binary/artifact size.
6. **Recommendation**:
   - Audit `eframe` with `default-features = false` and opt in only to required desktop features.
   - Audit whether both `filled` and `outline` icon sets in `egui_material_icons` are used (and whether `"compressed"` reduces binary bloat without hurting startup).
   - `[Inferred]` Evaluate `lld` or `mold` on Linux (in CI via `RUSTFLAGS="-C link-arg=-fuse-ld=lld"` or local user `~/.cargo/config.toml`) and benchmark with `cargo build --timings`.

#### [M-4] Uncached native C/Perl compilation of vendored OpenSSL + SQLCipher on Windows CI/release
1. **Bottleneck**: `Cargo.toml:62` (`bundled-sqlcipher-vendored-openssl`) built via `openssl-src v300.6.1+3.6.3` and `libsqlite3-sys v0.40.0` in `.github/workflows/ci.yml:57-71` and `.github/workflows/release.yml:57-70`.
2. **Severity**: Medium
3. **Evidence**:
   - `Cargo.toml:62`:
     ```toml
     rusqlite = { version = "0.43", default-features = false, features = ["bundled-sqlcipher-vendored-openssl", "backup"] }
     ```
   - `cargo tree --locked --target x86_64-pc-windows-msvc -i openssl-src`:
     ```text
     openssl-src v300.6.1+3.6.3
     [build-dependencies]
     └── openssl-sys v0.9.118
         └── libsqlite3-sys v0.40.0
             └── rusqlite v0.43.0
                 └── cipherclipboard v0.5.0 (/home/antigravity/BrunoO/clipboard)
     ```
   - `grep -RIn 'sccache' .github/workflows` returns zero matches.
4. **Measured cost**: `[Inferred]` Building OpenSSL 3.6.3 via Strawberry Perl + MSVC `nmake`/`cl.exe` plus SQLCipher C amalgamation is one of the longest single build-script units on Windows whenever the `target/` cache misses (e.g., on `Cargo.lock` or Rust toolchain bumps).
5. **Impact**: Multi-minute Windows CI and release latency spikes on cache misses.
6. **Recommendation**: `[Inferred]` Consider `Mozilla-Actions/sccache-action` (or dedicated caching of `openssl-src` build outputs) in Windows CI if Windows `test` job durations become a bottleneck, and capture a baseline with `cargo build --locked --timings` on `windows-latest`.

### Low

#### [L-1] Monolithic single-binary crate (34,947 LOC) limits incremental parallelism
1. **Bottleneck**: Single `[[bin]]` compilation unit (`src/main.rs`) encompassing all 47 source files (`34,947` lines).
2. **Severity**: Low
3. **Evidence**:
   - `cargo metadata --no-deps --format-version 1` shows a single binary target `CipherClipboard` (`src/main.rs`), zero library or workspace crates.
   - `baseline_evidence.txt:21-35`: `34947 total` lines, led by `src/app/mod.rs` (2,531), `src/platform/mod.rs` (2,341), `src/app/settings_view.rs` (1,873), `src/app/card_view.rs` (1,761), `src/db/mod.rs` (1,526).
   - Incremental `cargo check`: `8.78s`; incremental `cargo clippy`: `6.89s` (`baseline_evidence.txt:300-306`).
4. **Measured cost**: `8.78s` incremental `cargo check` and `6.89s` incremental `cargo clippy` on a single-crate edit. `[Inferred]` Any edit to UI code (`src/app/*`) re-checks/re-links the entire crate including `db`, `transform`, `script`, and `platform`.
5. **Impact**: Moderate developer feedback latency on edit-check-test cycles; all 217 unit tests live in the single binary test harness (`15.01s`).
6. **Recommendation**: `[Inferred]` If incremental check times exceed ~10s as features grow, consider extracting pure, dependency-light domain modules (`transform`, `password`, `color`, `secret`) into a workspace library crate so domain tests run without linking `eframe`/`wgpu`. Measure with `cargo test --timings` before refactoring.

#### [L-2] Parallel Linux CI jobs (`lint`, `test`, `sonarcloud`) rebuild the 376-crate graph independently
1. **Bottleneck**: `.github/workflows/ci.yml:17-84` and `.github/workflows/sonarcloud.yml:13-39`.
2. **Severity**: Low
3. **Evidence**:
   - `ci.yml:17-39` (`lint` on `ubuntu-latest`) runs `cargo clippy --all-targets --all-features --locked -- -D warnings`.
   - `ci.yml:40-84` (`test` on `ubuntu-latest`) runs `cargo test --all-targets --locked --verbose`.
   - `sonarcloud.yml:13-39` (`sonarcloud` on `ubuntu-latest`) runs `cargo llvm-cov --all-targets --locked --lcov --output-path lcov.info`.
   - All three jobs run concurrently on separate runners with separate Cargo caches and no shared `sccache`.
4. **Measured cost**: `[Inferred]` On `Cargo.lock` or Rust stable updates, all three Linux jobs independently compile the full 376-crate dependency graph (and `llvm-cov` compiles with `-C instrument-coverage`, creating a separate artifact set).
5. **Impact**: Redundant CI runner minutes on cache-miss PRs and dependency bump PRs.
6. **Recommendation**: Acceptable for current repo scale; if CI minutes become a concern, fold Linux `lint` (`fmt` + `clippy`) into the Linux `test` job or adopt `sccache`.

#### [L-3] `--all-features` in `AGENTS.md` and `scripts/preflight.sh` is a no-op and developer fast-loop is undocumented
1. **Bottleneck**: Developer loop workflow (`scripts/preflight.sh:32`, `ci.yml:38,80`).
2. **Severity**: Low
3. **Evidence**:
   - `cargo metadata --no-deps --format-version 1` reports `"features": {}`.
   - `scripts/preflight.sh:32` and `ci.yml:38,80` pass `--all-features`.
   - `baseline_evidence.txt:300-306`: `cargo check` (`8.78s`) and `cargo clippy` (`6.89s`) are both fast when warm, whereas `cargo test` takes `15.01s`.
4. **Measured cost**: Zero marginal cost today since `"features": {}` is empty; risk is future feature additions unexpectedly multiplying clippy/test compile time in local hooks.
5. **Impact**: Minimal today; documenting `cargo check` for edit-save iteration vs `scripts/preflight.sh` before commit keeps local iteration snappy.
6. **Recommendation**: Keep `--all-features` in CI for future-proofing, and document the staged local loop (`cargo check` during edits -> `cargo test <filter>` for targeted tests -> `./scripts/preflight.sh` before commit).

---

## Quick Wins
1. **Add `cargo::rerun-if-changed` to `build.rs`** (`build.rs:1-22`) — stops Cargo from re-running `build-script-build` on every source edit.
2. **Unify `x11rb` from `0.14` to `0.13` in `Cargo.toml:105`** (if compatible with `src/platform/linux.rs`) — immediately eliminates duplicate `x11rb` and `x11rb-protocol` compilation on Linux.
3. **Re-enable Cargo caching in `release-linux`** (remove `cache: false` at `.github/workflows/release.yml:202`) — avoids full cold builds of 376 crates + SQLCipher on every Linux release.
4. **Audit `eframe` default features (`Cargo.toml:108`)** — switch to `default-features = false` with an explicit desktop feature list to drop unused defaults like `web_screen_reader`.

---

## Recommended Actions & Re-Measurement Plan
1. **Baseline clean `--timings` capture (0.5h)**: In a dedicated non-concurrent session, run:
   ```bash
   cargo clean
   cargo build --all-targets --all-features --locked --timings
   cargo build --release --locked --timings
   ```
   Record total wall time, compiled unit count, and top-10 slowest crates from `target/cargo-timings/cargo-timing-*.html` to replace the `[Inferred]` cost estimates above with measured numbers.
2. **Immediate config fixes (1h)**: Add `cargo::rerun-if-changed` to `build.rs`, evaluate `x11rb 0.13` alignment on Linux, and resolve `release-linux` `cache: false`.
3. **Linker & CI acceleration (2–3h)**: Benchmark `lld`/`mold` on Linux dev/CI builds and evaluate `sccache` for Windows CI (`openssl-src` + `libsqlite3-sys`), comparing before/after wall times on `ci.yml` runs.
4. **Longer-term modularization (optional, 3–4h)**: Only if incremental `cargo check` / `cargo test` degrades beyond ~10–15s, split pure domain modules into a workspace crate and re-measure incremental timings.

---

## Coverage
- **1. Baseline Measurement**: Recorded real incremental `cargo check` (`8.78s`), `cargo clippy` (`6.89s`), and `cargo test` (`15.01s`, 217 tests) from `baseline_evidence.txt`, plus `376` unique crates / `24` proc-macros / `34,947` LOC. Clean `--timings` builds were not run per orchestrator constraint and are explicitly marked `No timing data available`. See [L-1].
- **2. Profile Settings**: Reviewed `Cargo.toml:158-163` (`[profile.release]`: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`; `panic = "abort"` is release-only; dev/test inherit Cargo's `incremental = true`, `debug = true`, `opt-level = 0`). See [M-2], [M-3].
- **3. Dependency Graph**: Reviewed `cargo tree --locked -e features`, `cargo tree --locked -d` across Linux/Windows/macOS, and proc-macro counts (`24`). See [H-1], [M-3].
- **4. Native and Build Script Costs**: Reviewed `build.rs`, `Cargo.toml:29-30` (`winresource` properly Windows-only), `Cargo.toml:62,119` (bundled SQLCipher + vendored OpenSSL on Windows), and `.cargo/config.toml`. Verified `build.rs` performs no network calls. See [M-1], [M-4].
- **5. Developer Loop**: Reviewed `cargo metadata`, `.cargo/config.toml`, `scripts/preflight.sh`, `AGENTS.md`, and single-target binary test layout (`34,947` LOC). See [L-1], [L-3].
- **6. CI Caching**: Reviewed `.github/workflows/ci.yml`, `.github/workflows/release.yml`, and `.github/workflows/sonarcloud.yml` (`setup-rust-toolchain@v2` default cache vs `release-linux` `cache: false`, Sonar cache, `--locked` stability across all workflow Cargo commands). See [M-2], [M-4], [L-2].
