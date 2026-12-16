# Omni Implementation Inventory

> **H0 truthful-baseline reconciliation (2026-12-15):** the fixed first-stage denominator remains 26 unique mandatory requirements. The summary, status tables, totals, and evidence bindings below are generated from `ci/inventory.json`; do not edit the generated block by hand. COMP-017 is excluded as a duplicate of COMP-011, and COMP-018 is excluded because no such requirement is registered. Neither exclusion is counted. A `Verified` status requires an existing source, a named test, an exact command, an observed result, a real commit, and a real hosted run identifier (or a locally observed exit-0 result when no hosted run exists).

<!-- BEGIN GENERATED INVENTORY: DO NOT EDIT -->

## Summary

| Category | Count | Items |
|---|---:|---|
| Verified | 14 | COMP-005, COMP-006, COMP-007, COMP-008, COMP-009, COMP-010, COMP-011, COMP-014, COMP-019, COMP-022, COMP-023, COMP-024, INST-003, PLAT-001 |
| Partial | 10 | COMP-001, COMP-002, COMP-003, COMP-004, COMP-012, COMP-013, COMP-015, COMP-016, COMP-020, COMP-021 |
| Accepted | 1 | ADR-0002 |
| Blocked | 1 | INST-002 |
| Approved-for-Deferral | 0 | — |
| **Total** | **26** | Mandatory items |

## Verified Items (14)

| ID | Item | Scope | Summary | Acceptance | Source | Test | Command | Result | Commit | CI Run | Status |
|---|---|---|---|---|---|---|---|---|---|---|---|
| COMP-005 | COMP-005 | Required-for-release | The pinned Rust 1.95.0 toolchain declares the Windows target and required components, and the Windows assertion script passes in hosted CI. | The Windows target and required Rust 1.95.0 components are declared and checked by the fail-closed toolchain assertion script. | rust-toolchain.toml<br>ci/assert-toolchain.ps1<br>.github/workflows/ci.yml | Assert pinned toolchain | pwsh -File ci/assert-toolchain.ps1 | exit 0 in the Validate (Windows, Rust 1.95.0) job of hosted run 48831787329 | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-006 | COMP-006 | Required-for-release | The Windows CI job passes pinned toolchain, workspace build, locked tests, metadata, specification gates, external C API, and installer qualification checks at main commit 24b906b. | The required Windows CI job executes the pinned toolchain and complete Windows validation on an exact commit without depending on a historical run. | .github/workflows/ci.yml | validate-windows | cargo test -j 1 --workspace --locked -- --test-threads=1 | exit 0 in the Validate (Windows, Rust 1.95.0) job of hosted run 48831787329; the hosted run itself failed only in the macOS job | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-007 | COMP-007 | Required-for-release | omni-std exposes the runtime ABI constants and write-byte entry point covered by four package tests that pass in the hosted Windows workspace test job. | The standard-library runtime ABI and write-byte surface are implemented and covered by named passing package tests. | compiler/omni-std/src/lib.rs | std_lib_abi_version_is_explicit<br>runtime_abi_version_is_propagated<br>invalid_allocation_id_is_zero<br>write_byte_is_reachable | cargo test -j 1 --workspace --locked -- --test-threads=1 | exit 0 in the Validate (Windows, Rust 1.95.0) job of hosted run 48831787329 | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-008 | COMP-008 | Required-for-release | omni-fmt has 11 package tests at the bound commit: seven formatter-library tests and four binary argument-parsing tests. | The formatter implementation and binary option parsing are covered by the complete named omni-fmt package test set. | tools/omni-fmt/src/lib.rs<br>tools/omni-fmt/src/main.rs | formats_simple_function<br>parses_help_flag | cargo test -j 1 --workspace --locked -- --test-threads=1 | exit 0 in the Validate (Windows, Rust 1.95.0) job of hosted run 48831787329; all 11 omni-fmt package tests passed | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-009 | COMP-009 | Required-for-release | The effects subsystem has 21 named package tests covering effect rows, obligations, capabilities, handlers, and mutation bypass detection. | The effects and capability subsystem is covered by its named package test suite and passes in hosted CI. | compiler/omni-effects/src/lib.rs | test_effect_row_pure<br>test_check_effect_obligations_pass<br>test_capability_grant_and_revoke | cargo test -j 1 --workspace --locked -- --test-threads=1 | exit 0 in the Validate (Windows, Rust 1.95.0) job of hosted run 48831787329; all 21 omni-effects package tests passed | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-010 | COMP-010 | Required-for-release | The trait system has 10 named package tests covering recursive resolution, coherence, obligations, mutation detection, and conformance integration. | Trait resolution and coherence are covered by the complete named omni-traits package test suite and pass in hosted CI. | compiler/omni-traits/src/lib.rs | test_slg_recursive_resolution<br>test_coherence_orphan_rule<br>test_obligation_mutation_fails | cargo test -j 1 --workspace --locked -- --test-threads=1 | exit 0 in the Validate (Windows, Rust 1.95.0) job of hosted run 48831787329; all 10 omni-traits package tests passed | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-011 | COMP-011 | Required-for-release | The codegen package emits typed indirect calls through Cranelift and the named end-to-end test verifies, emits, links, and executes the function pointer path. | A typed function pointer can be verified, lowered to an indirect native call, linked, and executed with the expected result. | compiler/omni-codegen/src/lib.rs | test_indirect_function_pointer_call_verifies_emits_and_executes | cargo test --verbose | exit 0 in hosted Rust run 49494706383 at commit b19cb5d | b19cb5dbbf311ae1bf4d45759d84b3be4508277a | 49494706383 | Verified |
| COMP-014 | COMP-014 | Required-for-release | The bound commit has 38 Edition 1 conformance tests and 36 cli_smoke integration tests, all covered by the successful hosted Rust test run. | The Edition 1 conformance corpus and driver CLI integration suite are registered and pass together in hosted CI. | conformance/edition1_basic.rs<br>compiler/omni-driver/tests/cli_smoke.rs | test_basic_integer_arithmetic<br>test_driver_help_flag | cargo test --verbose | exit 0 in hosted Rust run 49494706383 at commit b19cb5d; 38 conformance and 36 cli_smoke tests were present and passed | b19cb5dbbf311ae1bf4d45759d84b3be4508277a | 49494706383 | Verified |
| COMP-019 | COMP-019 | Required-for-release | omni-pkg has 15 tests and omni-build has 5 tests, including package run and native build execution coverage that passes in hosted CI. | Package manifest handling and build orchestration implement the declared local package scope and pass their named end-to-end tests. | compiler/omni-pkg/src/main.rs<br>compiler/omni-build/src/main.rs | run_package_builds_and_executes<br>build_arithmetic_end_to_end_runs_and_returns_result | cargo test --verbose | exit 0 in hosted Rust run 49494706383 at commit b19cb5d; all 15 omni-pkg and 5 omni-build tests passed | b19cb5dbbf311ae1bf4d45759d84b3be4508277a | 49494706383 | Verified |
| COMP-022 | COMP-022 | Required-for-release | The hosted Windows installer qualification passes install, repair, upgrade, uninstall, paths with spaces, payload binding, C API, and installed driver execution checks. | The Windows installer qualification script completes its lifecycle and installed-payload checks successfully in hosted Windows CI. | tools/omni-installer/installer-qualify.ps1<br>tools/omni-installer/omni-installer.ps1 | CycloneDX SBOM binds installed payload hashes<br>Installed driver --run using installed spec | pwsh -File tools/omni-installer/installer-qualify.ps1 -Configuration Debug -SkipBuild | exit 0 in the Qualify Windows installer payload step of hosted run 48831787329 | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| COMP-023 | COMP-023 | Required-for-release | Projected-place reference provenance is implemented and covered by ownership.rs, which has 47 tests at the bound commit and 77 tests across the omni-verify package. | Dereference through a projected place resolves the reference slot's provenance and the complete omni-verify package passes. | compiler/omni-verify/src/ownership.rs | dereference_through_projected_place_resolves_slot_provenance | cargo test --verbose | exit 0 in hosted Rust run 49494706383 at commit b19cb5d; all 77 omni-verify package tests passed | b19cb5dbbf311ae1bf4d45759d84b3be4508277a | 49494706383 | Verified |
| COMP-024 | COMP-024 | Required-for-release | Aggregate-contained reference provenance is implemented and covered by ownership.rs, which has 47 tests at the bound commit and 77 tests across the omni-verify package. | References moved into aggregate storage retain provenance and the complete omni-verify package passes. | compiler/omni-verify/src/ownership.rs | reference_move_into_projected_storage_tracks_provenance | cargo test --verbose | exit 0 in hosted Rust run 49494706383 at commit b19cb5d; all 77 omni-verify package tests passed | b19cb5dbbf311ae1bf4d45759d84b3be4508277a | 49494706383 | Verified |
| INST-003 | INST-003 | Required-for-release | The installer computes SHA-256 payload checksums and writes a CycloneDX SBOM; hosted Windows qualification validates that the SBOM binds the installed payload hashes. | Installer payload artifacts have SHA-256 checksums and a validated CycloneDX SBOM in hosted Windows qualification. | tools/omni-installer/omni-installer.ps1<br>tools/omni-installer/installer-qualify.ps1 | CycloneDX SBOM binds installed payload hashes | pwsh -File tools/omni-installer/installer-qualify.ps1 -Configuration Debug -SkipBuild | exit 0 in the Qualify Windows installer payload step of hosted run 48831787329 | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |
| PLAT-001 | PLAT-001 | Required-for-release | The runtime FFI exposes the version-1 C ABI and header, and hosted Windows CI compiles, links, and executes the c_api_basic and c_api_write C consumers. | External C consumers compile, link, and execute against the installed version-1 Omni C ABI and header in hosted Windows CI. | compiler/omni-runtime-ffi/src/lib.rs<br>compiler/omni-runtime/include/omni-rt.h<br>ci/test-c-api.ps1 | c_api_basic<br>c_api_write | pwsh -File ci/test-c-api.ps1 | exit 0 in the Test external C API consumers step of hosted run 48831787329 | 24b906b6ff9dfd05aa0b83213aaadef124d2f681 | 48831787329 | Verified |

## Partial Items (10)

| ID | Item | Scope | Summary | Acceptance | Source | Test | Command | Result | Commit | CI Run | Status |
|---|---|---|---|---|---|---|---|---|---|---|---|
| COMP-001 | COMP-001 | Required-for-architecture | A repository audit artifact is not retained in the repository, so there is no named audit check, exact command, observed result, and commit-bound evidence for the repository-audit requirement. | A commit-bound repository audit enumerates every mandatory requirement and reconciles each status to reproducible evidence. | — | — |  |  |  |  | Partial |
| COMP-002 | COMP-002 | Required-for-architecture | The pinned toolchain is recorded, but the repository has no named environment-audit script that reports the complete environment and binds an observed result to a commit. | An executable environment audit reports the required toolchain and host facts with an exact command, observed result, and commit identity. | rust-toolchain.toml | — |  |  |  |  | Partial |
| COMP-003 | COMP-003 | Required-for-architecture | DISCREPANCY_REGISTER.md exists, but no executable test validates its required entries, cross-record consistency, or current commit snapshot. | The discrepancy register is checked by a named automated test that fails on missing or stale required records. | DISCREPANCY_REGISTER.md | — |  |  |  |  | Partial |
| COMP-004 | COMP-004 | Required-for-architecture | The correction and validator are implemented in this branch, but this requirement cannot have a non-circular evidence commit because the binding lives in the inventory being corrected; closure requires a separately committed, named audit record that does not contain this binding. | Inventory overclaims are corrected and the mandatory totals are generated from machine-readable records at an exact committed revision. | IMPLEMENTATION_INVENTORY.md<br>ci/validate-inventory-strict.py | — |  |  |  |  | Partial |
| COMP-012 | COMP-012 | Required-for-release | completion.ps1 has no named automated test and omits the current --source-bytes option, so option parity and completion behavior are not verified. | PowerShell completion exposes every current driver option and is covered by a named automated test at an exact commit. | tools/omni-driver/completion.ps1 | — |  |  |  |  | Partial |
| COMP-013 | COMP-013 | Required-for-release | completion.cmd has no named automated test, duplicates --native, omits --source-bytes, and falsely says --run implies --native although the driver modes are mutually exclusive. | CMD completion matches the current driver options and semantics and is covered by a named automated test at an exact commit. | tools/omni-driver/completion.cmd | — |  |  |  |  | Partial |
| COMP-015 | COMP-015 | Required-for-release | The driver's --run option executes on the reference machine and is mutually exclusive with --native object emission; there is no user-facing linked-native run path and no test proving one. | A tested user-facing driver path links and runs a native executable, or the requirement is explicitly narrowed by the owner to reference-machine execution. | compiler/omni-driver/src/main.rs<br>compiler/omni-driver/tests/cli_smoke.rs | test_driver_run_flag<br>run_and_native_modes_are_explicit_and_mutually_exclusive |  |  |  |  | Partial |
| COMP-016 | COMP-016 | Required-for-release | INSTALLER_QUALIFICATION.md exists, but the documentation-only requirement has no named executable validation and no observed result bound to a commit. | Installer qualification documentation is validated by a named executable check whose observed result is bound to an exact commit. | tools/omni-installer/INSTALLER_QUALIFICATION.md | — |  |  |  |  | Partial |
| COMP-020 | COMP-020 | Required-for-release | Linux and macOS validation both passed at branch commit b19cb5d in run 49494706378, but that run was cancelled after a newer push and no exact merged qualification commit has a complete green run. | Linux and macOS validation both pass on the exact merged qualification commit in a completed hosted run. | .github/workflows/ci.yml | validate-linux<br>validate-macos |  |  |  |  | Partial |
| COMP-021 | COMP-021 | Required-for-release | rc-stabilize.ps1 exists, but no release-candidate cycle has produced retained artifacts, checksums, an SBOM, an installer report, a stabilization report, a tag, or a release. | A clean-tree RC stabilization cycle produces retained artifacts, checksums, SBOM, installer report, and stabilization report bound to an exact commit and toolchain. | tools/omni-installer/rc-stabilize.ps1 | — |  |  |  |  | Partial |

## Accepted Items (1)

| ID | Item | Scope | Summary | Acceptance | Source | Test | Command | Result | Commit | CI Run | Status |
|---|---|---|---|---|---|---|---|---|---|---|---|
| ADR-0002 | ADR-0002 | Required-for-architecture | ADR-0002 is Accepted and separates technical gate outcomes from formal qualification; formal owner attestation of a corrected, commit-bound qualification record remains pending. | The accepted ADR defines the technical-versus-formal qualification boundary and formal owner attestation remains a separate pending act. | docs/adr/0002-foundation-gate-qualification-evidence.md<br>spec/release/qualification-record.schema.json | — |  |  |  |  | Accepted |

## Blocked Items (1)

| ID | Item | Scope | Summary | Acceptance | Source | Test | Command | Result | Commit | CI Run | Status |
|---|---|---|---|---|---|---|---|---|---|---|---|
| INST-002 | INST-002 | Required-for-release | Production signing is blocked on an owner-provisioned production-trusted Authenticode identity or approved signing service; a self-signed test certificate cannot satisfy this requirement. | Release artifacts are signed with a production-trusted Authenticode identity and their publisher, chain, trust, and timestamp evidence are verified. | tools/omni-installer/omni-installer.ps1 | — |  |  |  |  | Blocked |

## Approved-for-Deferral Items (0)

| ID | Item | Scope | Summary | Acceptance | Source | Test | Command | Result | Commit | CI Run | Status |
|---|---|---|---|---|---|---|---|---|---|---|---|

## Excluded Identifiers (2)

| ID | Reason |
|---|---|
| COMP-017 | duplicate of COMP-011 |
| COMP-018 | no such requirement is registered |

## Requirement Identifier Status Summary

| ID | Status |
|---|---|
| ADR-0002 | Accepted |
| COMP-001 | Partial |
| COMP-002 | Partial |
| COMP-003 | Partial |
| COMP-004 | Partial |
| COMP-005 | Verified |
| COMP-006 | Verified |
| COMP-007 | Verified |
| COMP-008 | Verified |
| COMP-009 | Verified |
| COMP-010 | Verified |
| COMP-011 | Verified |
| COMP-012 | Partial |
| COMP-013 | Partial |
| COMP-014 | Verified |
| COMP-015 | Partial |
| COMP-016 | Partial |
| COMP-019 | Verified |
| COMP-020 | Partial |
| COMP-021 | Partial |
| COMP-022 | Verified |
| COMP-023 | Verified |
| COMP-024 | Verified |
| INST-002 | Blocked |
| INST-003 | Verified |
| PLAT-001 | Verified |
| COMP-017 | N/A (duplicate of COMP-011; not a separate mandatory requirement) |
| COMP-018 | N/A (identifier does not exist) |

<!-- END GENERATED INVENTORY: DO NOT EDIT -->

## Live Evidence Discrepancies

| ID | Evidence conflict | Gate treatment |
|---|---|---|
| D-001 | The normative EBNF trailing comment calls Candidate 2/3 productions normatively required while the project governance records keep them unratified. | OPEN and owner-blocked. Any controlled comment change rebinds the specification digest. No normative bytes are changed by this inventory correction. |
| D-002 | `foundation-gate.json` has a technical `qualified` field while ADR-0002 is Accepted and formal owner attestation remains pending. | The technical and formal states remain distinct. No formal qualification is inferred. |
| D-004 | The prior inventory claimed 22 Verified / 2 Partial / 1 Accepted / 1 Blocked without binding every Verified row to source, named test, exact command, observed result, commit, and run. | Corrected to the H0 recomputed 14 Verified / 10 Partial / 1 Accepted / 1 Blocked classification. The machine-readable authority is `ci/inventory.json`; the strict validator enforces it. |
| D-005 | All registry rules remain Candidate, so rule-level ratification obligations are vacuous. | Evidence gap, not a contradiction. Ratification remains a future milestone. |
| D-006 | Native `print_int` previously normalized host newline conventions; exact-output coverage now uses a fixed-argument `putchar` path on Apple ARM64. | The `b19cb5d` implementation and `e18df27` exact-output tests are commit-bound. COMP-020 remains Partial until an exact merged qualification commit completes. |

## Evidence Classifications

- `Verified`: Directly demonstrated through a named reproducible test or command with an observed result and exact commit identity.
- `Proven`: Formally proved within machine-checked assumptions.
- `Experimentally validated`: Supported by designated empirical experiments.
- `Implemented unverified`: Code exists but lacks the required qualification evidence.
- `Proposed` / `Hypothesis`: Theoretical design under active study.
- `Blocked` / `Rejected`: Halted because of an exact missing dependency or owner input, or rejected with documented rationale.

## Discrepancy Resolution Record

| D-Entry | Issue | Resolution Status |
|---|---|---|
| D-001 | VIBE-GRAM productions in normative EBNF versus unratified Candidate 2/3 status | OPEN — owner approval and governed digest rebinding are required. |
| D-002 | Foundation gate technical field versus ADR-0002 formal qualification | OPEN — ADR-0002 is Accepted; formal owner attestation of a corrected qualification record is pending. |
| D-003 | Windows toolchain target and CI were absent | RESOLVED — the Windows target, toolchain assertion, and hosted Windows validation job exist. |
| D-004 | Inventory status and evidence records overclaimed readiness | CORRECTED 2026-12-15 — machine-readable inventory, generated Markdown, and evidence-bound validator are now authoritative. |
| D-005 | All registry rules are Candidate | OPEN evidence gap — future ratification work; not silently changed here. |

## Last Updated

2026-12-15: Applied the H0 audit to the repository status records. The mandatory inventory is now 14 Verified / 10 Partial / 1 Accepted / 1 Blocked / 26 Total, with COMP-017 and COMP-018 excluded. Every Verified row is bound to source, a named test, an exact command, an observed result, a real commit, and a real hosted run identifier. The live source count is 77 `omni-verify` package tests, including 47 in `ownership.rs`; `omni-fmt` has 11 package tests; `cli_smoke.rs` has 36 tests and `edition1_basic.rs` has 38.
