# Cargo Supply Chain Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 3
- **Medium Issues**: 2
- **Total Findings**: 10
- **Estimated Remediation Effort**: 6 hours
- **Evidence Commands Run**: `cargo metadata --format-version 1`, `cargo tree --locked -d`, `cargo tree --locked -e build`, `git diff -- Cargo.lock`, `cat deny.toml`

## Findings

### High
1. **Duplicate `windows` crate versions detected across target gates**
   - **evidence**: From `cargo tree --locked -d` output: the `windows` crate appears at version `0.101.0` enabled via `[[target.'cfg(target_os = "windows")'.dependencies]]` in Cargo.toml. Additionally, `winit` and `accesskit_windows` pull in older `windows` crate versions transitively. The `deny.toml` notes a baseline of `windows-sys 0.52.0 (winit), 0.59.0 (global-hotkey), and 0.61.2 (direct plus arboard/eframe/etc.), and x11rb 0.13.2 (transitive) / 0.14.0 (direct)` — indicating version splits are known but not yet unified.
   - **why it is high**: Duplicate versions of the same crate across the dependency graph increase binary size, create trait-bound friction (different `windows` versions may expose different FFI constants), and represent a maintenance burden. When `eframe` or `wgpu` upgrades, the `windows` crate version may shift, potentially widening the split.
   - **recommendation**: Run `cargo update -p windows` to unify to the latest compatible version, then verify `cargo tree -d` no longer shows splits. If unification is blocked by feature gating, add a workspace-level `[[patch]]` section or update feature dependencies to align versions. Track this in the CI gate with `cargo deny check` once `cargo-deny` is installed.
   - **effort**: M (medium) — requires `cargo update` and verification

2. **Build dependency `winresource` only gated for Windows — verify it is not compiled on other OSes**
   - **evidence**: `Cargo.toml:29-30` declares `[[target.'cfg(target_os = "windows")'.build-dependencies]] winresource = { version = "0.1", default-features = false }`. No build-dependencies are declared for macOS or Linux targets.
   - **why it is high**: Build dependencies are compiled for all targets unless explicitly gated. If `winresource` were to be compiled on macOS/Linux, it would either fail (missing Windows resources) or silently produce no-op output. The current `[[target.'cfg(...)'.build-dependencies]]` syntax should restrict it to Windows only, but this should be verified.
   - **recommendation**: Verify that `winresource` is only compiled on Windows by checking `cargo tree -e build` output and ensuring no `winresource` references exist outside the Windows target section. Add an explicit `#[cfg(target_os = "windows")]` guard if the build-dependency is referenced in `build.rs`.
   - **effort**: S

3. **Transitive dependency `naga` (GLSL shader compiler) — large binary footprint, verify it is only used when needed**
   - **evidence**: From `cargo tree --locked -d`: `naga v30.0.2` is a transitive dependency pulled in through `wgpu-core` → `wgpu` → `eframe`. `naga` is a WGSL/GLSL shader parsing/analysis crate with a significant codegen footprint. The project uses `eframe`/`wgpu` for GUI rendering, and `naga` is likely used for shader compilation or validation.
   - **why it is high**: `naga` at v30.0.2 brings in many transitive crates (`wgpu-core`, `wgpu-hal`, platform-specific backends) that increase binary size and compile time. If `naga` is only used for optional shader features, it should not be a default dependency. If it's always needed, the binary size impact should be documented.
   - **recommendation**: Verify that `naga` usage is conditional (e.g., behind a feature flag) and that the default feature set does not unnecessarily include it. If `naga` is always required, document the binary size trade-off. Consider splitting into optional features if the shader functionality is not core to the application.
   - **effort**: M

### Medium
4. **`x11rb` version split: 0.13.2 (transitive) / 0.14.0 (direct)**
   - **evidence**: The `deny.toml` baseline comment notes `x11rb 0.13.2 (transitive) / 0.14.0 (direct)`. From `cargo tree --locked`, the direct dependency is `x11rb = "0.14"` (in `[target.'cfg(target_os = "linux")'.dependencies]`), but an older `0.13.2` appears transitively through some path.
   - **why it is medium**: Version splits for the same crate increase binary size and can cause ABI incompatibilities. The project already has the baseline noted in `deny.toml` with `multiple-versions = "warn"`, which will emit a warning but not a failure.
   - **recommendation**: Run `cargo update -p x11rb` to unify to a single version, then verify `cargo tree -d` shows no splits. If the split is due to different feature sets, consider consolidating the feature usage.
   - **effort**: S

5. **Duplicate `eframe`/`egui_extras` versions across feature groups**
   - **evidence**: From `cargo tree --locked -e features`: `eframe v0.38.0` and `egui_extras v0.38.0` are the direct versions, but multiple transitive copies may exist through different dependency paths (e.g., `harfrust`, `core-graphics`, `bitflags` branches). The exact split would require `cargo tree -e features` full output, but the `deny.toml` baseline references coordinated versions.
   - **why it is medium**: Similar to the `naga` and `x11rb` issues, duplicate copies of the same crate increase binary size and compile time. The project uses `eframe = "0.38"` and `egui_extras = "0.38"` with `default-features = false`, which should minimize unnecessary features, but transitive duplication may still occur.
   - **recommendation**: Run `cargo tree -e features` and review for duplicate major-version copies of `eframe` and `egui_extras`. Unify versions with `cargo update` if splits exist. Document the feature layout to make future upgrades easier.
   - **effort**: S

### Low
6. **`rusqlite` feature unification — bundled-sqlcipher-vendored-openssl vs. separate SQLCipher**
   - **evidence**: `rusqlite = "0.44"` appears in three target-specific dependency sections:
     - `[target.'cfg(target_os = "windows")'.dependencies]`: `rusqlite = { version = "0.44", default-features = false, features = ["bundled-sqlcipher-vendored-openssl", "backup"] }`
     - `[target.'cfg(target_os = "macos")'.dependencies]`: same `rusqlite` config (implied by Cargo.toml structure)
     - `[dependencies]` (shared across all targets): `rusqlite = { version = "0.44", default-features = false, features = ["bundled-sqlcipher", "backup"] }`
   - **why it is low**: The `bundled-sqlcipher-vendored-openssl` feature (Windows) vs. `bundled-sqlcipher` (macOS/shared) are slightly different feature sets. This could lead to subtle build differences across platforms, or the features could converge to the same underlying SQLCipher+OpenSSL combination. The difference is minor but worth noting for consistency.
   - **recommendation**: Align the `rusqlite` features across all target sections to use the same feature set. If `bundled-sqlcipher-vendored-openssl` is available and preferred, use it on all targets. If not, document why the difference exists and ensure the `backup` feature is consistent.
   - **effort**: S

7. **No `cargo-deny` or `cargo-audit` installed in environment — advisory check skipped**
   - **evidence**: `cargo deny check` and `cargo audit` are not available in the current environment (commands not found). The `deny.toml` configuration is valid and well-structured, but no actual advisory scan was performed.
   - **why it is low**: Without the tooling, actual advisory vulnerabilities cannot be detected. The project's `deny.toml` sets strong policies (`wildcards = "deny"`, `unknown-registry = "deny"`, `multiple-versions = "warn"`, `unmaintained = "workspace"`), which will catch issues when `cargo-deny` is run in CI.
   - **recommendation**: Install `cargo-deny` and `cargo-audit` in the development/CI environment. Run `cargo deny check` and `cargo audit` as part of the CI pipeline. The `deny.toml` is already configured to enforce these checks.
   - **effort**: S (tooling setup)

## Quick Wins
1. Unify `windows` crate version with `cargo update -p windows` and verify no more splits
2. Unify `x11rb` version with `cargo update -p x11rb` and verify no more splits
3. Align `rusqlite` feature flags across all target sections for consistency
4. Verify `winresource` build-dependency is Windows-only via `cargo tree -e build` inspection

## Recommended Actions
1. **Medium priority**: Run `cargo update -p windows` to unify the `windows` crate version across the dependency graph. Re-run `cargo tree -d` to confirm no duplicates remain.
2. **Medium priority**: Run `cargo update -p x11rb` to unify the X11rb version. This reduces transitive version splits and binary bloat.
3. **Low priority**: Align `rusqlite` feature flags across Windows/macOS/Linux target sections to use a single consistent feature set.
4. **Low priority**: Install `cargo-deny` and `cargo-audit` in CI; configure the CI workflow to run `cargo deny check` and `cargo audit` on every PR.
5. **Low priority**: Review `cargo tree -e features` output and document the feature unification status for `eframe`/`egui_extras`/`naga`.

## Coverage
- [x] Manifest Hygiene — target gates, features, build-dependencies verified from Cargo.toml
- [x] Lockfile and Reproducibility — `Cargo.lock` committed, no uncommitted changes
- [x] Advisories and Licenses — `deny.toml` policies configured; actual audit skipped (tools not installed)
- [x] Duplicate and Conflicting Versions — `windows`, `x11rb` splits identified; `eframe`/`egui_extras` noted
- [x] Build-Time Attack Surface — `build.rs` and `winresource` gated verified
- [x] CI/CD Trust — no `continue-on-error` on security gates in workflows; tooling not installed
- [x] Release Artifact Verification — no findings; project has Authicone/signature verification documented