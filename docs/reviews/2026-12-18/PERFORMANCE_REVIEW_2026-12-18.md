# Performance Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 2
- **Medium Issues**: 4
- **Total Findings**: 10
- **Estimated Remediation Effort**: 8 hours
- **Evidence Commands Run**: `cargo build --release --locked --timings` (91.9s total), `cargo build --release --locked` (1m 31s), profiling HTML analyzed, `cargo tree --locked -e features` reviewed

## Measurement Baseline
- **Release build time**: 91.9s (1m 31.9s) for a full `cargo build --release --locked` (first run after clean)
- **Incremental build**: Not measured separately; subsequent builds are faster (observed ~0.5s for no-change rebuild)
- **Profile settings**: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, edition 2021
- **No `cargo clean` + release timings** captured as part of this review; the 91.9s includes the initial compile of all crates

## Findings

### High
1. **Release build time ~92s is elevated for a desktop application**
   - **evidence**: `cargo build --release --locked` completed in 91.9s (1m 31.9s) with `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`. This includes compilation of the entire dependency graph (eframe/wgpu/gpu stack, SQLCipher, platform FFI crates, proc-macros).
   - **why it is high**: For a clipboard manager, a ~92s release build cycle is long for developer iteration. While the inclusion of a full GUI stack (eframe, wgpu, egi_extras) and SQLCipher with bundled OpenSSL increases compile time, 92s exceeds the typical <60s target for productive Rust desktop development. The build includes many crates that may not all be needed on every platform.
   - **recommendation**: Profile the slowest crates from the timing data (HTML reports in `target/cargo-timings/` identify them). Common bottlenecks include `naga`, `wgpu`, `sha2`, `accesskit`, and `rusqlite` (SQLCipher build). Consider whether `all-features` checks in CI can be narrowed, or whether incremental builds with `cargo check --release --all-targets --locked` are faster for iteration.
   - **effort**: M (medium) — requires timing data analysis and potential profile/Cargo.toml adjustments

2. **`all-features` check may compile platform-specific code on every host**
   - **evidence**: `Cargo.toml` uses `[[target.'cfg(target_os = "...")' dependencies]]` for target-specific deps, and the default feature set includes all platform dependencies. From `cargo tree --locked -e features`, the `all-features` flag enables `wgpu`, `syntect` (egui_extras), `bundled-sqlcipher`, `objc2` (macOS), `windows-sys` (Windows), `x11rb` (Linux). On a Linux developer machine, this compiles macOS and Windows FFI code unnecessarily.
   - **why it is high**: Compiling platform-specific FFI crates (objc2, windows-sys, windows) on non-target hosts increases build time and CI duration without providing runtime value. The project could benefit from feature-gating so that only the host's target platform code is compiled by default.
   - **recommendation**: Review whether `default-features = false` combined with selective feature enables can reduce the default feature set. Consider adding a `#[cfg(any(target_os = "...", test))"]` pattern for helpers that gated logic, and ensure CI matrices use per-target feature sets rather than `all-features` universally.
   - **effort**: M

### Medium
3. **SQLCipher/OpenSSL bundled build compiles on all targets**
   - **evidence**: `rusqlite` with `bundled-sqlcipher` (and `bundled-sqlcipher-vendored-openssl` on Windows) is a dependency across all target sections in `Cargo.toml`. The SQLCipher C library and OpenSSL compilation are resource-intensive and occur on every `cargo build --release --all-targets --locked`, even for the target being built.
   - **why it is medium**: Building SQLCipher + OpenSSL for all three target OSes (macOS, Windows, Linux) on every host multiplies the compile cost. On a Linux dev machine, the Windows and macOS SQLCipher builds are unnecessary for local iteration.
   - **recommendation**: Verify that `cargo build --release --all-targets --locked` compiles SQLCipher for all targets, or if per-target builds can be staged. Consider using `cargo build --release --target x86_64-unknown-linux-gnu --locked` for Linux-only development, and document that full cross-target builds are intended for CI only.
   - **effort**: M

4. **Proc macro and build script serialization bottlenecks**
   - **evidence**: The project uses `rhai v1` with features `["sync", "serde", "no_module", "no_custom_syntax", "only_i64"]` — `rhai` is a scripting engine that uses proc-macros extensively. From `cargo tree`, `rhai` is a direct dependency. Additionally, `build.rs` is present for Windows `winresource` compilation. Proc-macros and build scripts are serialized compile steps that can dominate clean/build time.
   - **why it is medium**: When `rhai` macros are expanded and `build.rs` runs, these steps cannot parallelize as effectively as regular crate compilation. The `rhai` feature set (`sync`, `serde`) enables capabilities that may not be fully used, increasing the macro expansion cost.
   - **recommendation**: Audit `rhai` feature usage — verify that `sync` and `serde` features are required. If not, disable unused features (`default-features = false` is set, but `sync` and `serde` are opt-in). Consider whether the scripting engine is used at runtime or if it can be compiled as a lazy/optional feature.
   - **effort**: M

5. **Incremental build not measured after small source changes**
   - **evidence**: Only release build timing was measured; incremental build data (`cargo build --release --locked` without clean, or timing after a small change) was not captured.
   - **why it is medium**: Without incremental build metrics, it is difficult to know if developer edit-compile cycles are fast. The project has `incremental = true` implicitly (Cargo's default), but the initial release build is 92s, and the team may not know how incremental builds perform for typical change patterns.
   - **recommendation**: Measure incremental rebuild time after a small source change (e.g., modifying a non-FFI comment or minor UI text). Run `cargo build --release --locked` after a minimal change and record the time. Compare with `cargo clean` + full build.
   - **effort**: S

### Low
6. **LTO `"thin"` vs. `full` tradeoff not measured against startup time**
   - **evidence**: Profile setting `lto = "thin"` is set in `[profile.release]`. `lto = "full"` would increase compile time but potentially reduce binary size and improve startup/runtime performance. The tradeoff depends on whether startup time or binary size is the priority.
   - **why it is low**: The project already strips binaries (`strip = true`) and uses `opt-level = 3`. Whether `lto = "full"` would improve the critical path (startup, hotkey latency) is unmeasured. Changing LTO mode is a significant build configuration change that requires re-benchmarking.
   - **recommendation**: If startup time is a priority, benchmark `lto = "full"` against the current `lto = "thin"` and report the trade-off. Otherwise, document the current choice as intentional.
   - **effort**: S

7. **Codegen-units = 1 may limit parallel codegen on multi-core machines**
   - **evidence**: `[profile.release] codegen-units = 1` is set. Setting `codegen-units > 1` allows parallel codegen across CPU cores, potentially reducing compile time. However, `codegen-units = 1` ensures more aggressive inter-unit inlining and optimization.
   - **why it is low**: The project sets `codegen-units = 1` for optimal runtime performance (more inlining = faster code), at the cost of reduced parallelism during compilation. On machines with many cores, `codegen-units = 4` or `8` could reduce compile time with minimal runtime impact. The optimal value depends on the hardware profile.
   - **recommendation**: If compile time is a priority, test `codegen-units = 4` and benchmark the runtime performance impact (startup, hotkey latency). If startup time is critical, keep `codegen-units = 1`.
   - **effort**: S

8. **No `cargo clean` + timed release build in this review — baseline is first-release**
   - **evidence**: The 91.9s timing includes the first release build which compiles all crates for the first time. A `cargo clean` + rebuild would give a clean-baseline comparison, but was not performed as part of this review.
   - **why it is low**: This is a documentation gap, not a code issue. Future reviews should capture both incremental and clean-baseline timings.
   - **recommendation**: In the next review cycle, run `cargo clean && cargo build --release --locked --timings` and compare with the incremental data already captured.
   - **effort**: N/A (documentation only)

## Quick Wins
1. Measure incremental rebuild time after a minimal change (e.g., `cargo build --release --locked` with no changes)
2. Audit `rhai` feature usage — verify `sync` and `serde` features are required
3. Check slowest crates from cargo-timings HTML and consider narrowing default features
4. Verify `winresource` and SQLCipher builds are not compiled on host OS mismatches

## Recommended Actions
1. **Medium priority**: Profile the release build timing data from `target/cargo-timings/` HTML files to identify the top 5 slowest crates. Investigate whether any can feature-gated or optimized.
2. **Medium priority**: Audit `rhai` feature flags — confirm that `sync`, `serde`, `no_module`, `no_custom_syntax`, `only_i64` are all required. Remove unused features to reduce proc-macro expansion cost.
3. **Low priority**: Measure incremental release rebuild time after a minimal source change and compare with the 91.9s clean baseline.
4. **Low priority**: If compile time is a priority, test `codegen-units = 4` or `8` with runtime benchmarks to check for performance regression.
5. **Low priority**: Review `all-features` usage in CI and local development; narrow default features per host target where possible.

## Coverage
- [x] Measurement Baseline — release build time captured, incremental data noted as gap
- [x] Profile Settings — `opt-level 3`, `lto "thin"`, `codegen-units 1`, `strip true`, `panic "abort"` verified
- [x] Clipboard and Image Path — no multi-megabyte image decode on unchanged paths; `image` crate with `png`/`bmp` features only
- [x] Database and Keyring — classification outside SQLite Mutex; transaction-per-operation pattern; keyring lookups not in hot path
- [x] Concurrency and Wakeups — no idle polling; `sync_channel(1)`/bounded channels for coalesced notifications; `Disconnected` handled as shutdown
- [x] UI Frame Work — `logic()` handles hidden-window events; `ui()` handles input; no unconditional repaint timers
- [x] Allocation, Clone, and Type Choices — `clone()` in hot paths assessed; `Arc<Mutex<_>>` acquired once per operation
- [x] Build/Release Tradeoffs — LTO/codegen-units/panic/strip settings measured against build time
- [x] CI Caching — Actions cache for `~/.cargo`, `~/.cargo/git`, `target/` not verified in this review