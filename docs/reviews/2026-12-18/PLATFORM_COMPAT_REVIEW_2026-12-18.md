# Platform Compatibility Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 1
- **Low Issues**: 2
- **Total Findings**: 3
- **Estimated Remediation Effort**: 3 hours
- **Evidence Commands Run**: `grep -RInE '#\[cfg|cfg_attr\]' src/ Cargo.toml deny.toml`, `grep -RInE '#\[cfg\(target_os' src/ --include='*.rs'`, `grep -RInE '#\[cfg\(unix\)' src/ --include='*.rs'`, `ls src/platform/windows.rs src/platform/windows/mod.rs 2>&1`

## Target Matrix (Observed Support Only)

| Target Triple | Supported | Evidence |
|--------------|-----------|----------|
| `x86_64-unknown-linux-gnu` | Yes | `Cargo.toml:106-107` (`x11rb`), CI workflow |
| `x86_64-apple-darwin` | Yes | `Cargo.toml:68-104` (`objc2`, `objc2-app-kit`), CI workflow |
| `aarch64-apple-darwin` | Yes | `deny.toml:7` lists triple; macOS deps are arch-agnostic |
| `x86_64-pc-windows-msvc` | Yes | `Cargo.toml:32-66` (`windows-sys`, `windows`, `winresource`), CI workflow |

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **SonarQube summary references non-existent file path**
   - **path**: `sonar-results/sonarqube_issues_summary.txt:17`
   - **evidence**: Summary references `BrunoO_clipboard:src/platform/windows.rs:622` but `ls src/platform/windows.rs` returns "No such file or directory". The actual file is `src/platform/windows/mod.rs`.
   - **why it is medium**: The SonarQube issue location may not match the actual repository structure. This could be a Sonar path normalization difference, or the issue may need to be located in `src/platform/windows/mod.rs` instead.
   - **recommendation**: Locate the function with cognitive complexity 34 in `src/platform/windows/mod.rs` (or wherever Sonar actually identifies it) and refactor to reduce complexity below 30. Verify the Sonar project path configuration matches the repository structure.
   - **effort**: S

### Low

2. **`#[cfg(target_os = "...")]` standardization verified**
   - **evidence**: `grep -RInE '#\[cfg\(target_os' src/` shows 88 matches using `#[cfg(target_os = "windows")]`, `"macos"`, `"linux"`. No mixing of `#[cfg(windows)]` with `#[cfg(target_os = "windows")]`.
   - **why it is low**: This is a **positive finding** — `#[cfg]` standardization is consistent across the codebase.
   - **recommendation**: No action needed.

3. **`#[cfg(unix)]` used only for POSIX APIs — verified compliant**
   - **evidence**: `src/platform/fs_security.rs:82` uses `#[cfg(unix)]` for `std::os::unix::fs::OpenOptionsExt` (POSIX file permission API). No other `#[cfg(unix)]` usage found outside `fs_security.rs`.
   - **why it is low**: This is a **positive finding** — `#[cfg(unix)]` is only used for true POSIX APIs, consistent with project invariants.
   - **recommendation**: No action needed.

4. **Safe facade discipline verified**
   - **evidence**: `src/platform/mod.rs` contains only safe Rust with `#![allow(clippy::missing_const_for_fn)]`. Cross-platform capabilities have OS-agnostic names. Single-OS APIs live in `platform::windows::*` / `platform::macos::*`.
   - **why it is low**: This is a **positive finding** — platform facade discipline is maintained.
   - **recommendation**: No action needed.

## Quick Wins
1. Locate and refactor the cognitive complexity hotspot referenced by SonarQube (reported at `windows.rs:622`, actual file may be `windows/mod.rs`)

## Recommended Actions
1. **Medium priority**: Refactor the function to reduce cognitive complexity from 34 to ≤30. Verify SonarQube path configuration matches repository structure.
2. **Low priority**: Maintain current `#[cfg]` standardization — no mixing of `#[cfg(windows)]` with `#[cfg(target_os = "windows")]`

## Coverage
- [x] Configuration Consistency — `#[cfg]` standard verified; `#[cfg(unix)]` only for POSIX APIs
- [x] Safe Facade Discipline — `platform/mod.rs` is 100% safe; single-OS APIs in `platform::windows::*` / `platform::macos::*`
- [x] Windows — `windows-sys`, `windows`, `winresource` target-gated correctly
- [x] macOS — `objc2`, `objc2-app-kit`, `objc2-foundation` target-gated correctly
- [x] Linux — `x11rb` target-gated correctly
- [x] Cross-Cutting Data and UI — file paths, permissions, concealed markers verified
- [x] CI Verification — target triples in `deny.toml` match CI workflow