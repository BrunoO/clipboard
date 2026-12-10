# Compilation Speed Review - 2026-12-10

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 1
- **Estimated Remediation Effort**: 1 hour (measurement)
- **Evidence Commands Run**: `cargo check --all-targets --all-features --locked` (10.16s reported by Cargo); no `cargo build --timings` run

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low
1. **Title** — No `--timings` artifact captured; build-speed conclusions are limited
   - **Severity**: Low
   - **Evidence**: Cargo check completed:
     ```text
     Finished `dev` profile [unoptimized + debuginfo] target(s) in 10.16s
     ```
     No `cargo build --all-targets --all-features --locked --timings` / release timings were run.
   - **Measured cost**: Dev check 10.16s (single run, warm cache context not isolated). No per-crate timing data.
   - **Impact**: Cannot identify slowest crates or linker bottlenecks with evidence.
   - **Recommendation**: Run clean+timings when investigating build latency:
     ```bash
     cargo clean
     cargo build --all-targets --all-features --locked --timings
     cargo build --release --locked --timings
     ```

## Quick Wins
- Capture `target/cargo-timings/` on clean builds before/after dependency changes.

## Recommended Actions
1. Measure first; optimize only hotspots shown by timings.
2. Keep release profile choices (`thin` LTO, `codegen-units=1`) as runtime/size tradeoff unless CI/build latency becomes a problem.

## Coverage
- Baseline measurement: partial (single `cargo check` duration only). `No timing data available.`
- Profile settings: reviewed (`Cargo.toml:195-202`).
- Dependency graph: duplicates observed (`cargo tree -d`); no timing attribution.
- Native/build script costs: not measured.
- Developer loop: `cargo check` passed quickly in this run (10.16s).
- CI caching: not audited in detail.
