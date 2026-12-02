# Omni (Edition 1) Documentation Audit — 2026-11-30

Scope: documentation-only audit performed through a connector-based repository scan on 2026-11-30. No compiler build, test run, or validator was executed by this audit. Observations come from the repository's own documentation, commit history, and CI records referenced by documentation, as observed on this date. A passing technical gate is not formal sign-off, complete-language qualification, or release readiness.

## Purpose

Rust implementation of the Omni Edition 1 programming language and toolchain, governed by the normative specifications under spec/; implementation behavior must not be invented locally where a specification is silent or contradictory. Repository layout: compiler/, spec/, conformance/, tests/, ci/, tools/, docs/research/, research/ (isolated executable prototypes, not production components), Cargo.toml/Cargo.lock, rust-toolchain.toml (Rust 1.95.0 pinned).

## Status recorded by README (as of 23 November 2026)

- Active, early-stage Rust compiler/toolchain; not a complete production compiler or self-hosted language.
- Exact main baseline 82c756801c8112a13493ff3231f571db4ea9c17c passed Windows, Linux, and macOS CI, both isolated memory-model suites, strict inventory-validator regression tests, Rust tests, strict Clippy, Cargo Audit, and both CodeQL analyses.
- Current 26-item implementation inventory: 23 Verified / 1 Partial / 1 Accepted / 1 Blocked. COMP-019 is Verified (omni-pkg/omni-build end-to-end); COMP-020 (Linux/macOS current-commit CI evidence) remains Partial. Production Authenticode trust and the owner-attested formal qualification record are outstanding.
- Commit 3902f6d additionally passed both isolated memory-research models (12/12 and 22/22), focused ownership verification (16/16), spec linkage/topology checks, and the Foundation 0.0.0.13 technical gate.
- Security: ruzstd decompression-bomb issue #46 closed; neither ruzstd nor flate2 in Cargo.lock; Cargo Audit run 42589337774 passed at 3902f6d. Re-run audit after every dependency change; a green audit is commit-scoped.
- Generational roadmap: Stage 1 Rust-only minimal core (0.0.0.1 to 1.0.0.0), Stage 2 Rust-only complete production platform (to 2.0.0.0), Stage 3 Omni-written independently qualified self-hosting Omni (to 3.0.0.0). Roadmap targets, not completion claims.
- Research priorities: memory-domain prototype falsification (source-place invalidation for move captures, cross-domain strong/weak references and cycles, promotion-failure atomicity, partial initialization); CFG/NLL and reborrow testing; allocation provenance/alignment/native ABI; recovering the original requirements interview; connecting the independent Omni-Research workspace.
- Version identity: product version X.Y.Z.W separate from edition, specification candidate, milestone/foundation gate (OMNI-IMP-*), crate, ABI, runtime, and artifact versions; older R.M.m.P scheme left to a dedicated ADR.

## Observed activity (commit history, 2026-11-23)

- eb62c2b docs: clarify staged syntax evolution and preserve original mandate
- f0f164a docs(ci): reconcile partial implementation evidence table
- 332aef7 test(ci): cover both partial inventory records
- Additional same-day commits: align strict inventory baseline with the macOS regression; consolidate owner requirements and project mandates; fix(codegen): emit valid object for typed indirect function-pointer calls.

## Documentation inventory (code search, path:docs, 36 matches; principal entries)

- Governance/authority: docs/project/README.md, docs/project/SOURCE_RECONCILIATION.md, docs/project/USER_REQUIREMENTS_BASELINE.md, docs/project/OWNER_WORKING_PREFERENCES_AND_REPOSITORY_EXPECTATIONS.md, docs/project/INSTALLER_AND_RELEASE_QUALIFICATION.md, docs/specification/authority-matrix.md, docs/foundation-gates.md, docs/requirements/README.md, docs/git-identity.md.
- ADRs: 0001 erratum-corrected lifecycle state, 0002 foundation gate qualification evidence, 0003 unratified Vibe syntax authority boundary.
- Architecture: crate-topology, generic_closer_contract, lifetime_lex_parse_contract.
- Handoffs and history: session-handoffs/2026-11-07 and 2026-11-09, Omni_Candidate2_Vibe_Handoff, Omni_Kilo_Master_Goal_Vibe_First, Omni_Vibe_Syntax_Handoff_and_Acceptance, Omni_Vibe_Surface_Syntax_Edition1_Candidate.1, Omni_Temporary_Complete_Specification_Compendium_2026-10-13 (historical), implementation/remote-main-gate-reconciliation-2026-11-21, research/memory-architecture-managed-vs-affine, grammar-reconciliation, implementation-baseline, toolchain-qualification, example/Omni_Complete_Specification_Generated.
- Per project rules, historical candidate syntax documents (including ADR 0003's boundary) remain unratified and must not be cited as Edition 1 semantics.

## Observations and recommended documentation actions

1. README status is current as of 2026-11-23 and consistent with the inventory evidence table; no stale top-level status found.
2. The Omni-Research workspace (separate, currently empty repository) remains unconnected; recovering the original requirements interview and linking evidence is an open documentation task in the README's priority list.
3. Multiple Vibe-syntax handoff documents coexist with the unratified-syntax ADR; a short index marking each as ratified, candidate, or historical would reduce mis-citation risk.
4. Keep Cargo.lock changes out of CI; only deliberate lockfile commits with re-run locked verification, per the README's dependency rule.
5. Do not infer releases from version strings or changelog entries; release claims require a qualified tag and matching release evidence.
