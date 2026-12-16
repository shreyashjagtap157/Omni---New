# Omni — Local Continuation Handoff

**Checkpoint:** 2026-12-15
**Repository:** `shreyashjagtap157/Omni---New`
**H0 worktree:** `C:\Users\siddh\Downloads\ABC\Omni-h0-records`
**Branch:** `h0/records-truth`, based on `e18df27822c4b1ccad403244ee6e382dfef1c118`
**Canonical main:** `24b906b6ff9dfd05aa0b83213aaadef124d2f681`
**Pinned Rust:** 1.95.0
**Workspace:** 30 Cargo packages, measured with `cargo metadata --no-deps --format-version 1`

> This handoff records the H0 truthful-baseline correction. Verify live CI and repository state before acting. Branches and worktrees are authorized by owner overrides O1/O5 in `docs/adr/0004-owner-authorized-workflow-overrides.md`; history is never rewritten.

## Mission

Complete and qualify Omni Edition 1 as a coherent, integrated language, compiler, runtime, standard-library, and tooling system. Research while implementing, bind every readiness claim to exact source, test, command, result, commit, and run, and keep implementation, qualification, formal approval, and release states distinct.

## H0 baseline result

The machine-readable authority is `ci/inventory.json`. The generated Markdown is `IMPLEMENTATION_INVENTORY.md`.

| Status | Count | IDs |
|---|---:|---|
| Verified | 14 | COMP-005–011, COMP-014, COMP-019, COMP-022–024, INST-003, PLAT-001 |
| Partial | 10 | COMP-001–004, COMP-012, COMP-013, COMP-015, COMP-016, COMP-020, COMP-021 |
| Accepted | 1 | ADR-0002 |
| Blocked | 1 | INST-002 |
| **Mandatory total** | **26** | |

COMP-017 is excluded as a duplicate of COMP-011; COMP-018 is excluded because no such requirement is registered. Neither is counted.

Every Verified record includes source, named test, exact command, observed result, a real commit, and a real hosted run identifier. The strict validator rejects missing paths or tests, empty commands/results, malformed or nonexistent commits, unknown or missing IDs, invalid statuses, missing exclusions, stale totals, and generated-Markdown drift.

## Exact CI snapshot

- Main run `48831787329` at `24b906b`: overall **failed** because macOS failed; Windows and Linux passed.
- PR run `49494706378` at `b19cb5d`: Linux and macOS validation jobs passed; the workflow was later **cancelled** after the newer `e18df27` push superseded it. The Windows job completed locked workspace tests, then later specification/C API/installer steps were cancelled.
- Rust run `49494706383` at `b19cb5d`: **passed** `cargo build --verbose` and `cargo test --verbose`.
- The newer PR Omni CI run at `e18df27` was in progress at this snapshot and is not treated as completed evidence.
- The hosted macOS runner is ARM64 (`macos-26-arm64`), not Intel. Earlier Intel-runner statements were stale.

## Current implementation corrections

- `b19cb5d` replaces the Apple ARM64 variadic `printf` path with fixed-argument `putchar` and generated integer conversion.
- `e18df27` strengthens exact `print_int` output assertions and isolates language-server temporary directories.
- COMP-015 remains Partial: `--run` means reference-machine execution, `--native` emits an object file, and the modes are mutually exclusive. No user-facing linked-native run path is claimed.
- COMP-020 remains Partial until an exact merged qualification commit completes a green hosted run.

## Audit follow-ups still open

- COMP-001–004, COMP-012, COMP-013, COMP-015, COMP-016: add the named executable evidence and correct the completion scripts or requirement wording.
- COMP-020: land PR #49 and retain a complete green run on the exact merge commit.
- COMP-021: execute `rc-stabilize.ps1` on a clean tree and retain the artifacts and report.
- ADR-0002: the decision is Accepted; formal owner attestation of a corrected qualification record remains pending.
- INST-002: obtain an owner-provisioned production-trusted Authenticode identity or approved signing service.
- D-001: the owner must decide the digest-bound EBNF comment conflict; do not edit normative bytes unilaterally.

## Required local sequence

1. Inspect `git status --short --branch`, remotes, HEAD, and all local work before synchronization. Preserve every user file and change.
2. Fetch and fast-forward only when the tree is clean and the branch relationship is understood. Never reset, clean, stash silently, force-push, or rewrite history.
3. Read the active specification, manifest, relevant ADRs, complete affected source, and live CI before semantic changes.
4. Run the scoped record checks after any inventory or evidence change:

```powershell
py -3 -m json.tool ci/inventory.json > $null
py -3 ci/generate-inventory.py --check
py -3 ci/validate-inventory-strict.py
py -3 ci/tests/test_validate_inventory_strict.py
```

5. For Rust implementation work, run the repository qualification sequence with the pinned toolchain and locked dependencies. Do not reuse stale build output as evidence.
6. Bind new results to exact commit and hosted run IDs. Update `ci/inventory.json`, regenerate the Markdown, and make all scoped status records agree.

## Non-negotiable rules

- No normative semantics may be invented locally; the active Edition 1 specification governs.
- No destructive Git or host operations; preserve user work absolutely.
- No success claim without observed, reproducible evidence.
- Do not treat a green subset of CI as full qualification.
- Do not treat a technical gate field as formal owner attestation.
- Do not treat a self-signed certificate as production trust.
- Do not describe a percentage-completed language, release, or self-hosting milestone.

**Next dependency-ordered milestone:** land PR #49 with a complete green Omni CI run on the exact merge commit, then close COMP-020. After that, repair the release qualification schema/record under release-governance authority and execute the RC stabilization cycle. Close the newly Partial product-facing records with named tests and corrected behavior.
