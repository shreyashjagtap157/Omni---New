# COMP-020: Linux/macOS Compatibility — Required Evidence

## Status: Partial

## Blocker

Linux/macOS compatibility requires current-commit hosted-runner CI evidence. Historical run 44746310922 (commit 8581706f) is not sufficient for current main. CI triggered by push 7bd5253; results pending.

## What Is Required

To move COMP-020 from Partial to Verified, the following must be demonstrated on the **current commit** of `main`:

1. **Linux hosted-runner CI**: `validate-linux` job in `.github/workflows/ci.yml` must pass (`ubuntu-latest`, Rust 1.95.0, targets `x86_64-unknown-linux-gnu` and `riscv64gc-unknown-none-elf`).
   - `./ci/assert-toolchain.sh`
   - `./ci/pipeline.sh pr`
   
2. **macOS hosted-runner CI**: `validate-macos` job in `.github/workflows/ci.yml` must pass (`macos-latest`, Rust 1.95.0).

3. The full verification matrix must pass on each platform:
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo check --workspace --locked`
   - `cargo build --workspace --locked`
   - `cargo test --workspace --locked -- --test-threads=1`

4. CI run IDs must be recorded and linked from the qualification record (`spec/release/qualification-record.json`) so the evidence is traceable to exact job outcomes.

## Why Historical Evidence Is Insufficient

Per the inventory rules, `CI triggered by push 7bd5253, results pending` and `historical run 44746310922 (commit 8581706f)` are not sufficient because:
- They are not on current `main` HEAD (`a922d1c`).
- The working tree has changed since those runs (including the `TempTestDir` test-isolation fix).
- Evidence must be bindable to the exact commit and workflow run ID.

## External Dependency

This requires GitHub Actions hosted-runner access for Linux and macOS, which is not available from this Windows development environment. The repository maintainer must trigger the CI workflow on the current commit and record the run IDs.

## Related Discrepancy

D-005 (All 567 registry rules are Candidate; zero Ratified) is related but separate — COMP-020 is specifically about platform CI evidence, not rule ratification.

## Acceptance Criteria

- [ ] `validate-linux` GitHub Actions run passes on current commit (run ID recorded)
- [ ] `validate-macos` GitHub Actions run passes on current commit (run ID recorded)
- [ ] Full verification matrix (fmt, clippy, build, test) passes on each platform
- [ ] Run IDs recorded in `spec/release/qualification-record.json`
- [ ] COMP-020 status updated from Partial to Verified in `IMPLEMENTATION_INVENTORY.md`
