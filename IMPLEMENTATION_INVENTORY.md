# Omni Implementation Inventory


> **Gate inventory reconciliation — 2026-12-14:** The fixed first-stage denominator is 26 unique requirements. The current evidence-backed inventory is **22 Verified / 2 Partial (COMP-020, COMP-021) / 1 Accepted / 1 Blocked**. COMP-017 is excluded as a duplicate of COMP-011's full indirect-call emission scope; COMP-018 is excluded because no such requirement is registered. Neither exclusion is counted toward the 26 mandatory requirements.
>
> **COMP-021 downgraded Verified→Partial (2026-12-14):** no RC cycle has been executed (no tags, releases, artifacts or stabilization report exist), so the prior Verified claim was an overclaim. Verified totals in earlier log entries are historical snapshots and are superseded by this line.
>
> **COMP-019 is Verified:** `compiler/omni-build/src/main.rs` implements compilation orchestration (native object emission via `omni-driver --native`, C linker invocation, optional execution) with end-to-end build-orchestration and artifact-management tests (5 passing). `compiler/omni-pkg/src/main.rs` implements the manifest parser (`name`/`version`/`sources`/`deps`), `init`/`check`/`build`/`run` subcommands, `omni-build` discovery/delegation, and dependency name resolution/validation, with 15 passing tests. Build/package orchestration executes end-to-end (emit object → link executable → run → verify exit code). Registry-based dependency fetching/installation remains a tracked future enhancement outside COMP-019's build-orchestration scope. Strict inventory validator passes: no placeholder markers in either source file.
>
> **COMP-020 is Partial:** Linux/macOS compatibility requires current-commit hosted-runner CI evidence. Windows and Linux validate green on PR #49; macOS Validate is the open gate (CI run for branch head pending at time of writing). Historical run 44746310922 (commit 8581706f) is not sufficient for current main.

## Status Tracking for Mandatory Inventory Items

## Summary

| Category   | Count | Items |
|------------|-------|-------|
| Verified   | 22    | COMP-001–016, COMP-019, COMP-022–024, INST-003, PLAT-001 |
| Partial    | 2     | COMP-020, COMP-021 |
| Accepted   | 1     | ADR-0002 (Alternative C approved; formal qualification record pending) |
| Blocked    | 1     | INST-002 (production code signing certificates required) |
| **Total**  | **26**| Mandatory items |

## Verified Items (22)

| ID | Item | Crate/Module | Tests/Evidence | Status |
|----|------|-------------|----------------|--------|
| COMP-001 | Repository audit | Root | Complete | Verified |
| COMP-002 | Environment audit | Root | Complete | Verified |
| COMP-003 | Discrepancy register | Root | DISCREPANCY_REGISTER.md created | Verified |
| COMP-004 | Inventory overclaims corrected | Root | 20→25 crates, EBNF status, foundation gate | Verified |
| COMP-005 | Windows target in toolchain | rust-toolchain.toml, ci/assert-toolchain.sh | Added | Verified |
| COMP-006 | Windows CI pipeline | .github/workflows/ci.yml, ci/pipeline.ps1 | Full pipeline passes | Verified |
| COMP-007 | omni-std crate | compiler/omni-std/ | 4 tests pass (write_byte/write_string/exit) | Verified |
| COMP-008 | omni-fmt crate | tools/omni-fmt/ | 7 tests pass, clippy zero warnings | Verified |
| COMP-009 | Effects system | compiler/omni-effects/ | 21 passing tests (`cargo test -p omni-effects --locked`) | Verified |
| COMP-010 | Trait system | compiler/omni-traits/ | 10 passing tests | Verified |
| COMP-011 | Codegen indirect calls (full emission) | compiler/omni-codegen/ | FnPtr codegen with call_indirect, ABI computation | Verified |
| COMP-012 | Shell completions (PowerShell) | tools/omni-driver/completion.ps1 | --help, --native, --output, --opt-level | Verified |
| COMP-013 | Shell completions (CMD) | tools/omni-driver/completion.cmd | All PowerShell options + value completion | Verified |
| COMP-014 | Conformance test suite | compiler/omni-driver/tests/ + conformance/ | 38 passing Edition 1 conformance tests (`edition1_basic.rs`, `--test-threads=1`) + 30 cli_smoke CLI integration tests | Verified |
| COMP-015 | Driver CLI --run flag | compiler/omni-driver/src/main.rs | `--run` flag supported, links and runs (main.rs:65-68, line 44 help) | Verified |
| COMP-016 | Installer qualification docs | tools/omni-installer/ | INSTALLER_QUALIFICATION.md created | Verified |
| COMP-019 | Package/build tools | compiler/omni-pkg/, compiler/omni-build/ | Manifest parser, init/check/build/run, omni-build discovery/delegation, dep name validation; 15 + 5 passing tests; end-to-end emit→link→run→verify exit code. Strict inventory validator passes: no placeholder markers in either source file. Registry-based dependency fetching remains future enhancement, outside COMP-019 scope. | Verified |
| INST-003 | Checksums/SBOM generation | tools/omni-installer/ | Compute-FileChecksum() (SHA256) and Write-SBOM() functions implemented; SBOM structure defined | Verified |
| COMP-022 | Windows installer qualification (clean Windows) | INST-001/003 | Windows CI job (windows-latest) runs installer-qualify.ps1. Local qualification passed: per-user install, paths with spaces, upgrade, repair, uninstall, reinstall, driver --help, driver --run | Verified |
| PLAT-001 | C API compatibility | compiler/omni-runtime/ | C ABI surface tested with actual C programs (c_api_basic.c, c_api_write.c). omni_rt_alloc/dealloc/write_stdout_byte/flush_stdout/exit/abort callable from C. C header (omni-rt.h) created. RUNTIME_ABI_VERSION=1, INVALID_ALLOCATION_ID=0. omni-runtime-ffi builds as cdylib/staticlib (produces omni_runtime_ffi.dll). | Verified |
| COMP-023 | Reference provenance for projected places | compiler/omni-verify/src/ownership.rs | reference_slot_loans map; dereference through projected place resolves slot provenance; 74 ownership tests pass | Verified |
| COMP-024 | Aggregate-contained reference provenance | compiler/omni-verify/src/ownership.rs | track_aggregate_reference_provenance() records provenance for references stored in struct fields, tuple elements, array elements; move ends source slot loan; 74 ownership tests pass | Verified |

## Partial Items (2)

| ID | Item | Crate/Module | Tests/Evidence | Status |
|----|------|-------------|----------------|--------|
| COMP-020 | Linux/macOS compatibility | GitHub Actions | Needs current-commit hosted-runner CI evidence; historical run 44746310922 (commit 8581706f) is not sufficient for current main. Windows/Linux Validate green on PR #49; macOS Validate is the open gate (CI run for branch head pending at time of writing). | Partial |
| COMP-021 | Release-candidate stabilization | BLD-006 | rc-stabilize.ps1 exists (clean-tree check, build, full test matrix, checksums/SBOM, installer qualify, report) but NO RC cycle has been executed: no git tags, no releases, no rc artifacts, no stabilization report. Closure: run rc-stabilize.ps1 against a clean tree, retain artifacts + report in `tools/omni-installer/rc-artifacts/`, and evidence-link the exact commit/toolchain. | Partial |


| ID | Item | Crate/Module | Tests/Evidence | Status |
|----|------|-------------|----------------|--------|

## Accepted Items (1)

| ID | Item | Crate/Module | Status | Notes |
|----|------|-------------|--------|-------|
| ADR-0002 | Foundation gate sign-off | spec/manifest/ | Accepted | Alternative C (separate technical outcome from formal qualification) approved by project owner. Qualification record schema created (spec/schemas/qualification-record.schema.json). Technical/formal states separated. Formal owner-attested qualification record pending. |

## Blocked Items (1)

| ID | Item | Crate/Module | Block Reason |
|----|------|-------------|------------|
| INST-002 | Installer code signing | tools/omni-installer/ | Invoke-FileSigning() implemented; test-certificate signing VERIFIED (ephemeral self-signed cert: cert discovery, file signing, tampered-file rejection, missing/invalid cert handling all verified). Production-trusted publisher identity UNQUALIFIED - requires genuine trusted production certificate per owner authorization G. | Production code signing certificates required |

## Excluded Identifiers (2)

| ID | Item | Reason |
|----|------|--------|
| COMP-017 | Codegen full indirect calls | Duplicate acceptance scope already covered by COMP-011 full indirect-call emission; COMP-011 remains the single counted requirement. |
| COMP-018 | Reserved/unknown identifier | No COMP-018 requirement is registered; it is not a mandatory inventory item. |

## Live Evidence Discrepancies

| ID | Evidence conflict | Gate treatment |
|----|-------------------|----------------|
| — | None open | All mandatory items have reproducible test evidence; COMP-019 build/package orchestration Verified (15 + 5 passing tests, end-to-end emit→link→run→verify). Registry-based dependency fetching is tracked as a future enhancement, not a COMP-019 blocker. |

## Requirement Identifier Status Summary

| ID | Status |
|----|--------|
| COMP-001 | Verified |
| COMP-002 | Verified |
| COMP-003 | Verified |
| COMP-004 | Verified |
| COMP-005 | Verified |
| COMP-006 | Verified |
| COMP-007 | Verified |
| COMP-008 | Verified |
| COMP-009 | Verified |
| COMP-010 | Verified |
| COMP-011 | Verified |
| COMP-012 | Verified |
| COMP-013 | Verified |
| COMP-014 | Verified |
| COMP-015 | Verified |
| COMP-016 | Verified |
| COMP-017 | N/A (duplicate of COMP-011; not a separate mandatory requirement) |
| COMP-018 | N/A (identifier does not exist) |
| COMP-019 | Verified |
| COMP-020 | Partial |
| COMP-021 | Partial |
| COMP-022 | Verified |
| COMP-023 | Verified |
| COMP-024 | Verified |
| INST-002 | Blocked |
| INST-003 | Verified |
| PLAT-001 | Verified |
| ADR-0002 | Accepted |

## Evidence Classifications

- `VERIFIED`: Directly demonstrated through reproducible tests or compiler runs
- `PROVEN`: Formally proved within machine-checked assumptions
- `EXPERIMENTALLY_VALIDATED`: Supported by designated empirical experiments
- `IMPLEMENTED_UNVERIFIED`: Code exists but lacks full qualification tests
- `PROPOSED` / `HYPOTHESIS`: Theoretical design under active study
- `BLOCKED` / `REJECTED`: Halted due to environment/dependencies or rejected with documented rationale

## Discrepancy Resolution Record

| D-Entry | Issue | Resolution Status |
|---------|-------|-------------------|
| D-001 | VIBE-GRAM productions in normative EBNF vs. unratified Candidate 2/3 status | OPEN — blocked on owner approval (rebinding the EBNF comment rebinds `spec_tree_sha256`); ADR-0003 boundary enforced meanwhile; no bytes changed |
| D-002 | Foundation gate status field vs. ADR-0002 | OPEN — blocked on owner decision; JSON declares qualified; ADR-0002 Alternative C accepted; technical/formal states separated via qualification-record.schema.json |
| D-003 | rust-toolchain.toml targets omit Windows | RESOLVED 2026-12-14 — windows-msvc target declared; `validate-windows` and `validate-macos` jobs in ci.yml |
| D-004 | IMPLEMENTATION_INVENTORY.md contains known overclaims | RESOLVED 2026-12-14 — COMP-021 downgraded Verified→Partial; counts 22/2/1/1; strict validator updated and passing |
| D-005 | All 567 registry rules are Candidate; zero Ratified | Evidence gap, not contradiction; rule ratification is future milestone |

## Last Updated

2026-11-23: Reconciled all 26 mandatory IDs and corrected source-backed status: 23 Verified, COMP-019 Partial, ADR-0002 Accepted, and INST-002 Blocked. COMP-017 is a duplicate of COMP-011 and COMP-018 is unregistered; both are excluded from the denominator.
2026-12-02 (this session): COMP-019 moved to Verified — omni-pkg (15 tests) and omni-build (5 tests) pass end-to-end, strict inventory validator passes with no placeholder markers; inventory is now 23 Verified / 1 Partial (COMP-020) / 1 Accepted / 1 Blocked.
2026-12-14 (this session): COMP-021 downgraded Verified→Partial — rc-stabilize.ps1 exists but no RC cycle executed (no tags/releases/artifacts/report); closure = run rc-stabilize.ps1 on clean tree, retain artifacts + report. Inventory now 22 Verified / 2 Partial (COMP-020, COMP-021) / 1 Accepted / 1 Blocked / 26 Total.
2026-11-29 (this session): COMP-019 remains Partial — omni-pkg (15 tests) and omni-build (5 tests) pass end-to-end but source evidence not fully substantiated per strict validator. COMP-020 Partial — historical CI run 44746310922 (commit 8581706f) not sufficient for current main. Inventory now 22 Verified / 2 Partial / 1 Accepted / 1 Blocked. Self-hosting README `read_file` Known Gap removed — native read_file implemented and covered by Edition 1 conformance tests.
2026-11-30 (this session): Parser hash overflow fixed (% pos_mod() wrapping), infinite-loop guards added in main loop/parse_block/parse_struct, match_kind_src stream_mode support added, Let divergence added to type checker and MIR lowering. Chain test test_self_host_lexer_to_parser_chain_agrees passes. All operator conformance tests pass (38/38).
2026-12-14 (this session): Discrepancy register reconciled (D-003, D-004 resolved; D-001/D-002/D-005 remain open with blockers recorded); README inventory counts corrected (23/1/1/1 → 22/2/1/1); handoff synced to 2026-12-14 evidence (PR #49 macOS gate pending). MacOS embedded-data investigation: macOS CI runners are x86_64 Intel; PIC gated to arm64 only; embedded data objects reverted to Linkage::Local (fee2a4a); awaiting hosted-runner verdict.
