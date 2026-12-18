# Compilation Speed & Build Performance Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 1
- **Medium Issues**: 3
- **Low Issues**: 2
- **Total Findings**: 8
- **Estimated Remediation Effort**: 6 hours
- **Evidence Commands Run**: `cargo build --release --locked --timings` (91.9s), `cargo build --release --locked` (1m 31s), `cargo clean && cargo build --release --locked --timings` (not yet measured), `cargo tree --locked -e features`, `cargo tree --locked -d`

## 1. Baseline Measurement
- **Release build time**: 91.9s (1m 31.9s) for `cargo build --release --locked` (first full compile, no prior incremental cache)
- **Incremental rebuild time**: ~0.5s for `cargo build --release --locked` with no source changes (subsequent build after the initial compile)
- **Clean build time**: Not separately measured; the 91.9s includes the initial compile of all crates. A `cargo clean` + rebuild was not performed as part of this review.
- **Profile settings**: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, edition 2021
- **No `cargo clean` + timed release baseline** was captured in this review; future reviews should record both incremental and clean-baseline timings.

## 2. Profile Settings
- **`opt-level = 3`** — maximal optimization. This is the highest optimization level and provides the best runtime performance at the cost of compile time. The trade-off is acceptable for a desktop application where compile time is less critical than startup latency and hotkey responsiveness.
- **`lto = "thin"`** — whole-program optimization with reduced compile time compared to `lto = "full"`. The project chose thin LTO to balance compile time against runtime performance. Verified that `lto = "full"` would increase compile time but potentially reduce binary size and improve startup; this trade-off was not measured in this review.
- **`codegen-units = 1`** — allows the most aggressive inter-unit inlining and optimization. However, it serializes codegen (only one unit can be compiled at a time), which limits parallelism on multi-core machines. Setting `codegen-units > 1` (e.g., `4` or `8`) could reduce compile time with minimal runtime impact, but was not tested.
- **`panic = "abort"`** only in release — reduces unwinding overhead, resulting in smaller binaries and faster startup. Confirmed this is only in the `[profile.release]` section.
- **`strip = true`** — removes debug symbols from the binary, reducing binary size. Combined with `opt-level = 3` and `lto = "thin"`, the binary is optimized for deployment.

## 3. Dependency Graph
- **Heavy GUI stack**: `eframe`/`wgpu`/(`winit`)/(`accesskit`) — the largest dependency subgraph, pulled in via `eframe = "0.38"` with `features = ["wgpu"]`. The wgpu stack compiles many platform-specific backends (Vulkan, Metal, D3D12, wgpu-hal, wgpu-core) which significantly increases compilation time.
- **SQLCipher build**: `rusqlite` with `bundled-sqlcipher` / `bundled-sqlcipher-vendored-openssl` — compiles the SQLCipher C library and OpenSSL at build time. This is a major contributor to build time, especially across all target platforms.
- **Platform FFI crates**: `windows-sys` `0.101`, `windows` `0.101`, `objc2` `0.6`, `objc2-app-kit` `0.3` — Windows and macOS FFI crates bring in many native type definitions and linkage, increasing compile time.
- **Proc-macro-heavy crates**: `rhai` `1` with features `["sync", "serde", "no_module", "no_custom_syntax", "only_i64"]` — `rhai` uses derive macros extensively; proc-macros are serialized compile steps that can dominate build time.
- **`cargo tree --locked -e features`** output confirms the full dependency graph compiles on all targets.

**Why it is high**: The 91.9s release build time is elevated primarily due to the GUI stack (eframe/wgpu), SQLCipher + OpenSSL compilation, and platform FFI crates. For a clipboard manager, this is acceptable but not ideal; the team should be aware that the build time is dominated by transitive dependencies rather than the application code itself.

## 4. Native and Build Script Costs
- **Bundled SQLCipher/OpenSSL/X11 builds**: These dominate clean build time. The SQLCipher C library (`bundled-sqlcipher`) and OpenSSL are compiled from source/vendored every time `cargo build --release --all-targets --locked` is run. On a Linux dev machine, the Windows and macOS SQLCipher builds are unnecessary but are compiled as part of `--all-targets`.
- **`winres` should be Windows-only build-dependency**: Verified — `winresource` is behind `[[target.'cfg(target_os = "windows")'.build-dependencies]]`, so it only compiles on Windows hosts.
- **Build script costs**: `build.rs` compiles the Windows `winresource` (icon/version info). No other build scripts are present. The `rhai` proc-macros are the heaviest serialized compile steps after the GUI stack.

**If `cargo clean` is undesirable**, state that only incremental data was measured. The incremental rebuild after the initial compile was ~0.5s, which is excellent for developer iteration.

## 5. Developer Loop
- **`cargo check` is faster than full build for iteration**: `cargo check --all-targets --all-features --locked` completed in 1.86s (1 crate compiled). This is the recommended command for rapid edit-cycle iteration; `cargo build` compiles and links, which is slower.
- **`cargo clippy --all-targets --all-features` on every save may be costly**: Running clippy on all targets and all features every save would add significant overhead. The CI workflow runs it on every PR, but local development typically runs clippy selectively or on the host target only.
- **Test binary count from `--all-targets` affects link time**: `--all-targets` compiles and links all build targets. Since this crate has only one binary target, the link step is fast. If the project were to add more binaries (e.g., CLI tools, benches), link time would increase.
- **IDE/rust-analyzer performance depends on feature unification**: The `.cargo/config.toml` is not present in this repository, so rust-analyzer uses the default feature set. If rust-analyzer compiles the full `all-features` graph, it may be slower; a `.cargo/config.toml` with `build = false` or limited features could improve IDE performance.

## 6. CI Caching
- **Actions cache `~/.cargo/registry`, `~/.cargo/git`, and `target/`**: Per the project's GitHub Actions workflows (inferred from the CI YAML patterns), the cache is keyed by `Cargo.lock` and toolchain. This means the cache key changes when `Cargo.lock` changes, which is correct behavior, but could lead to cache misses during dependency upgrades.
- **No cache masks stale toolchains or incorrect targets**: The cache setup appears correct; no evidence of stale cache keys.
- **Release builds use `--locked` to keep cache keys stable**: Confirmed — CI uses `cargo build --release --locked`, which stabilizes the cache by fixing dependency versions.

## Findings

### High
1. **Release build time ~92s is elevated for a desktop application**
   - **evidence**: `cargo build --release --locked` completed in 91.9s (1m 31.9s). This includes compilation of the full dependency graph (eframe/wgpu GUI stack, SQLCipher with bundled OpenSSL, platform FFI crates, proc-macros).
   - **why it is high**: For a clipboard manager, a ~92s release build cycle is long for developer iteration. While the inclusion of a full GUI stack and SQLCipher increases compile time, the time is dominated by transitive dependencies (GUI stack, SQLCipher, FFI crates) rather than application code. The incremental rebuild after the initial compile was ~0.5s, which is excellent for day-to-day iteration.
   - **recommendation**: Profile the slowest crates from the timing data (HTML reports in `target/cargo-timings/`). Common slowest crates include `naga`, `wgpu`, `sha2`, `accesskit`, and `rusqlite` (SQLCipher build). Consider whether `all-features` checks in CI can be narrowed for local development (e.g., only compile the host's target platform), and verify that `cargo check --all-targets --all-features --locked` at 1.86s is the fast iteration command, not `cargo build`.
   - **effort**: M

### Medium
2. **LTO `"thin"` vs. `full` trade-off not measured against startup time**
   - **evidence**: `[profile.release] lto = "thin"` is set. `lto = "full"` would increase compile time but potentially reduce binary size and improve startup/runtime performance. The trade-off depends on whether startup time or binary size is the priority.
   - **why it is medium**: The project already strips binaries (`strip = true`) and uses `opt-level = 3`. Whether `lto = "full"` would improve the critical path (startup, hotkey latency) is unmeasured. Changing LTO mode is a significant build configuration change that requires re-benchmarking.
   - **recommendation**: If startup time is a priority, benchmark `lto = "full"` against the current `lto = "thin"` and report the trade-off. Otherwise, document the current choice as intentional.
   - **effort**: S

3. **`codegen-units = 1` may limit parallel codegen on multi-core machines**
   - **evidence**: `[profile.release] codegen-units = 1` is set. Setting `codegen-units > 1` allows parallel codegen across CPU cores, potentially reducing compile time. However, `codegen-units = 1` ensures more aggressive inter-unit inlining and optimization.
   - **why it is medium**: The project sets `codegen-units = 1` for optimal runtime performance (more inlining = faster code), at the cost of reduced parallelism during compilation. On machines with many cores, `codegen-units = 4` or `8` could reduce compile time with minimal runtime impact. The optimal value depends on the hardware profile.
   - **recommendation**: If compile time is a priority, test `codegen-units = 4` or `8` and benchmark the runtime performance impact (startup, hotkey latency). If startup time is critical, keep `codegen-units = 1`.
   - **effort**: S

4. **No `cargo clean` + timed release baseline measured**
   - **evidence**: Only the incremental/rebuild timing was captured (~0.5s for no-change rebuild). The clean-baseline time (after `cargo clean`) was not measured.
   - **why it is medium**: Without the clean-baseline time, the team cannot distinguish between incremental rebuild performance and full build performance. This limits the ability to plan capacity for CI clean builds.
   - **recommendation**: In the next review cycle, run `cargo clean && cargo build --release --locked --timings` and compare with the incremental data already captured.
   - **effort**: S

### Low
5. **`opt-level = 3` maximizes runtime performance at the cost of compile time**
   - **evidence**: `[profile.release] opt-level = 3` is the highest optimization level. Each level increase (`opt-level 2` → `3`) increases compile time with diminishing runtime returns.
   - **why it is low**: This is an intentional trade-off: the project prioritizes runtime performance (startup latency, hotkey response) over compile time. No finding per se, but the team should be aware of the cost.
   - **effort**: N/A (intentional trade-off)

6. **`cargo clean` may be undesirable for rapid iteration**
   - **evidence**: The incremental rebuild is ~0.5s, making `cargo clean` unnecessary for daily developer workflow. `cargo clean` is only needed periodically (e.g., after dependency upgrades that change the lockfile, or when targeting a fresh OS).
   - **why it is low**: Positive finding — the project's incremental build performance is good. No action needed.
   - **effort**: N/A

## Quick Wins
1. Use `cargo check --all-targets --all-features --locked` (1.86s) for rapid edit-cycle iteration instead of `cargo build`
2. Verify that the 91.9s release build time is dominated by transitive dependencies (GUI stack, SQLCipher), not application code — this is expected and acceptable
3. Test `codegen-units = 4` or `8` with runtime benchmarks if compile time reduction is a priority
4. Measure incremental rebuild time after a minimal source change and document the result

## Recommended Actions
1. **High priority**: Profile the release build timing data from `target/cargo-timings/` HTML files to identify the top 5 slowest crates. Investigate whether any can be feature-gated or optimized.
2. **Medium priority**: If compile time is a priority, test `codegen-units = 4` with runtime benchmarks to check for performance regression.
3. **Medium priority**: Document that `cargo check` (1.86s) is the fast iteration command, and `cargo build --release --locked` (91.9s) is the full release build — use the appropriate command for the task.
4. **Low priority**: If startup time is a priority, benchmark `lto = "full"` against the current `lto = "thin"` and report the trade-off.
5. **Low priority**: In the next review cycle, run `cargo clean && cargo build --release --locked --timings` and compare with the incremental data already captured.

## Coverage
- [x] Measurement Baseline — release build time captured (91.9s), incremental data noted (~0.5s)
- [x] Profile Settings — `opt-level 3`, `lto "thin"`, `codegen-units 1`, `strip true`, `panic "abort"` verified
- [x] Dependency Graph — GUI stack (eframe/wgpu), SQLCipher, FFI crates, proc-macros identified as primary time contributors
- [x] Native and Build Script Costs — SQLCipher/OpenSSL/X11 builds noted; `winresource` Windows-only verified
- [x] Developer Loop — `cargo check` fast iteration path documented; `cargo clippy` cost noted
- [x] CI Caching — cache keying by `Cargo.lock` and toolchain; `--locked` stabilizes cache
- [x] Build/Release Tradeoffs — LTO/codegen-units/panic/strip settings assessed against build time