# Omni — Local Continuation Handoff

**Checkpoint:** 2026-12-14  
**Repository:** https://github.com/shreyashjagtap157/Omni---New  
**Branch policy:** branches and worktrees authorized per owner overrides O1–O5 (docs/adr/0004-owner-authorized-workflow-overrides.md); history is never rewritten. (Supersedes this document's former main-only wording; this handoff is refreshed 2026-12-14 — recheck live CI and inventory before acting.)  
**Remote HEAD when prepared:** \`24b906b6ff9dfd05aa0b83213aaadef124d2f681\` (origin/main)  
**Expected local path:** \`C:\Users\siddh\Downloads\ABC\Omni---New\`  
**Pinned Rust:** 1.95.0; workspace has 30 members (verified via cargo metadata).

> This document supersedes older status notes in this file. macOS CI for PR #49 is the open gate; do not treat any macOS result as a pass until a green hosted-runner run is observed on the exact commit under review.

## Mission

Complete and qualify Omni Edition 1 as a coherent, integrated language/compiler/runtime/standard-library/tooling system, following the repository's normative specifications and the owner's previously recorded requirements. Research while implementing: inspect the actual specification and dependency path, identify what is required, implement a complete vertical slice, test it, integrate it, and update evidence. Do not stop at plans or placeholder crates.

Roadmap remains Rust-first production implementation, followed by an independently qualified Omni-written self-hosting compiler/toolchain. These are targets, not completion claims.

## Synchronize local repository first

Use PowerShell. Inspect before updating; preserve local work. Never reset or clean away uncommitted files.

\`\`\`powershell
$ErrorActionPreference = 'Stop'
$Repo = 'C:\Users\siddh\Downloads\ABC\Omni---New'
Set-Location $Repo

git status --short --branch
git remote -v
git branch --show-current
git log -1 --oneline --decorate

if ((git status --porcelain).Count -ne 0) {
    throw 'Working tree is dirty. Inspect and preserve local changes before syncing.'
}

git fetch origin --prune
if ((git branch --show-current) -ne 'main') {
    git switch main
}
git pull --ff-only origin main

git status --short --branch
git rev-parse HEAD
git rev-parse origin/main
git log -20 --oneline --decorate --graph
git diff --stat origin/main...HEAD
\`\`\`

The remote may have advanced since the handoff; fetched \`origin/main\` is authoritative. If the fast-forward fails due to divergence, stop and inspect. Do not reset, rebase, force-push or create another branch.

## Build-output cleanup requirement

Before compiling/testing a new implementation locally:
1. Inspect \`.cargo/config.toml\`, \`.cargo/config\`, workspace settings and \`CARGO_TARGET_DIR\` to identify the real target directory.
2. Remove stale Cargo test/build output first with \`cargo clean\`; verify the configured target directory was removed.
3. Inspect any root \`build/\` or other project output directory. Delete it only when confirmed to be generated output. Never delete source or user data just because a directory is named \`build\`.
4. Rebuild from current sources; do not reuse stale test binaries or object files as evidence.
5. Keep temporary objects, test sources, executables and logs under the OS temp directory and delete them. Do not add large generated files to the repo. Clean output again after a completed local milestone when practical.
6. Never use \`git clean -xfd\` as a shortcut.

## Work already committed on remote main

The linear history through \`24b906b\` (origin/main) includes:
- Memory-model regression correction for moved source places and alias retries.
- Fixed-denominator, fail-closed inventory validator; exact IDs, 4-digit ADR support, detail-table/count consistency; regression tests integrated with CI.
- Inventory corrected to 26 mandatory items; now 22 Verified / 2 Partial (COMP-020, COMP-021) / 1 Accepted (ADR-0002) / 1 Blocked (INST-002). COMP-021 downgraded Verified→Partial: no RC cycle evidence (no tags/releases/artifacts/report). COMP-017 is a duplicate of COMP-011; COMP-018 is unregistered.
- Eleven Edition 1 conformance cases registered as an \`omni-driver\` Cargo test target; full workspace test suite green on Windows/Linux.
- Typed function-pointer work: exact FnPtr signature derivation in MIR verification, typed indirect-call argument/result checking, pointer-sized native ABI/storage, Cranelift indirect-call emission and module-managed function-address relocation.
- New native regression inspects a real object and exported entry symbol; \`object 0.36.7\` is a dev dependency with platform object readers enabled.
- PIC Mach-O on macOS (is_pic gated to `target_arch = "aarch64"` after x86_64 CI evidence); embedded data objects reverted to `Linkage::Local` after `Export` failed on x86_64 macOS (run 49243398602) — see "Exact current CI state".

Key commits through \`24b906b\`: \`0cc9658\`, \`73737ab\`, \`82c7568\`, \`d45f96f\`, \`c5a146c\`, \`9c302c3\`, \`cafcfcc\`, \`8476001\`, \`1289f13\`, \`1681faf\`, \`0c931d7\`, \`1bd6b4c\`, \`275a183\`, \`a941654\`, \`78d7a5c\`, \`d324a85\`, plus in-flight work on branch \`fix/macho-hidden-data-linkage\` (PR #49): \`89e413a\`, \`e4baf3f\`, \`7ec8958\`, \`fee2a4a\`, \`6f41f56\`. Inspect the full history and patches; this list is only an index.

## Exact current CI state

PR #49 (branch `fix/macho-hidden-data-linkage`) history of the macOS embedded-data investigation:

- `89e413a` (on main, via PR #49): embedded data objects `Linkage::Hidden` → `Export` + unconditional \`is_pic = true\`. Windows + Linux green; **macOS FAIL** (run 49243398602) — \`test_input_i64_reads_little_endian_word_from_source_bytes\` and all native tests reading `__omni_source_bytes` read zero/garbage.
- Root-cause finding: macOS CI runners are **x86_64 Intel** (GitHub public runners), not arm64. My arm64 GOT binding hypothesis (\`ARM64_RELOC_GOT_LOAD_*\` + fully-external symbol) does not apply to x64 PIC, which uses \`GOTPCREL\`.
- `7ec8958`: gated \`is_pic\` to \`all(target_os = "macos", target_arch = "aarch64")\`. Windows + Linux green; **macOS FAIL** again (run 49253990881) — so PIC was not the x64 failure mechanism.
- `fee2a4a`: reverted embedded data objects to \`Linkage::Local\` and kept PIC gated to arm64 only — restores the exact pre-\`24b906b\` codegen path for x64 macOS in which these tests were green. CI run 49286902217 pending at time of writing.
- `6f41f56`: docs-only — discrepancy register reconciled (D-003 resolved, D-004 recorded).
- Cannot reproduce locally: no Apple hardware / ld64 on this Windows host; macOS hosted-runner CI is the only arbiter.

Other PR #49 state: Windows Validate **pass**, Linux Validate **pass** (run 49286902217), strict Clippy / CodeQL / Cargo Audit **pass**, `cargo fmt --check` clean, local `cargo test --workspace --locked` green (Windows), strict inventory validator 7/7.

Discrepancy register status (see DISCREPANCY_REGISTER.md): D-003 (Windows toolchain/CI) **resolved** 2026-12-14; D-004 (inventory overclaims) **resolved** 2026-12-14; D-001 (VIBE-GRAM EBNF comment contradicts ADR-0003 — requires explicit approval, rebinds \`spec_tree_sha256\`) **open, blocked on owner approval**; D-002 (ADR-0002 proposed, not accepted) **open, owner decision**; D-005 (567 rules all Candidate) **open, evidence gap**.

Memory-model suites passed (12/12 and 26/26); strict inventory tests passed (7/7).

## Inventory and documentation caveats

Current \`IMPLEMENTATION_INVENTORY.md\` states:

| Status | Count | Records |
|---|---:|---|
| Verified | 22 | COMP-001-016, COMP-019, COMP-022-024, INST-003, PLAT-001 |
| Partial | 2 | COMP-020, COMP-021 |
| Accepted | 1 | ADR-0002 |
| Blocked | 1 | INST-002 |
| **Mandatory total** | **26** | |

Re-audit these claims before treating them as final:
- **COMP-019:** Verified - `omni-pkg` (manifest parser, init/check/build/run subcommands, omni-build discovery/delegation, dep name resolution/validation; 15 passing tests) and `omni-build` (native object emission via `omni-driver --native`, C linker invocation, optional execution; 5 passing end-to-end tests) both pass end-to-end emit-link-run-verify exit code. Strict inventory validator passes with no placeholder markers.
- **COMP-011:** native indirect-call end-to-end (emit/link/run/execute returning 42) passes on Windows/Linux; macOS pending the PIC data-symbol GOT fix (PR #49).
- **COMP-020:** Partial pending current-commit macOS hosted-runner CI evidence; PR #49 macOS Validate is the blocker (no Apple silicon available to this host to reproduce locally).
- **COMP-021:** now Partial (corrected from Verified). `rc-stabilize.ps1` exists but no RC cycle has been executed: no git tags, no releases, no rc artifacts, no stabilization report. Closure: run `rc-stabilize.ps1` on a clean tree, retain artifacts + report under `tools/omni-installer/rc-artifacts/`, evidence-link exact commit/toolchain.
- **COMP-022:** distinguish automated installer checks from clean non-admin install/upgrade/repair/uninstall evidence on an independent Windows environment.
- **INST-002:** blocked until a genuine trusted production Authenticode identity/signing service is owner-provisioned and real release artifacts pass publisher/chain/trust verification. Do not create self-signed substitutes or handle private keys.
- **ADR-0002:** Alternative C is accepted, but formal owner-attested qualification remains outstanding. Never fabricate or reuse a qualification record across commits.
- COMP-017 is a duplicate of COMP-011; COMP-018 is not registered. Both remain excluded from the 26-item denominator unless the authoritative registry formally changes.

README status paragraph refreshed 2026-12-14 to the corrected 22/2/1/1 inventory counts. Keep historical snapshots clearly labelled; refresh stale docs only from verified current evidence.

## Local execution sequence

1. Synchronize local \`main\` as above; inspect local status, exact HEAD, remote alignment, recent commit history and every changed path since the local baseline.
2. Read the complete affected source and the authoritative spec material before semantic changes:
   - \`spec/grammar/omni-edition1.ebnf\`;
   - \`spec/registry/rules.json\`, \`spec/registry/rule-texts.json\`;
   - edition manifest, schemas, ADRs, conformance cases and architecture constraints;
   - inventory, discrepancy register, implementation plans and current CI workflows.
   Normative Edition 1 grammar is authoritative. Do not invent behavior from unratified candidates or fill specification gaps with local semantics.
3. Enumerate the tracked repository and audit complete affected dependency paths across compiler, runtime, stdlib, tooling, tests, manifests, lockfile, workflows and docs.
4. Run \`cargo clean\` before fresh local compilation/testing (after inspecting the target directory); do not reuse stale output.
5. Fix formatting. Then run targeted verifier/codegen tests, especially the failing FnPtr test.
6. Resolve zero-byte emission at root cause and prove object format/symbol/relocation/link/execution.
7. Run full gates:
   - \`cargo fmt --all -- --check\`
   - \`cargo check --workspace --locked\`
   - \`cargo build --workspace --locked\`
   - \`cargo clippy --workspace --all-targets --locked -- -D warnings\`
   - \`cargo test --workspace --locked\`
   - locked metadata/dependency and specification/architecture validators;
   - external C API consumer tests;
   - isolated memory-model tests;
   - strict inventory validator tests.
8. Commit coherent tested milestones to \`main\`, push normally (never force), then inspect GitHub Actions logs/artifacts for Windows, Linux and macOS plus Rust, Clippy, CodeQL and Security Audit.
9. Correct inventory, README, completion report and architecture docs using measured evidence. Report verified facts, decisions, implementation, validation, blockers and open questions separately.
10. Continue implementation and research as one integrated system; do not create a large collection of local reports or generated artifacts.

## Non-negotiable operating rules

- Branches/worktrees authorized per owner overrides O1–O5 (docs/adr/0004-owner-authorized-workflow-overrides.md); preserve commit history; never force-push.
- No Sprites. Use GitHub Actions for hosted OS builds/tests.
- No yolo/no blind deletion; preserve user changes and local data.
- No speculative language semantics; adhere to normative Edition 1 and its registered requirements.
- Rust-first complete implementation, then qualified self-hosting.
- Do not declare success without actual tests/builds/link/run/CI evidence.
- Keep temporary outputs minimal and remove stale target/build outputs before local testing.

**Next milestone:** synchronize the user's local repository to the then-current \`origin/main\`, record its state, clean stale build output, fix formatting and the zero-byte native object failure, then get the complete multi-OS workflow green before moving to the next specification-backed language subsystem.

**Resolution of the "next milestone" blocker (2026-12-14):** get PR #49 merged with a green macOS Validate on the exact merge commit, then close H0 (truthful baseline: inventory/register/handoff all reconciled to live CI evidence). After that, select the next H1 work item by dependency order. If macOS Validate on `fee2a4a`/`6f41f56` remains red, escalate to the owner: the host has no Apple hardware, and the options are (a) keep iterating via hosted CI, (b) treat macOS as a known limitation for H0 with COMP-020 remaining Partial, or (c) owner provides Apple-silicon/macOS access to debug ld64 binding directly.

**Open owner decisions:**
- D-001: approve rewording the VIBE-GRAM comment in `spec/grammar/omni-edition1.ebnf` (cannot be done unilaterally; rebinds `spec_tree_sha256` in the manifest and foundation gate).
- D-002: accept or reject ADR-0002 (foundation-gate qualification definition).
- COMP-020 completion criteria (macOS qualification evidence) and H0 exit-criteria sign-off.
