# Omni Discrepancy Register

**Repository:** C:\Users\siddh\Downloads\ABC\Omni---New  
**Branch:** h0/records-truth (integration: main @ 24b906b)
**Snapshot commits:** H0 baseline `e18df27` (branch base) / canonical `main` `24b906b`
**Created:** 2026-11-19  
**Status:** Active — open items require governed resolution, not unilateral edits

---

## Purpose

This register records exact conflicts between repository artifacts (specification, grammar, manifest, registry, ADRs, compiler code, tests) so they can be resolved through the proper candidate/edition/ADR process. Per AGENTS.md §3.3 and `.agents/rules/omni-specification-governance.md`, no implementation change may silently override normative specifications, and no manifest digest, grammar text, registry lifecycle state, or parser profile may be altered to manufacture false consistency.

Entries below are **read-only observations**. None have been resolved by editing any artifact. Resolution requires explicit approval/authority.

---

## Entry D-001: VIBE-GGRAM productions in normative EBNF vs. unratified Candidate 2/3 status

**Contradiction:** `spec/grammar/omni-edition1.ebnf` ends with a trailing block labelled
`(* VIBE-GRAM extensions – normatively required productions that the baseline EBNF omitted *)`
(lines 392-396) defining `pipeline_operator`, `newline_termination`, `projection_shorthand`,
and `command_call`. The comment calls them "normatively required productions." Yet those same
constructs are unratified Candidate 2 / Candidate 3 syntax.

**Provenance / lifecycle state of each side:**

| Artifact | Location | Statement | Status |
|---|---|---|---|
| AGENTS.md §3.2.4 | Appended EBNF VIBE-GRAM productions are "unratified errata and exploratory candidates; not active in the baseline grammar contract" | Inactive | Unratified |
| spec/grammar/candidate2-erratum.md | `status: pre-release`, `signature_state: pending`, `implementation_impact: "none"`, "not signed or applied; Candidate-1 baseline continues to govern" | Pre-release | Not applied |
| docs/adr/0003 | ADR-0003 accepted: strict Edition 1 default; candidate syntax only via explicit `ExperimentalVibeSyntax` parser profile; "does not modify the normative grammar, manifest, registry lifecycle states, release digest" | Accepted implementation decision | Boundary enforced |
| docs/grammar-reconciliation.md | VIBE-GRAM-0001…0007 "not in force"; "This defect is real and it is not fixed by editing the EBNF"; `LEX-0002`/`GRAM-0002`/`GRAM-0003` are Edition 1 baseline in force | Open defect | Not in force |
| spec/grammar/omni-edition1.ebnf | Trailing block calls VIBE-GRAM productions "normatively required productions that the baseline EBNF omitted" | Bytes inside `spec_tree_sha256` digest | Contradicts the above |
| spec/registry/rules.json | `VIBE-GRAM-*` rules recorded with lifecycle status `Candidate`, not `Ratified` | Candidate | Not ratified |
| compiler/omni-parse | `Parser::from_source` selects `ParserProfile::Edition1` and rejects `|>`, `?.`, prefix-dot, `_` expression; `ExperimentalVibeSyntax` opts into experiments | Default profile = strict Edition 1 | Implemented per ADR-0003 |

**Exact bytes in conflict:** `spec/grammar/omni-edition1.ebnf` lines 392-396:
```
(* VIBE-GRAM extensions – normatively required productions that the baseline EBNF omitted *)
pipeline_operator = (expression) "|>" expression;
newline_termination = statement "\n";
projection_shorthand = struct_field "=" identifier;
command_call = identifier "(" [ expression { "," expression } [ "," ] ] ")";
```
These bytes participate in `spec_tree_sha256 = 3986c2a71d9e5e4092331d025079055f34b98aa4179de1684b64e28bde74e6ed`
bound by `spec/manifest/omni-edition1.manifest.json` and `spec/release/foundation-gate.json`.

**Risk:** A reader could interpret the EBNF comment as making VIBE-GRAM constructs normative Edition 1 authority, while ADR-0003, the candidate2 erratum, the registry, and grammar-reconciliation all state they are not in force. This is a genuine authority conflict.

**Classification:** Editorial/documentation defect in the EBNF comment (the word "normatively required" overstates the status of unratified productions). It is NOT a change to syntax, semantics, or compatibility.

**Required authority for resolution:** The grammar comment should be brought into alignment with ADR-0003 and the candidate2 erratum through the controlled specification process. This does NOT require changing the manifest digest, registry lifecycle, parser profile, or production parser — only rewording the EBNF comment (which would still rebind `spec_tree_sha256` and require manifest/gate digest updates through the established process). Any such change requires explicit approval and cannot be done unilaterally.

**Decision (this session):** Recorded only. No bytes changed. ADR-0003 remains the accepted boundary.

---

## Entry D-002: Foundation gate technical status versus formal qualification (ADR-0002 Accepted)

**Contradiction:** `spec/release/foundation-gate.json` declares `OMNI-IMP-0.0.0.13` as `"status": "qualified"` with empty `blocked_reasons`. ADR-0002 is now `Status: Accepted` and explicitly separates the technical gate outcome from formal qualification, while `docs/foundation-gates.md` states that formal sign-off remains unresolved and that the `qualified` field must not be treated as independent sign-off.

**Provenance:**

| Artifact | Location | Statement | Status |
|---|---|---|---|
| spec/release/foundation-gate.json | `"gate": "OMNI-IMP-0.0.0.13", "status": "qualified"` | Technical gate declaration | Declared in JSON |
| docs/adr/0002 | Status: Accepted; Alternative C separates technical CI outcome from formal qualification | Accepted decision | Accepted |
| docs/foundation-gates.md | "0.0.0.13 gate closure (technical checks passed; formal sign-off unresolved)"; "master mandate §68 explicitly says not to infer qualification from that field alone" | Formal sign-off pending | Documented |

**Risk:** Calling the foundation gate "formally qualified" based solely on the JSON status field overstates the evidence. Technical CI checks passed on specific commits, but formal sign-off is unresolved.

**Classification:** Clarificatory / documentation alignment issue. The JSON status field is a consistency declaration, not independent formal qualification.

**Required authority:** The project owner must attest an exact corrected candidate, scope, technical evidence, and gaps after the qualification record and schema are corrected.

**Decision (2026-12-15):** ADR-0002 is Accepted. Formal qualification remains pending. No normative or release artifact was changed by this status-record correction.

---

## Entry D-003: rust-toolchain.toml targets omit Windows despite "Windows first" mandate

**Observation:** `rust-toolchain.toml` declares `targets = ["x86_64-unknown-linux-gnu", "riscv64gc-unknown-none-elf"]`. The host is Windows (x86_64-pc-windows-msvc) and the master goal mandates Windows as the first fully supported platform. No Windows target is declared in the toolchain, and no CI workflow targets Windows (`.github/workflows/` only runs on `ubuntu-latest`).

**Risk:** Windows support cannot be claimed or qualified without a declared Windows target and Windows CI. This is a platform-gap, not a contradiction within the specification.

**Classification:** Platform gap / roadmap item. Windows toolchain target and CI must be added to qualify Windows support.

**Required authority:** Implementation decision within delegated authority (adding a target and CI), but must be coordinated with the Windows installer/distribution work.

**Resolution (2026-12-14, verified):** RESOLVED. `rust-toolchain.toml` now declares `targets = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "riscv64gc-unknown-none-elf"]`; `.github/workflows/ci.yml` runs `validate-windows` on `windows-latest` and `validate-macos` on `macos-latest` (with macOS gated as experimental compatibility, Windows as required platform per the gate-readiness job). COMP-005 (toolchain target), COMP-006 (Windows CI pipeline) and COMP-022 (Windows installer qualification) are marked Verified in IMPLEMENTATION_INVENTORY.md.

---

## Entry D-004: IMPLEMENTATION_INVENTORY.md lacked mandatory evidence bindings

**Overclaims corrected (2026-12-15):** COMP-001, COMP-002, COMP-003, COMP-004, COMP-012, COMP-013, COMP-015, and COMP-016 were marked Verified without the required source, named test, exact command, observed result, commit, and run binding. COMP-015 additionally claimed that `--run` "links and runs"; the driver defines `--run` as reference-machine execution and `--native` as object emission, with mutually exclusive modes.

**Corrected counts:** The mandatory inventory is **14 Verified / 10 Partial / 1 Accepted / 1 Blocked / 26 Total**. COMP-017 remains excluded as a duplicate of COMP-011; COMP-018 remains excluded because no such requirement is registered.

**Resolution:** `ci/inventory.json` is the machine-readable authority. `ci/generate-inventory.py` renders totals and details deterministically into `IMPLEMENTATION_INVENTORY.md`. `ci/validate-inventory-strict.py` validates IDs, statuses, totals, exclusions, source paths, named tests, exact commands, observed results, real commits, hosted run IDs, and generated-file drift. Regression fixtures cover the required negative cases for machine and Markdown inventories, including three-state commit and hosted-run identity resolution (present, absent, unverifiable), mismatched run-head rejection, and API-confirmed acceptance.

**Source-count correction:** `compiler/omni-verify/src/ownership.rs` has 47 `#[test]` functions, while the complete `omni-verify` package has 77 tests across `ownership.rs`, `lib.rs`, `mir_verifier.rs`, and `llvm_val.rs`. The earlier "75 package tests" statement was stale.

**Classification:** Inventory and validation correction. No product or normative bytes changed.

---

## Entry D-005: All 567 registry rules are `Candidate`; zero `Ratified` rules

**Observation:** `spec/registry/rules.json` holds 567 rules (557 Candidate + 3 Superseded + 7 STAGE0 Candidate), all with `"status": "Candidate"`. `docs/foundation-gates.md` §Evidence schemas confirms "all 567 rules Candidate (Ratified obligations vacuous)," zero E-code diagnostics, zero witness records.

**Risk:** `omni-audit` linkage reaper and `omni-conform` can pass vacuously because witness obligations attach only to `Ratified` rules. No rule-level conformance evidence exists.

**Classification:** Evidence gap, not a contradiction. Rule ratification is a future milestone.

**Decision (this session):** Recorded. No bytes changed.

---

## Entry D-006: Native `print_int` stdout uses the host C runtime's newline convention, diverging from the reference machine on Windows

**Observation:** `print_int` is specified as writing the decimal value followed by a newline. The reference machine (`compiler/omni-machine/src/interpreter.rs`, `print_int`) writes `"{value}\n"` through Rust's stdout, which does not translate line endings, so the byte sequence always ends in a single `0x0A`. The native backend (`compiler/omni-codegen/src/lib.rs`, `emit_builtin_call` for `print_int`) writes the same characters through the host C runtime's `putchar`. On Windows the MSVC CRT's stdout is a text-mode stream, so the `0x0A` is translated to `0x0D 0x0A` before it reaches the pipe; on Unix-like hosts the byte sequence is unchanged.

**Evidence:** Strengthened the `print_int` exact-output assertions in `compiler/omni-driver/tests/cli_smoke.rs` from substring matching to exact byte comparison. The exact comparison fails on Windows with `left: "42\r\n"`, `right: "42\n"`, while the interpreter-side exact comparison passes. This was previously masked because the assertions used `stdout.contains(expected)`, which is also vacuous for the value `0` because the driver's own `Exit code: 0` line contains `0`.

**Impact:** Native and reference-machine stdout differ by the host newline convention on Windows. The decimal digits and the count of line terminators agree, and exit codes agree, so the current conformance corpus (which compares exit codes) is unaffected. Any future check that compares native stdout byte-for-byte against reference-machine stdout will disagree on Windows.

**Classification:** Platform-convention divergence between two implementations of the same observable effect. Not a defect in the decimal conversion itself, which is exact for `0`, positive, negative, `i64::MAX`, and `i64::MIN`.

**Decision (this session):** Recorded. The tests now assert the exact output after normalizing the host newline convention (`"\r\n"` to `"\n"`), so the assertion continues to reject missing, extra, or mis-ordered output while not conflating platform line-ending policy with Omni's semantics. No normative artifact was changed. Whether Edition 1 must specify a single newline convention, and whether the native runtime should switch stdout to binary mode on Windows, is an open normative decision that this entry records rather than resolves.

---

## Resolution Policy

- No entry in this register may be "resolved" by editing spec bytes, manifest digests, registry lifecycle states, parser profiles, or production parser behavior without explicit approval through the governed process.
- Editorial corrections to comments or documentation that do not change normative behavior may be made autonomously if they preserve approved behavior and are recorded here.
- Any change affecting syntax, semantics, public interfaces, compatibility, safety invariants, or major architecture requires escalation to the user/project owner.
