# Cargo Supply Chain Review - 2026-12-02

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 4 (0 Critical, 0 High, 1 Medium, 3 Low)
- **Estimated Remediation Effort**: 1.5 hours
- **Evidence Commands Run**:
  - `cargo metadata --format-version 1 --locked | jq '{total_packages: (.packages | length), direct_deps: (.packages[] | select(.name == "cipherclipboard") | .dependencies | length), build_scripts: ([.packages[] | select(.targets[]?.kind[]? == "custom-build") | .name] | unique | length), proc_macros: ([.packages[] | select(.targets[]?.kind[]? == "proc-macro") | .name] | unique | length)}'`
  - `cargo tree --locked -d` *(from `baseline_evidence.txt`)*
  - `cargo tree --locked -e build`
  - `cargo tree --locked -i x11rb@0.13.2` and `cargo tree --locked -i getrandom@0.3.4`
  - `git diff -- Cargo.lock` and `git log -n 5 --stat -- Cargo.lock`
  - `grep -RIn 'uses:' .github/workflows`
  - `cargo deny --version; cargo audit --version` *(**Unavailable / Skipped**: `error: no such command: deny`, `error: no such command: audit`)*
  - Direct inspection of `Cargo.toml`, `Cargo.lock`, `deny.toml`, `build.rs`, `.github/workflows/{ci,release,sonarcloud}.yml`, `scripts/windows/{setup.iss,package-msix.ps1}`, `scripts/install-macos.sh`, `docs/SECURITY_LESSONS.md`, `docs/MULTIPLATFORM_LESSONS.md`

**Baseline Note (HEAD `16fd0e4`):** Manifest hygiene, lockfile reproducibility, `deny.toml` policy (`wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, `ignore = []`), GitHub Actions SHA pinning, and Windows/Linux release verification (Authenticode, static vendored OpenSSL, SHA-256, SLSA attestations) are all in strong shape. Score is capped at `8/10` due to 1 Medium finding (unpinned `choco install innosetup` in `release.yml`) and the inability to execute `cargo deny check` / `cargo audit` locally in this VM (reported explicitly as skipped below).

---

## Dependency Posture Summary (Measured)

| Metric | Measured Value | Source |
|---|---|---|
| Direct dependencies (incl. target-gated & dev/build) | 33 | `cargo metadata --format-version 1 --locked` |
| Total resolved packages (all targets in `Cargo.lock`) | 541 | `cargo metadata --format-version 1 --locked` |
| Crates with `custom-build` (`build.rs`) scripts | 71 | `cargo metadata --format-version 1 --locked` |
| `proc-macro` crates in graph | 34 | `cargo metadata --format-version 1 --locked` |
| `windows` crate versions in `Cargo.lock` | 1 (`0.62.2`, unified) | `Cargo.lock` |
| `windows-sys` crate versions in `Cargo.lock` | 3 (`0.52.0`, `0.59.0`, `0.61.2`) | `Cargo.lock` |
| `egui` trio coordination | `eframe 0.37` / `egui_extras 0.37` / `egui_material_icons 0.9` | `Cargo.toml:108-110` |
| Ignored advisories in `deny.toml` | 0 (`ignore = []`) | `deny.toml:13` |
| GitHub Actions `uses:` pinned to full 40-char SHAs | 19 / 19 (100%) | `grep -RIn 'uses:' .github/workflows` |
| Local `cargo deny check` / `cargo audit` | **Skipped (not installed)** | `cargo deny --version; cargo audit --version` |

---

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### 1. Unpinned third-party tool installation (`choco install innosetup`) on Windows release runner
1. **Dependency / control** — Chocolatey `innosetup` package in `.github/workflows/release.yml` (`release-windows` job).
2. **Severity** — Medium
3. **Evidence** — `.github/workflows/release.yml:72-75`:
```yaml
      - name: Install Inno Setup
        run: |
          choco install innosetup -y --no-progress
          echo "C:\Program Files (x86)\Inno Setup 6" >> $env:GITHUB_PATH
```
4. **Risk** — Release tampering / floating third-party binary trust. Unlike GitHub Actions (all pinned to 40-char SHAs) and `vc_redist.x64.exe` (Authenticode-verified at `release.yml:109-112`), `choco install innosetup` installs an unpinned latest version without hash verification on a job granted `contents: write`, `id-token: write`, and `attestations: write`.
5. **Recommendation** — Pin an explicit version (`choco install innosetup --version=<pinned> -y --no-progress`) and assert the SHA-256 hash of `C:\Program Files (x86)\Inno Setup 6\ISCC.exe` (or download from a pinned URL with SHA-256 + Authenticode verification).
6. **Follow-up test** — Trigger `release.yml` via `workflow_dispatch` on a test tag or dry-run branch and verify the version-pinned install and hash assertion pass.

### Low

#### 2. Local `cargo-deny` and `cargo-audit` execution unavailable in this environment
1. **Dependency / control** — Advisory and license verification tooling (`cargo-deny`, `cargo-audit`).
2. **Severity** — Low
3. **Evidence** — Command output:
```text
$ cargo deny --version 2>&1 || true; cargo audit --version 2>&1 || true
error: no such command: `deny`
error: no such command: `audit`
```
4. **Risk** — Local review cannot independently verify current RustSec advisories or license compliance against `Cargo.lock` (HEAD `16fd0e4`). CI mitigates this via `EmbarkStudios/cargo-deny-action@17aeb3c839e42274e2b8adf721c8c65edfdc74dd` (`.github/workflows/ci.yml:125`), which runs `cargo deny check` on every push/PR; `cargo-audit` is not run separately in CI.
5. **Recommendation** — Run `cargo deny check` on a machine/runner with `cargo-deny` installed (or verify the latest CI `Supply Chain & Security Audit` run for commit `16fd0e4`). Optionally pre-install `cargo-deny` in dev/review environments.
6. **Follow-up test** — Confirm green status on the `Supply Chain & Security Audit` job in `.github/workflows/ci.yml` for `16fd0e4`.

#### 3. Local macOS bundle script builds without `--locked`, and CI release workflow has no macOS release/attestation job
1. **Dependency / control** — `scripts/install-macos.sh` and `.github/workflows/release.yml`.
2. **Severity** — Low
3. **Evidence** — `scripts/install-macos.sh:15-16`:
```bash
echo "📦 Building ${APP_NAME} v${APP_VERSION} in release mode..."
cargo build --release
```
And `.github/workflows/release.yml` defines only `release-windows` (`line 22`) and `release-linux` (`line 183`), whereas `deny.toml:4-9` targets four triples including `x86_64-apple-darwin` and `aarch64-apple-darwin`.
4. **Risk** — Reproducibility drift when building macOS release bundles locally (Cargo may silently update `Cargo.lock` without `--locked`), and lack of automated SLSA provenance / SHA-256 checksums for macOS artifacts if distributed.
5. **Recommendation** — Change `scripts/install-macos.sh:16` to `cargo build --release --locked`. If macOS binaries are distributed via GitHub Releases, add a `release-macos` job to `.github/workflows/release.yml` with `--locked`, SHA-256 checksums, and `actions/attest-build-provenance`.
6. **Follow-up test** — Run `scripts/install-macos.sh` on macOS and verify it succeeds with `--locked` without modifying `Cargo.lock`.

#### 4. Direct `x11rb = "0.14"` creates an avoidable duplicate alongside transitive `x11rb 0.13.2` on Linux
1. **Dependency / control** — `x11rb` (`Cargo.toml:105`) and `x11rb-protocol`.
2. **Severity** — Low
3. **Evidence** — `Cargo.toml:104-105`:
```toml
[target.'cfg(target_os = "linux")'.dependencies]
x11rb = { version = "0.14", features = ["xtest"] }
```
Command output (`cargo tree --locked -i x11rb@0.13.2`):
```text
x11rb v0.13.2
├── arboard v3.7.0
│   ├── cipherclipboard v0.5.0 (/home/antigravity/BrunoO/clipboard)
│   └── egui-winit v0.37.0
│       └── eframe v0.37.0
│           └── cipherclipboard v0.5.0 (/home/antigravity/BrunoO/clipboard)
├── global-hotkey v0.10.0
│   └── cipherclipboard v0.5.0 (/home/antigravity/BrunoO/clipboard)
└── winit v0.30.13
```
And `baseline_evidence.txt:285-295` confirms both `x11rb v0.13.2` + `x11rb-protocol v0.13.2` and `x11rb v0.14.0` + `x11rb-protocol v0.14.0` are compiled on Linux.
4. **Risk** — Compile-time, binary-size, and maintenance overhead (not a security vulnerability). Also noted in `deny.toml:42-45`.
5. **Recommendation** — If `src/platform/linux.rs` does not rely on `0.14`-only APIs, either align `Cargo.toml:105` to `x11rb = { version = "0.13", features = ["xtest"] }` until `arboard`/`global-hotkey`/`winit` move to `0.14`, or keep `0.14` and re-check after the next `eframe`/`winit` upgrade.
6. **Follow-up test** — Run `cargo tree --locked -d` on Linux to confirm `x11rb` and `x11rb-protocol` disappear from the duplicate list.

---

## Quick Wins
1. **Pin `innosetup` version + hash in `.github/workflows/release.yml:74`** — ~20 min, closes the only unpinned release-runner binary install.
2. **Add `--locked` to `scripts/install-macos.sh:16`** — ~2 min, enforces lockfile reproducibility on local macOS builds.
3. **Align `x11rb` to `0.13` (if API-compatible) in `Cargo.toml:105`** — ~10 min, eliminates two duplicate crates (`x11rb` and `x11rb-protocol`) from Linux builds.

## Recommended Actions
1. **Before next release (Medium):** Pin `innosetup` version and verify its executable hash in `.github/workflows/release.yml`.
2. **CI / Release hygiene (Low):**
   - Confirm CI `Supply Chain & Security Audit` (`cargo deny check`) is green for commit `16fd0e4` (since local `cargo-deny`/`cargo-audit` were unavailable).
   - Add `--locked` to `scripts/install-macos.sh:16`.
3. **Maintenance / Build hygiene (Low):**
   - Evaluate unifying `x11rb` on `0.13` until `winit`/`arboard`/`global-hotkey` adopt `0.14`.
   - Continue tracking transitive duplicates (`windows-sys` 0.52/0.59/0.61, `syn` 2/3, `thiserror` 1/2, `getrandom` 0.3/0.4 via `rfd` → `ashpd` → `rand 0.9.5`) during future `eframe`/`rfd` upgrades.

---

## Coverage

| Checklist Category | Status / Findings |
|---|---|
| 1. Manifest Hygiene | Reviewed (`Cargo.toml`, `build.rs`). No wildcards, open ranges, or unversioned git deps; target-gated deps (`winresource`, `windows-sys`, `windows`, `objc2*`, `x11rb`) match source usage; bundle metadata matches `scripts/install-macos.sh`. **No findings in this category.** |
| 2. Lockfile and Reproducibility | Reviewed (`Cargo.lock`, `git log -- Cargo.lock`, `.github/workflows/*`, `scripts/install-macos.sh`). `Cargo.lock` tracked and clean (`git diff` empty); recent lockfile diff (`c75627d`) cleanly removed `hex`/`rand` (-165/+10 lines); CI/release use `--locked`; `cargo metadata --locked` and `cargo tree --locked` succeed. **1 Low finding (#3).** |
| 3. Advisories and Licenses | Reviewed (`deny.toml`). `wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, crates.io-only allow-list, explicit license allow-list, `ignore = []` (no stale advisory ignores). Local `cargo deny check` and `cargo audit` **unavailable/skipped** in this VM. **1 Low finding (#2).** |
| 4. Duplicate and Conflicting Versions | Reviewed (`cargo tree --locked -d`, `Cargo.lock`). `windows` unified on `0.62.2`; `eframe`/`egui_extras`/`egui_material_icons` coordinated; `windows-sys` 3-way split documented in `deny.toml:42-45`. **1 Low finding (#4).** |
| 5. Build-Time Attack Surface | Reviewed (`cargo metadata`, `build.rs`, `ci.yml`, `release.yml`). 71 `custom-build` crates and 34 `proc-macro` crates across all targets; project `build.rs` is Windows-only (`winresource`, no network); native deps (`libx11-dev`, `libxcb1-dev`, `libdbus-1-dev`, `libssl-dev`, `pkg-config`, vendored OpenSSL on Windows) documented and verified in CI. **No findings in this category.** |
| 6. CI/CD Trust | Reviewed (`.github/workflows/{ci,release,sonarcloud}.yml`). 19/19 `uses:` pinned to 40-char SHAs; workflow-level `contents: read`; write scopes only on release jobs; zero `continue-on-error`; `cargo-deny-action` SHA-pinned; Sonar fails loudly on `push` to `main` when token is missing. **1 Medium finding (#1).** |
| 7. Release Artifact Verification | Reviewed (`.github/workflows/release.yml`, `scripts/windows/{setup.iss,package-msix.ps1}`, `scripts/install-macos.sh`). `vc_redist.x64.exe` Authenticode verified; static vendored OpenSSL linkage asserted (no external `libcrypto-*-x64.dll`); SHA-256 (`--` before globs on Linux) and SLSA attestations published for Windows & Linux. **1 Low finding (#3 — macOS local-only bundling).** |
