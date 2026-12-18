# Technical Debt Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 3
- **Low Issues**: 7
- **Total Findings**: 10
- **Estimated Remediation Effort**: 6 hours
- **Evidence Commands Run**: `cargo metadata --format-version 1`, `cargo tree -d`, `grep -RInE 'TODO|FIXME|HACK|XXX|#\[allow|#!\[allow' src Cargo.toml .github 2>/dev/null`, `wc -l src/*.rs src/platform/*.rs 2>/dev/null`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **Module-level `#![allow(clippy::missing_const_for_fn)]` without per-item justification**
   - **path**: `src/platform/mod.rs:8`
   - **evidence**: `#![allow(clippy::missing_const_for_fn)]`
   - **why it is debt**: A crate-level/macro-level `allow` suppresses the `missing_const_for_fn` lint for all functions in `platform/mod.rs`, making it impossible to tell which functions are missing `const fn` qualifiers that could improve compile-time evaluation and correctness. The suppression has no `reason` comment documenting why this blanket suppression is acceptable.
   - **recommendation**: Replace the module-level `#![allow]` with per-function `#[allow(clippy::missing_const_for_fn, reason = "...")]` on only those functions that cannot be `const fn`, or add `const fn` where applicable.
   - **effort**: M

2. **`#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::many_single_char_names)]` without `reason` in color.rs `to_hsl`**
   - **path**: `src/color.rs:66-70`
   - **evidence**: `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::many_single_char_names)]`
   - **why it is debt**: Three lints suppressed together with no `reason` comment documenting why each cast or naming pattern is safe. The `to_hsl` function performs `f32` to `u8`/`u16` casts and uses single-character variable names (`r`, `g`, `b`), but the suppression does not explain why the truncation/sign loss is bounded.
   - **recommendation**: Add a `reason` comment to each lint, or split into separate `#[allow]` attributes with per-lint justification.
   - **effort**: S

3. **`#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]` without `reason` in color.rs `parse_percent_to_byte`**
   - **path**: `src/color.rs:268-270`
   - **evidence**: `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]`
   - **why it is debt**: The function casts `(pct * 2.55).round().clamp(0.0, 255.0) as u8` — while `.clamp(0.0, 255.0)` does bound the value, the suppression lacks a `reason` comment documenting this invariant, making it harder for reviewers to verify the safety of the cast.
   - **recommendation**: Add `reason = "value is clamped to 0..=255 and rounded before cast, so u8 conversion is safe"`.
   - **effort**: S

### Low

4. **`#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]` without `reason` in color.rs `parse_rgb_component`**
   - **path**: `src/color.rs:287-290`
   - **evidence**: `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]`
   - **why it is debt**: Same pattern as finding #3 — value is `.clamp(0.0, 255.0)` before cast, but no `reason` documents the invariant.
   - **recommendation**: Add `reason` comment.
   - **effort**: S

5. **`#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]` without `reason` in color.rs `parse_alpha_component` (line 1)**
   - **path**: `src/color.rs:303-306`
   - **evidence**: `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]`
   - **why it is debt**: Same pattern — no `reason` comment.
   - **recommendation**: Add `reason` comment.
   - **effort**: S

6. **`#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]` without `reason` in color.rs `parse_alpha_component` (line 2)**
   - **path**: `src/color.rs:311-314`
   - **evidence**: `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]`
   - **why it is debt**: Same pattern — no `reason` comment.
   - **recommendation**: Add `reason` comment.
   - **effort**: S

7. **`#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::many_single_char_names, clippy::suboptimal_flops)]` without `reason` in color.rs `hsl_to_rgb`**
   - **path**: `src/color.rs:356-361`
   - **evidence**: `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::many_single_char_names, clippy::suboptimal_flops)]`
   - **why it is debt**: Four lints suppressed together with no `reason`. The HSL-to-RGB conversion uses single-letter variable names (`h`, `s`, `l`, `c`, `x`, `m`) and floating-point math, but no justification is documented for why the truncations/sign losses are safe.
   - **recommendation**: Add `reason` comments or split into separate allows with per-lint justification.
   - **effort**: S

8. **`#[allow(clippy::many_single_char_names)]` without `reason` in color.rs**
   - **path**: `src/color.rs:321`
   - **evidence**: `#[allow(clippy::many_single_char_names)]`
   - **why it is debt**: Single-character variable names used without justification documented in a `reason` comment.
   - **recommendation**: Add `reason` comment or rename variables to be more descriptive.
   - **effort**: S

9. **`#[allow(clippy::cast_precision_loss)]` without `reason` in num_stats.rs**
   - **path**: `src/num_stats.rs:309`
   - **evidence**: `#[allow(clippy::cast_precision_loss)]`
   - **why it is debt**: `values.len() as f64 / total_checked as f64` — usize to f64 cast suppressed without documenting why precision loss is acceptable (values are bounded by `MAX_VALUES_PER_SERIES`).
   - **recommendation**: Add `reason` comment matching the pattern used at line 268-271.
   - **effort**: S

10. **`#[allow(clippy::cast_precision_loss)]` without `reason` in num_stats.rs**
    - **path**: `src/num_stats.rs:316`
    - **evidence**: `#[allow(clippy::cast_precision_loss)]`
    - **why it is debt**: `sum / values.len() as f64` — same pattern as finding #9, no `reason`.
    - **recommendation**: Add `reason` comment matching the pattern used at line 268-271.
    - **effort**: S

11. **`#[allow(clippy::too_many_lines, clippy::similar_names)]` without `reason` in theme.rs test**
    - **path**: `src/theme.rs:1671`
    - **evidence**: `#[allow(clippy::too_many_lines, clippy::similar_names)]`
    - **why it is debt**: Test function `test_wcag_contrast_audit` suppresses two lints with no `reason` comment documenting why the test exceeds line limits or uses similar names.
    - **recommendation**: Add `reason` comments or refactor the test into smaller functions.
    - **effort**: S

## Quick Wins
1. Add `reason` comments to the six `#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]` in `src/color.rs:268-314` that lack justification
2. Add `reason` comments to `#[allow(clippy::cast_precision_loss)]` in `src/num_stats.rs:309` and `:316`, matching the documented pattern at `:268-271`
3. Add `reason` comment to `#[allow(clippy::too_many_lines, clippy::similar_names)]` in `src/theme.rs:1671`
4. Add `reason` comment to `#[allow(clippy::many_single_char_names)]` in `src/color.rs:321`

## Recommended Actions
1. **Medium priority**: Replace module-level `#![allow(clippy::missing_const_for_fn)]` in `src/platform/mod.rs:8` with per-function `#[allow(..., reason = "...")]` or add `const fn` where applicable
2. **Medium priority**: Add `reason` comments to all `#[allow(...)]` attributes in `src/color.rs` that lack justification (findings #2-#8)
3. **Low priority**: Add `reason` comments to `#[allow(clippy::cast_precision_loss)]` in `src/num_stats.rs:309` and `:316`
4. **Low priority**: Add `reason` comment to `#[allow(clippy::too_many_lines, clippy::similar_names)]` in `src/theme.rs:1671`

## Coverage
- [x] Debt Markers and Suppressions — 10 findings (9 `#[allow]` without reason, 1 module-level `#![allow]`)
- [x] Module and Ownership Cohesion — no findings; module boundaries are clean
- [x] API and Type Debt — no findings; no public library API surface (binary-only package)
- [x] Error and Panic Debt — covered in Error Handling review
- [x] Cargo and Feature Debt — covered in Cargo Supply Chain review
- [x] Platform and Testing Debt — covered in Platform Compatibility review
- [x] Documentation Debt — covered in Documentation review