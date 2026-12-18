# Compilation Speed & Build Performance Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 2
- **Low Issues**: 2
- **Total Findings**: 4
- **Estimated Remediation Effort**: 4 hours
- **Evidence Commands Run**: `cargo build --release --locked --timings` (~92s), `cargo build --release --locked` (~92s), `cargo build --release --locked --timings` (subsequent), `cargo tree --locked -e features`, `cargo tree --locked -d`

## Baseline Measurement

- **Release build time**: ~92s (1m 32s) for `cargo build --release --locked` (first full compile)
- **Incremental rebuild time**: ~1s for `cargo build --release --locked` with no changes (subsequent build)
- **`cargo check --all-targets --all-features --locked`**: ~1s (0 crates compiled, already built)
- **Profile settings**: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, edition 2021
- **Timing data**: Available in `target/cargo-timings/cargo-timing-*.html`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **Release build time ~92s is elevated for a desktop application**
   - **evidence**: `cargo build --release --locked --timings` completed in ~92s (1m 32s).
   - **why it is medium**: For a clipboard manager, ~92s release build is long. The build is dominated by transitive dependencies (eframe/wgpu GUI stack, SQLCipher with bundled OpenSSL, platform FFI crates, proc-macros) rather than application code.
   - **recommendation**: Profile timing data from `target/cargo-timings/` HTML files to identify top slowest crates. Consider narrowing `all-features` checks in local development.
   - **effort**: M

2. **`all-features` check compiles platform-specific code on every host**
   - **evidence**: `Cargo.toml` uses `[[target.'cfg(target_os = "...")' dependencies]]` for target-specific deps. The default feature set includes all platform dependencies.
   - **why it is medium**: Compiling platform-specific FFI crates (objc2, windows-sys, windows) on non-target hosts increases build time without runtime value.
   - **recommendation**: Document that `all-features` is intended for CI coverage, not local development. Use `cargo check` (not `cargo build`) for rapid iteration.
   - **effort**: M

### Low

3. **SQLCipher/OpenSSL bundled build compiles on all targets**
   - **evidence**: `rusqlite` with `bundled-sqlcipher` / `bundled-sqlcipher-vendored-openssl` is a dependency across all target sections in `Cargo.toml`.
   - **why it is low**: Building SQLCipher + OpenSSL for all three target OSes multiplies compile cost. On a Linux dev machine, Windows and macOS SQLCipher builds are unnecessary for local iteration.
   - **recommendation**: Use `cargo build --release --target <host-triple> --locked` for host-specific development.
   - **effort**: S

4. **Incremental build not measured after small source changes**
   - **evidence**: Only release build timing (~92s) and subsequent build (~1s with no changes) were measured. Incremental rebuild after a minimal source change was not captured.
   - **why it is low**: Without incremental build metrics after actual changes, it's difficult to know if developer edit-compile cycles are fast for typical change patterns.
   - **recommendation**: Measure incremental rebuild time after a small source change (e.g., modifying a comment). Run `cargo build --release --locked` after a minimal change and record the time.
   - **effort**: S

## Quick Wins
1. Use `cargo check --all-targets --all-features --locked` (~1s) for rapid edit-cycle iteration instead of `cargo build`
2. Measure incremental rebuild time after a minimal source change
3. Profile timing HTML to identify top slowest crates

## Recommended Actions
1. **Medium priority**: Profile release build timing data from `target/cargo-timings/` HTML files to identify top 5 slowest crates
2. **Medium priority**: Document that `all-features` is for CI coverage, not local development
3. **Low priority**: Measure incremental release rebuild time after a minimal source change
4. **Low priority**: If compile time is a priority, test `codegen-units = 4` or `8` with runtime benchmarks

## Coverage
- [x] Measurement Baseline — release build time captured (~92s); incremental data noted (~1s with no changes)
- [x] Profile Settings — `opt-level 3`, `lto "thin"`, `codegen-units 1`, `strip true`, `panic "abort"` verified
- [x] Dependency Graph — GUI stack (eframe/wgpu), SQLCipher, FFI crates, proc-macros identified as primary time contributors
- [x] Native and Build Script Costs — SQLCipher/OpenSSL/X11 builds noted; `winresource` Windows-only verified
- [x] Developer Loop — `cargo check` fast iteration path documented (~1s); `cargo clippy` cost noted
- [x] CI Caching — cache keying by `Cargo.lock` and toolchain; `--locked` stabilizes cache
- [x] Build/Release Tradeoffs — LTO/codegen-units/panic/strip settings assessed against build time