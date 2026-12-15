# ADR-0004: Owner-authorized workflow overrides (worktrees, branches, merge on evidence)

Status: accepted (explicit owner instruction; supersedes conflicting repository workflow text).

Date: 2026-12-14.

Provenance: the owner's standing goal `docs/OMNI_PERPETUAL_EVOLUTION_GOAL.md`,
section "2. Owner overrides (explicit authorization from the repository owner)".
This ADR records those overrides so repository documents stop contradicting them.
It changes workflow only. It does not amend the Edition 1 normative
specification, manifest digests, grammar, registry, or release gates.

## Decision

O1. **Worktrees and branches are authorized.** Work may proceed from the current
implementation in the existing repository using `git worktree` (placed outside
the primary checkout) with dedicated branches per work unit. The primary
checkout stays clean and on the integration branch.

O2. **Start-from-scratch is authorized where justified.** A subsystem (or the
whole implementation) may be rebuilt in a parallel worktree/branch when
research shows rebuilding is better than evolving. The incumbent is replaced
only when the replacement shows differential parity on the conformance corpus
**and** measured superiority (per the goal's section 9); otherwise the
replacement is kept as a labelled alternative implementation branch.

O3. **Merge and promote on evidence.** After a unit passes every applicable gate
and the usefulness test, it may be merged into the integration line. Promotion
ladder: work branch → validated → `main` (latest validated) → `stable/<version>`
(frozen, qualified releases). A new stable implementation branch may instead be
promoted to `main` when it supersedes the incumbent.

O4. **Pushing is authorized only as a normal, non-force push of already-validated
work**, followed by inspection of the remote CI result for that exact commit.
Remote red CI is a defect to fix forward immediately (new commits, or a revert
commit), never to hide.

O5. **Parallel specialists are authorized** across separate worktrees with
disjoint file ownership. One integrator reviews every diff, re-runs verification
independently, and is the only one who merges. A completion report from a
specialist is not evidence.

O6. **These overrides are recorded here** and contradicting text in repository
documents (AGENTS.md, `Omni_Handoff.md`, the 2026-11-20 mandate) is updated to
defer to this ADR. The mandate itself is retained as history and is not
rewritten.

Still forbidden, always: force-push, history rewrite, hard reset, destructive
clean, discarding user work, silent stashing, fabricated evidence, fabricated
signatures/attestations, handling private keys, purchases, legal/licensing
commitments, and publishing releases/tags/packages without explicit owner
authorization.

## Consequences

- `AGENTS.md` section 7 and the 2026-11-20 mandate's "main-only" lines are no
  longer operative; they are superseded by this decision (agents must still
  preserve history and never force-push).
- Pull requests against `main` are an acceptable integration mechanism (they
  are normal, non-force pushes of a branch) and provide a pre-merge CI signal;
  pushes to `main` remain valid for already-validated work.
- The Edition 1 specification authority model is unchanged. Normative artifacts
  are not edited under this ADR.
- Stability of `main` is maintained by merging only after local validation and
  by fixing red CI forward immediately.
