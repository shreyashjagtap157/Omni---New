# Omni — Edition 1 Compiler and Toolchain

This repository contains the Rust implementation of the Omni Edition 1 programming language and toolchain. The implementation is governed by the normative specifications under `spec/`; implementation behavior must not be invented locally when a specification is silent or contradictory.

> **Repository status — snapshot 2026-12-15:** this remains an active Rust compiler/toolchain, not a complete production compiler or self-hosted language. Canonical `main` is `24b906b6ff9dfd05aa0b83213aaadef124d2f681`; hosted Omni CI run `48831787329` failed overall because macOS failed, while its Windows and Linux jobs passed. The H0 truthful-baseline correction is based on PR head `e18df27822c4b1ccad403244ee6e382dfef1c118`. The mandatory inventory is **14 Verified / 10 Partial / 1 Accepted / 1 Blocked / 26 Total**, computed from `ci/inventory.json` and generated into `IMPLEMENTATION_INVENTORY.md`. Every Verified record is bound to source, a named test, an exact command, an observed result, a real commit, and a real hosted run. Production Authenticode trust, the formal owner-attested qualification record, an exact merged-commit macOS run, and an executed RC cycle remain outstanding. See [Actions](https://github.com/shreyashjagtap157/Omni---New/actions) for exact run evidence and `DISCREPANCY_REGISTER.md` for the live blockers.

## Generational roadmap

- **Stage 1:** Rust-only minimal working core, from 0.0.0.1 to 1.0.0.0.
- **Stage 2:** Rust-only complete production platform, from 1.0.0.1 to 2.0.0.0.
- **Stage 3:** Omni-written, independently qualified self-hosting Omni, from 2.0.0.1 to 3.0.0.0.

These are roadmap targets, not claims that all stages have been completed.

**Project product version:** `major.minor.patch.revision` (`X.Y.Z.W`). It is separate from language edition, specification candidate, engineering milestone/foundation gate (`OMNI-IMP-*`), Rust crate version, ABI, runtime and artifact version. The master charter leaves the older `R.M.m.P` milestone scheme's relationship to product versioning for a dedicated ADR.

## Repository map

- `compiler/` — compiler implementation.
- `spec/` — normative specification and related material.
- `conformance/` — language conformance cases.
- `tests/` — tests.
- `ci/` — CI qualification helpers.
- `tools/` — repository and specification tooling.
- `docs/research/` — evidence-based architecture studies and research handoffs.
- `research/` — isolated executable research prototypes; not production compiler components.
- `Cargo.toml` and `Cargo.lock` — Rust workspace and dependency lock.
- `rust-toolchain.toml` — pinned toolchain contract.

The implementation plan identifies foundations for lexing/parsing, type/name work, ownership state and MIR definitions, while effects, HIR lowering, complete MIR verification and machine/code-generation/runtime components remain partial or incomplete. Consult the implementation plan and current source for the status of each feature.

## Build and qualification

The repository pins Rust 1.95.0 in `rust-toolchain.toml`.

Use the declared toolchain and run locked checks:

```bash
rustc --version
cargo --version
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

These commands express the core Rust qualification checks. Current evidence is commit- and run-scoped, not a blanket statement about every checkout: main run `48831787329` at `24b906b` failed overall in the macOS job while Windows and Linux passed; Rust run `49494706383` at `b19cb5d` passed its build and test job. A passing subset does not establish a complete pipeline, formal sign-off, complete-language qualification, or product release readiness.

Do not update `Cargo.lock` implicitly in CI. If dependency manifests have intentionally changed, update and review the lockfile in a deliberate commit, then rerun locked verification.

Fuzz jobs that require `-Z` options or sanitizers must use an explicitly supported nightly toolchain. Keep the stable compiler correctness gate separate from nightly-only fuzzing.

## Security and dependency hygiene

The prior `ruzstd` decompression-bomb issue [#46](https://github.com/shreyashjagtap157/Omni---New/issues/46) is closed. The unused direct `object` dependency and its compression feature path were removed; the current `Cargo.lock` contains neither `ruzstd` nor `flate2`. Cargo Audit run `42589337774` on commit `3902f6d` passed. Re-run the audit after every dependency change; a green audit is commit-scoped and does not replace broader supply-chain review.

Open dependency updates must be evaluated against the language/compiler compatibility contract; a newer backend crate should not be adopted without compatibility testing.

## Current research and validation priorities

1. Continue falsification of the memory-domain prototype: explicit source-place invalidation for move captures; cross-domain strong/weak references and cycles; promotion failure atomicity; partial initialization.
2. Continue CFG/NLL and reborrow testing across loops, reference parameters, drops, moves, return provenance, aggregate field reinitialization, and the verifier's trusted reference-provenance boundary where normative rules are explicit.
3. Continue target/runtime research for allocation provenance, alignment, a fully specified native ABI, and host/target conformance. Opaque-handle reference memory is not a physical pointer ABI.
4. Investigate the highest-priority incomplete compiler dependencies from actual source/spec/CI evidence, then implement only behavior with established Edition 1 semantics; fail closed where the specification is silent.
5. Recover and reconcile the original requirements interview and connect the independent Omni-Research workspace to executable research/implementation evidence when that workspace is accessible.
6. Maintain the research-to-prototype-to-specification-to-implementation-to-validation cycle. Keep proposals, prototypes, tests, proofs, qualification, and release claims distinct.
## Releases

Do not infer a public release from development version strings or changelog entries. A release claim requires a qualified tag and matching release evidence under the project's versioning and governance policy.

## License

See [LICENSE](LICENSE).
