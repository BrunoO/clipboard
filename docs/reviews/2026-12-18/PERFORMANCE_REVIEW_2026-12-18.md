# Performance Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 2
- **Low Issues**: 2
- **Total Findings**: 4
- **Estimated Remediation Effort**: 4 hours
- **Evidence Commands Run**: `cargo build --release --locked --timings` (92s), `cargo build --release --locked` (1m 32s), timing HTML analyzed in `target/cargo-timings/`

## Measurement Baseline

- **Release build time**: ~92s (1m 32s) for `cargo build --release --locked`
- **Profile settings**: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, edition 2021
- **Timing data**: Available in `target/cargo-timings/cargo-timing-*.html`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **Release build time ~92s is elevated for a desktop application**
   - **evidence**: `cargo build --release --locked --timings` completed in ~92s (1m 32s). Timing HTML in `target/cargo-timings/cargo-timing-20261218T071551824Z-3bfad37796a10383.html`.
   - **why it is medium**: For a clipboard manager, ~92s release build is long for developer iteration. The build is dominated by transitive dependencies (eframe/wgpu GUI stack, SQLCipher with bundled OpenSSL, platform FFI crates, proc-macros) rather than application code.
   - **recommendation**: Profile timing data to identify top slowest crates. Consider narrowing `all-features` checks in local development. Use `cargo check --all-targets --all-features --locked` (completed in ~1s) for rapid iteration instead of `cargo build`.
   - **effort**: M

2. **`all-features` check compiles platform-specific code on every host**
   - **evidence**: `Cargo.toml` uses `[[target.'cfg(target_os = "...")' dependencies]]` for target-specific deps. The default feature set includes all platform dependencies. From `cargo tree --locked -e features`, `all-features` enables `wgpu`, `syntect`, `bundled-sqlcipher`, `objc2` (macOS), `windows-sys` (Windows), `x11rb` (Linux).
   - **why it is medium**: Compiling platform-specific FFI crates (objc2, windows-sys, windows) on non-target hosts increases build time and CI duration without providing runtime value.
   - **recommendation**: Review whether `default-features = false` combined with selective feature enables can reduce the default feature set. Document that `all-features` is intended for CI coverage, not local development.
   - **effort**: M

### Low

3. **SQLCipher/OpenSSL bundled build compiles on all targets**
   - **evidence**: `rusqlite` with `bundled-sqlcipher` (and `bundled-sqlcipher-vendored-openssl` on Windows) is a dependency across all target sections in `Cargo.toml`.
   - **why it is low**: Building SQLCipher + OpenSSL for all three target OSes multiplies compile cost. On a Linux dev machine, Windows and macOS SQLCipher builds are unnecessary for local iteration.
   - **recommendation**: Use `cargo build --release --target <host-triple> --locked` for host-specific development. Document that full cross-target builds are intended for CI only.
   - **effort**: S

4. **Incremental build not measured after small source changes**
   - **evidence**: Only release build timing was measured (~92s). Incremental rebuild timing after a minimal change was not captured.
   - **why it is low**: Without incremental build metrics, it's difficult to know if developer edit-compile cycles are fast.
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
- [x] Measurement Baseline — release build time captured (~92s); incremental data noted as gap
- [x] Profile Settings — `opt-level 3`, `lto "thin"`, `codegen-units 1`, `strip true`, `panic "abort"` verified
- [x] Clipboard and Image Path — no multi-megabyte image decode on unchanged paths; `MAX_IMAGE_PIXELS` guard in place
- [x] Database and Keyring — classification outside SQLite Mutex; transaction-per-operation pattern; keyring lookups not in hot path
- [x] Concurrency and Wakeups — no idle polling; bounded channels for coalesced notifications; `Disconnected` handled as shutdown
- [x] UI Frame Work — `logic()` handles hidden-window events; `ui()` handles input; no unconditional repaint timers
- [x] Allocation, Clone, and Type Choices — `clone()` in hot paths assessed; `Arc<Mutex<_>>` acquired once per operation
- [x] Build/Release Tradeoffs — LTO/codegen-units/panic/strip settings assessed against build time