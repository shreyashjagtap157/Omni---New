# Omni Discrepancy Register

**Repository:** C:\Users\siddh\Downloads\ABC\Omni---New  
**Branch:** fix/macho-hidden-data-linkage (integration: main @ 24b906b)  
**HEAD:** fee2a4a (branch) / 24b906b (main)  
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

## Entry D-002: Foundation gate status field vs. ADR-0002 (proposed, not accepted)

**Contradiction:** `spec/release/foundation-gate.json` declares `OMNI-IMP-0.0.0.13` as `"status": "qualified"` with empty `blocked_reasons`. However, `docs/adr/0002-foundation-gate-qualification-evidence.md` is `Status: proposed (not accepted)` and explicitly states formal qualification remains unresolved, and `docs/foundation-gates.md` states "formal sign-off unresolved" and that the `qualified` field must not be treated as independent sign-off.

**Provenance:**

| Artifact | Location | Statement | Status |
|---|---|---|---|
| spec/release/foundation-gate.json | `"gate": "OMNI-IMP-0.0.0.13", "status": "qualified"` | Qualified | Declared in JSON |
| docs/adr/0002 | Status: proposed (not accepted); "Define what OMNI-IMP-0.0.0.13 means and what evidence is required before it can be called formally qualified." | Proposed | Not accepted |
| docs/foundation-gates.md | "0.0.0.13 gate closure (technical checks passed; formal sign-off unresolved)"; "master mandate §68 explicitly says not to infer qualification from that field alone" | Pre-sign-off | Documented |

**Risk:** Calling the foundation gate "formally qualified" based solely on the JSON status field overstates the evidence. Technical CI checks passed on specific commits, but formal sign-off is unresolved.

**Classification:** Clarificatory / documentation alignment issue. The JSON status field is a consistency declaration, not independent formal qualification.

**Required authority:** ADR-0002 must be accepted (or an alternative chosen) by the project owner/maintainer to define formal qualification scope, evidence threshold, and sign-off authority.

**Decision (this session):** Recorded only. No bytes changed.

---

## Entry D-003: rust-toolchain.toml targets omit Windows despite "Windows first" mandate

**Observation:** `rust-toolchain.toml` declares `targets = ["x86_64-unknown-linux-gnu", "riscv64gc-unknown-none-elf"]`. The host is Windows (x86_64-pc-windows-msvc) and the master goal mandates Windows as the first fully supported platform. No Windows target is declared in the toolchain, and no CI workflow targets Windows (`.github/workflows/` only runs on `ubuntu-latest`).

**Risk:** Windows support cannot be claimed or qualified without a declared Windows target and Windows CI. This is a platform-gap, not a contradiction within the specification.

**Classification:** Platform gap / roadmap item. Windows toolchain target and CI must be added to qualify Windows support.

**Required authority:** Implementation decision within delegated authority (adding a target and CI), but must be coordinated with the Windows installer/distribution work.

**Resolution (2026-12-14, verified):** RESOLVED. `rust-toolchain.toml` now declares `targets = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "riscv64gc-unknown-none-elf"]`; `.github/workflows/ci.yml` runs `validate-windows` on `windows-latest` and `validate-macos` on `macos-latest` (with macOS gated as experimental compatibility, Windows as required platform per the gate-readiness job). COMP-005 (toolchain target), COMP-006 (Windows CI pipeline) and COMP-022 (Windows installer qualification) are marked Verified in IMPLEMENTATION_INVENTORY.md.

---

## Entry D-004: IMPLEMENTATION_INVENTORY.md contains known overclaims (from prior session)

**Overclaims identified and to be corrected:**

| # | Overclaim in inventory | Corrected finding |
|---|---|---|
| 1 | "20 crates" test count (TST-001) | Workspace had 25 members (18 compiler + 7 tooling) at the time of the finding; live count is 30 members as of 2026-12-14 |
| 2 | Single `Verified` source-to-executable based on "interpreter exit code 30 and native object emission only" | Tests DO link and run native executables via `cc`/`cl.exe` and verify exit codes (driver main.rs lines 2340-2358, 2526-2540, 2558-2572, etc.), but the public `--native` CLI flag emits an object file without linking. Link/run verified at test level, not through a user-facing CLI command. |
| 3 | Normative EBNF (GOV-001) marked `Verified` | EBNF contains the unresolved VIBE-GRAM contradiction (D-001). Not cleanly Verified until governed resolution. |
| 4 | Foundation gate marked "qualified" (GOV-003) | ADR-0002 is proposed, not accepted; formal sign-off unresolved (D-002). |

**Classification:** Inventory correction. No product bytes changed.

**Decision (this session):** Correct IMPLEMENTATION_INVENTORY.md entries to reflect these findings.

**Resolution (2026-12-14, verified):** Items 1 and 2 addressed. Inventory corrected and reconciled: COMP-021 downgraded Verified→Partial (no RC-cycle evidence exists); totals now 22 Verified / 2 Partial (COMP-020, COMP-021) / 1 Accepted / 1 Blocked. Strict inventory validator (`ci/tests/test_validate_inventory_strict.py`) updated to the corrected counts; 7/7 tests pass locally. COMP-020 remains Partial pending green macOS CI at a current commit. Items 3 and 4 remain OPEN, tracked as D-001 (EBNF comment rebind — requires explicit approval; would rebind `spec_tree_sha256`) and D-002 (ADR-0002 acceptance — owner decision). No normative bytes were changed.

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

## Entry D-007: A freshly linked native executable is unsafe to execute in place, producing wrong exit codes on Windows and `ETXTBSY` on Linux

**Observation:** On Windows x86_64 with Rust 1.95.0, the native conformance programs for `read_file_len` / `read_file_byte` intermittently returned exit code `0` instead of their computed value (`110` for `"hello\n"` plus `'h'`, `66` for `"A"` plus `'A'`), and only when several native links ran concurrently. `cargo test -p omni-driver --locked --test edition1_basic` failed 1 of 4 full-parallel iterations; each of the three `read_file` tests passed when run alone, and `origin/main` passed the same tests. The CI workflow does not see it because it pins `--test-threads=1`.

**Isolation of the cause:** The emitted object files were correct in every failing case: each object carried the expected `__omni_path_*` symbol and the expected fixture path, and the driver reported success. The linked executable was byte-identical before and after the failure (same size, same SHA-256), yet returned `0` when executed immediately after the link and the correct value when executed later. Copying the linked file to a new path and executing that copy always produced the correct value. A trivial `fn main() -> i64 { return 7; }` program did not reproduce it across 96 concurrent links.

**Root cause:** The linker writes its output image directly to the output path, and the caller's next step is to execute that exact file. Two platform behaviours make that unsafe:

- On Windows x86_64, the MSVC linker writes its output image directly to the output path, and a freshly written image can still be mapped from data that is not yet committed. Executing the linker's output immediately after the linker reports success can therefore run a stale image. This is a link and launch ordering effect in the local Windows toolchain (`cc` → `cl.exe` → `link.exe`), not an Omni codegen or driver defect.
- On Linux, `execve` returns `ETXTBSY` ("Text file busy", errno 26) when the executable inode has an open write descriptor. This was observed in GitHub Actions runs `49569961934` and `49723821759`, including a failure at `conformance/edition1_basic.rs:136` after the linker-output mitigation. In run `49723821759`, the executed file was already the distinct committed copy, so the linker's descriptor on its own output could not directly deny that execution. The failure therefore establishes that the committed inode still had a write-open descriptor at the failing instant, but the historical run did not capture the owning process or descriptor number. The exact holder was **not isolated**; no more specific mechanism is claimed.

**Impact:** `cargo test --workspace --locked`, the qualification command documented in `AGENTS.md`, runs tests in parallel and can therefore fail intermittently on Windows for reasons unrelated to the code under test. The same applies on Linux to any runner that links and launches native images. The qualification evidence for such a run must not be read as a product defect without this check.

**Linux resolution (2026-12-16):** Every native link site still goes through `compiler/omni-driver/src/native_exec.rs::link_executable`, which waits until the linked image stops changing, writes the bytes to a fresh committed copy, copies the executable permissions, and **returns the path of that copy**. The linker's own output file is never executed. Every native launch now goes through the same `run_executable` helper. On Linux only, an `ETXTBSY` launch failure is retried for at most 20 attempts with delays of 10, 20, 40, 80, and 160 milliseconds followed by 250 milliseconds per remaining attempt, for a maximum accumulated wait of 3.81 seconds. Each retry is logged and reports any matching `/proc/<pid>/fd` holders visible to the process. A Linux-only regression holds the executable with a write descriptor, proves that the first launch is rejected, releases the descriptor, and asserts that the next launch succeeds after more than one attempt. GitHub Actions Rust run `49736872859` and the Linux job of Omni CI run `49736872777` passed with parallel tests on head `fb9edc5e5d4c038a44e7364d8b9cf18a02315976`.

**Windows status:** The committed-copy change prevents execution of the linker's own output, but it did not fully eliminate the separate Windows stale-image symptom. On head `fb9edc5e5d4c038a44e7364d8b9cf18a02315976`, one of three local full-parallel `cli_smoke` runs still returned native `read_file_len` exit code `0` instead of `6`. The Windows portion of D-007 therefore remains open. Assertion strength is unchanged throughout: failed links and launches remain hard errors, no test was skipped or weakened, and CI parallelism was not disabled. No normative artifact was changed, and no compiler output was altered.

---

## Resolution Policy

- No entry in this register may be "resolved" by editing spec bytes, manifest digests, registry lifecycle states, parser profiles, or production parser behavior without explicit approval through the governed process.
- Editorial corrections to comments or documentation that do not change normative behavior may be made autonomously if they preserve approved behavior and are recorded here.
- Any change affecting syntax, semantics, public interfaces, compatibility, safety invariants, or major architecture requires escalation to the user/project owner.
