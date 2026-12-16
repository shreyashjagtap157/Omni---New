# CI coverage gaps

## Purpose and evidence labels

This document records differences in test execution between the Omni CI Pipeline and the Rust workflow. It does not change either workflow.

- **VERIFIED** means the statement was read directly from a repository file or GitHub Actions run log.
- **PROPOSED** means a coverage-policy statement or a deferred decision rather than an execution result.

## Test execution configurations

**VERIFIED:** `ci/pipeline.sh` and `ci/pipeline.ps1` run the workspace tests with one build job and one test thread:

```text
cargo test -j 1 --workspace --locked -- --test-threads=1
```

**VERIFIED:** `.github/workflows/rust.yml` runs the workspace tests with Cargo's default build and test concurrency:

```text
cargo test --verbose --workspace --locked
```

The Rust workflow does not pass `-j 1` or `--test-threads=1`, so it exercises the default parallel configuration. The pipeline exercises the single-threaded configuration.

## Linux `ETXTBSY` divergence

**VERIFIED:** GitHub Actions run [49723821759](https://github.com/shreyashjagtap157/Omni---New/actions/runs/49723821759), at head `2de259403b7428d43abb97864600c290d74069b6`, failed in Rust workflow job `153173499659`. The Build step passed and the Run tests step failed. Its log records:

```text
compiler/omni-driver/../../conformance/edition1_basic.rs:136:10:
linked native conformance executable must run: Os { code: 26, kind: ExecutableFileBusy, message: "Text file busy" }
```

**VERIFIED:** This cited Linux `ETXTBSY` defect surfaced only under the Rust workflow's default parallel configuration. At the same head `2de259403b7428d43abb97864600c290d74069b6`, [Omni CI Pipeline run 49723821761](https://github.com/shreyashjagtap157/Omni---New/actions/runs/49723821761) completed successfully, including its single-threaded Linux, macOS, and Windows workspace-test steps.

**VERIFIED:** The upstream remediation is tracked by open [PR #61](https://github.com/shreyashjagtap157/Omni---New/pull/61), "fix(driver): make native launch reliable on Linux under parallel execution." At its head `350218b7277fee1440397981f8c5cd8dc30d0bcc`, [Rust run 49743978561](https://github.com/shreyashjagtap157/Omni---New/actions/runs/49743978561) completed successfully, including the default-parallel Linux build and test steps. This is evidence for the proposed upstream fix, but the defect is not claimed as fixed until PR #61 merges.

## Required complementary coverage

**PROPOSED:** Both configurations are required. The single-threaded pipeline configuration provides deterministic execution of the workspace suite, while the Rust workflow's default parallel configuration exercises concurrency that the pipeline intentionally does not reproduce. Removing either path would leave one of these execution modes untested.

**PROPOSED:** Changing the pipeline's test threading is deliberately deferred to the Linux-toolchain investigation tracked under `TASK-8`. This change does not modify `ci/pipeline.sh` or `ci/pipeline.ps1`.

## Other workflow scope differences

**VERIFIED:** The Rust workflow runs on `ubuntu-latest` and directly runs the workspace build and test commands. The Omni CI Pipeline also validates macOS and Windows, and its Linux and macOS jobs invoke `ci/pipeline.sh` while the Windows job invokes `ci/pipeline.ps1`.

**VERIFIED:** The Omni CI Pipeline additionally runs formatting, workspace checking, strict Clippy, locked metadata and dependency-tree checks, the conformance, audit, and topology tools, isolated memory-model research, strict inventory validation, external C API consumer tests, and installer qualification. The Rust workflow does not itself run those commands. Those pipeline checks remain required in their existing workflow; the Rust workflow is complementary rather than a replacement.

## Rust workflow job timeout

**VERIFIED:** `.github/workflows/ci.yml` gives each platform validation job a `timeout-minutes: 90` ceiling. The Rust workflow now uses the same 90-minute job ceiling. It does not invoke `ci/pipeline.sh`, so it does not inherit that script's mode-specific `TIMEOUT_PR`, `TIMEOUT_MAIN`, `TIMEOUT_NIGHTLY`, or `TIMEOUT_QUAL` values.

## Non-claims

This document does **not** claim that the Linux `ETXTBSY` defect is fixed. It does **not** claim that the Rust workflow, the Omni CI Pipeline, the repository, any release, or any platform is qualified. It does not quantify coverage, grant a release gate, or change the pipeline's test threading.
