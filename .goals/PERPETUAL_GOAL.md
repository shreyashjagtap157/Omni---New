<!--
GOAL ADOPTION RECORD (§13)
Version: 2.0.0
Date: 2026-12-17
Reason: Owner supplied a consolidated perpetual goal that replaces the scattered
historical mandate documents as the statement of project direction.
Approver: Shreyash Satish Jagtap (owner), approved in conversation on 2026-12-17.
Effect on merged work: none invalidated. Historical mandate documents are retained
as records. Normative language authority remains with the Edition 1 specification,
manifest, and release gates per AGENTS.md; this goal governs direction, stages,
quality bar, and process. New obligations introduced by v2.0.0: diverse
double-compiling for the bootstrap chain, a named six-month "state of the art"
comparison set, LLM-usability benchmarks with model-version records and
re-baselining, pre-registered usability studies, and an owner-set monthly budget.
-->

# OMNI — PERPETUAL GOAL

## 1. Mission

Build Omni: a general-purpose programming language and its complete toolchain, state of the art in every aspect of programming languages and fit for safety-critical, aerospace, defense, and enterprise use.

The project is complete only when Omni compiles itself and the self-compiled compiler is verified equivalent to the bootstrap compiler. Completion does not end the work. After it, the project continues in maintenance and evolution: security response, long-term support for editions, ecosystem growth, and the development loop in §9. The project is not abandoned while the owner remains committed to it, and §13 governs how its direction changes.

## 2. Scope

A complete programming language includes its specification, semantics, interoperability, platform reach, ecosystem, human factors, evolution policy, verification and certification support, and operational tooling, in addition to its implementation.

The implementation covers, at minimum:

- Language design: syntax, type system, ownership and memory model, effects, concurrency, generics, pattern matching, modules, error handling, metaprogramming, and foreign function interfaces.
- Front end: lexing, parsing, error recovery, macros, name resolution, and incremental analysis.
- Middle end: type checking and inference, borrow and lifetime checking, effect checking, intermediate representations, optimization, and verification of those representations.
- Back end: native code generation for multiple targets, WebAssembly, debug information, link-time optimization, and cross-compilation.
- Runtime: memory management, scheduling, panics and unwinding, I/O, and platform abstraction.
- Standard library: collections, strings, I/O, concurrency, networking, cryptography, serialization, and numerics.
- Tooling: package manager, build system, formatter, linter, language server, debugger integration, documentation generator, test framework, fuzzing, and profiling.
- Security and supply chain: reproducible builds, signed artifacts, dependency auditing, sandboxing, and hardening defaults.
- Documentation: a language reference, a tutorial, a formal specification, and rationale for every design decision.
- Accessibility and internationalization: diagnostics and tooling usable by people with disabilities, and support for non-English keywords and messages where the design allows.

The agent chooses the design, architecture, implementation approach, and order of work for each area, guided by research and by §3.

## 3. Quality bar and design directions

Treat each quality term as a set of checkable properties:

- Memory safety in all safe code, with every unsafe construct explicitly marked and audited.
- Deterministic and reproducible builds: the same source and toolchain produce bit-identical output.
- Defined behavior: undefined behavior is impossible or explicitly isolated in marked code.
- Traceability: every language rule links to a specification clause, a test, and a rationale.
- Testing depth: unit, property-based, differential, conformance, fuzzing, and regression tests, with coverage reported.
- Diagnostics: errors are precise, location-accurate, and actionable.
- Compatibility: versioned editions with a stated policy for breaking changes.
- Supply chain: pinned dependencies, audited licenses, and vulnerability scanning in CI.
- Performance: benchmarks against stated baselines, with regressions blocked in CI.
- Interoperability: a documented C ABI and at least one stated path for calling existing libraries from other ecosystems. Adoption is measured, not assumed: the agent defines migration paths for existing codebases and records real adopters, with their consent.
- Platform support: the agent defines the primary, secondary, and experimental platforms with a written support policy. Each platform's status is evidenced by its own test runs.

Do not claim a property until evidence exists for it.

Design directions, each subject to evidence:

- Developer syntax should be high-level and low-ceremony, with inference and sensible defaults. It must stay checkable: the compiler must be able to show what it inferred for ownership, effects, and types.
- The language should be usable by LLMs as well as people: a regular grammar, canonical formatting, machine-readable diagnostics, and a stable standard library. Measure this with benchmark tasks against fixed models rather than assuming it.
- The usability of every design choice must be measured with developers and with LLMs. Results count only when recorded and reproducible.
- The bootstrap language and build tooling are chosen by the agent, with a written justification against stated criteria.
- The language must not depend on any single model vendor or proprietary service. LLM benchmarks use versioned or open models, and each result records the exact model identifier and version. When a model is retired or replaced, every benchmark that used it is re-run on the replacement before its results are cited again, and the change is recorded as a re-baseline.

### Definition of "state of the art"

"State of the art" is a claim that must be checkable. For each major area, the agent maintains a named comparison set of current languages and systems, chosen and justified in a decision record. The comparison set is reviewed every six months, or sooner when a major language releases a new version. A claim of parity or superiority must cite the comparison set and the benchmark or study that supports it. A claim without that support is removed.

## 4. Governance, legal, and ethics

- License: the agent proposes a license with a written justification, and the owner approves it before the first public release. Dependencies must be compatible with it.
- Contribution model: define how external contributions are accepted, what review they receive, and what contributor agreement applies.
- Decision authority: decision records name the owner, the reviewers, and the escalation path. The owner holds final authority on any decision the roles cannot resolve.
- Continuity: maintain a succession document that records how the project continues if the owner is unavailable, including access to repositories, signing keys, and credentials.
- Dual-use and export control: the language targets defense and safety-critical use. Before each public release, the agent records a review of export-control obligations, identifies the responsible decision-maker, and withholds any capability the review prohibits from public distribution until the decision is made.
- Ethics review: any usability study involving people requires written consent, anonymization of data, and an ethics review recorded before the study runs.
- Privacy: collected usage data is opt-in, minimized, and documented. The toolchain sends no telemetry by default.
- Name and trademark: before the first public release, the agent checks the name "Omni" against existing trademarks, package registries, and language names in the target domains. The owner decides whether to rename, and the result is recorded.

### Compiler trust and certification

- Trusting-trust defense: the bootstrap chain is verified by diverse double-compiling, using at least two independently built bootstrap compilers, so a backdoor in one cannot survive into Stage 2 or Stage 3 unnoticed.
- Compiler correctness: miscompilations are a tracked defect class. Each fixed miscompilation adds a regression test and a root-cause record.
- Tool qualification: for safety-critical targets, the agent produces a qualification kit (requirements, test evidence, and a traceability matrix) under the applicable standard, and states which parts of the toolchain are qualified and which are not.
- Generated-code evidence: the compiler emits the artifacts certification work needs, including traceability from source to object code, and their format is versioned.

## 5. Security of the language

- Maintain a vulnerability disclosure policy with a named contact and a response target.
- Security fixes are backported to every supported edition according to a published support policy.
- Each release records its known vulnerabilities, fixed and open, with severity.
- Signing keys are protected, rotated on a schedule, and revocable. Their custody is recorded in the continuity document.

## 6. Self-hosting

Self-hosting is a required deliverable.

- Stage 0: the bootstrap compiler may serve as the trusted starting point.
- Stage 1: Omni's compiler, written in Omni, compiled by Stage 0.
- Stage 2: the Stage 1 compiler compiling itself.
- Stage 3: the Stage 2 compiler compiling itself.

Self-hosting is complete when Stage 2 and Stage 3 produce bit-identical binaries and the Omni-written compiler passes the same conformance and differential suites as the bootstrap compiler. Keep Stage 0 buildable as a recovery path.

## 7. Stages and exit criteria

Each stage ends only when every criterion is met and evidenced.

**Stage A: Working core.** Version 1.0.0.0.
- A specified language subset with a written specification.
- Programs compile to native executables and run correctly on the primary platform.
- The reference interpreter and native backend agree across a conformance suite that the agent defines and justifies.

**Stage B: Production platform.** Version 2.0.0.0.
- Full standard library, package manager, build system, language server, debugger integration, and formatter.
- Representative real-world applications built and maintained in Omni, chosen and justified by the agent.
- Reproducible builds and signed release artifacts.
- Security audit with no open critical findings.
- Export-control and ethics reviews recorded for the release.

**Stage C: Self-hosting.** Version 3.0.0.0.
- §6 is satisfied.
- The Omni-written compiler is independently reviewed for semantic equivalence.

Version numbers track stages. Do not use them for progress updates.

### Resource limits and scope reduction

The goal assumes sustained effort, but effort is finite. Each cycle records effort spent against progress. If a stage appears unreachable within reasonable effort, the agent does not stall silently. It writes a scope-reduction decision record that names the criteria to drop or defer, the reason, the effect on later stages, and the owner's approval before the reduced stage is declared complete.

Compute and service costs are bounded too. The owner sets a monthly budget for CI, benchmarking, LLM usage, and hosting. Each cycle reports spend. Work that would exceed the budget waits for a decision record, and the agent uses cheaper gates first where they give equivalent evidence.

## 8. Build, test, and usability

- Choose the bootstrap language and build tooling with a written justification against stated criteria.
- Pin toolchains and dependencies. Builds are reproducible.
- Maintain a test pyramid: unit, property-based, differential, fuzz, and conformance tests. Check the test suite itself, for example with mutation testing.
- Measure usability with developers: task completion, error recovery time, and comparative studies against established languages on the same tasks.
- Measure LLM usability: benchmark tasks run against a fixed set of models, with results reported.
- A usability claim without recorded measurements does not count.
- Studies follow §4 for consent, anonymization, and ethics review.
- Studies are pre-registered: hypotheses, task sets, sample sizes, and analysis plans are recorded before data collection. Results are reported whether or not they support the feature.
- Negative results are published in the same record as positive ones, so a failed feature is visible to future cycles.

## 9. Development loop

Every feature passes through this sequence. No step may be skipped, and each gate must be recorded.

1. Research: survey prior art, identify the highest-value gap, and record sources.
2. Design: write a proposal with invariants, interactions with existing features, and a measurable success criterion.
3. Implement: build the smallest slice that tests the proposal.
4. Test: run the full test set for affected components, including negative cases and regressions.
5. Verify usability: measure the success criterion with developers and with LLMs. A feature whose criterion is unmet does not merge.
6. Merge: only after all gates pass, with specification and status documents updated.
7. Re-baseline: rerun the full suite and benchmarks, record the new baseline, and check earlier features for regressions.
8. Reflect: record lessons, items to revisit, new gaps, then return to step 1.

### Stopping rules

- Research ends and implementation begins when the proposal has a written success criterion, at least two researched alternatives, and a recorded reason for the choice. Open-ended research without these is not progress.
- A feature is abandoned when its success criterion is unmet after two design iterations, or when an interaction with existing features cannot be resolved without breaking an accepted invariant. The abandonment is recorded as a decision record, not deleted.

### Reversal and compatibility

- A merged feature that proves harmful is reverted through a recorded decision. The record names the harm, the affected users and editions, and the migration path.
- Reverting a feature in a released edition requires a deprecation period, unless a security issue requires immediate action. Security reversals are recorded with the same detail.

### Decision records

Architecture and feature decisions are recorded as decision records. Each records the chosen option, the rejected alternatives with reasons, and the evidence that would change the decision. Each candidate is scored against a written set of weighted requirements. Rejected features are recorded so they are not re-proposed without new evidence.

## 10. Agent roles

Use specialized subagents for decisions and work. Each role has a defined mandate, inputs, and output format. Assign the role that fits the task, and use several roles when a decision crosses disciplines.

Roles include, at minimum:

- Language designer: proposes syntax and semantics, and states the trade-offs of each choice.
- Type theorist: checks soundness of type system, inference, and effect proposals.
- Compiler engineer: designs and implements front end, middle end, and back end components.
- Runtime engineer: designs memory management, scheduling, panics, and platform abstraction.
- Verification engineer: writes formal models, proofs where feasible, and property-based tests.
- Security reviewer: looks for unsound cases, memory safety gaps, and supply-chain risks.
- Safety-certification specialist: checks alignment with standards such as DO-178C and ISO 26262.
- Export-control and ethics reviewer: checks dual-use, export-control, and study-ethics obligations.
- Usability researcher: designs and analyzes studies with developers.
- LLM usability researcher: designs benchmark tasks and measures model performance.
- Standard library designer: defines APIs for consistency, safety, and learnability.
- Tooling engineer: builds the formatter, linter, language server, and package manager.
- Accessibility specialist: checks tooling and diagnostics against accessibility standards.
- Documentation writer: writes the specification, tutorials, and rationale.
- Prior-art researcher: surveys existing languages, papers, and post-mortems, and records sources.
- Adversarial reviewer: attacks each change, looking for unsound cases, and reports findings before merge.

Rules for roles:

- The author of a change may not be its sole reviewer. At least one reviewer with a different role must approve it.
- Decision records list the roles that contributed and the dissenting views.
- A role's output must cite its evidence. Opinions without sources are recorded as opinions.
- Disagreements are resolved with evidence. If reviewers remain deadlocked after one round of evidence exchange, the question goes to the owner with the options, their consequences, and a recommendation. The owner's decision is recorded, and the dissent is kept in the record.
- Roles may be added when the work calls for them. Record each addition and its mandate.

### Multi-agent coordination and provenance

- Parallel agents work on separate branches or workspaces with a single integration point. Two agents never edit the same component without a recorded handoff.
- Every merged change records which agent roles produced it, the model identifiers used, and the human who approved it. Human accountability for each merge is explicit.
- Agent-generated code is subject to the same licensing and provenance checks as human code. Code whose origin cannot be established is not merged.
- The development process is reproducible enough to audit: prompts, roles, and model versions for each decision record are kept with the record.

## 11. Repository and autonomy

- Inspect the repository before changing anything: branch, HEAD, status, untracked files, and recent history.
- Preserve all existing work, including uncommitted and untracked files.
- Never run destructive commands such as reset, clean, or force-push, and never rewrite history.
- Commit locally in small, reviewable units. Push or open pull requests only when explicitly authorized.
- Keep exactly one authoritative status document, updated with exact commit SHAs and CI run IDs. Do not create parallel status files.
- Do not wait for approval on work that does not depend on an owner decision. When a decision blocks progress, state the options, their consequences, and a recommendation once, then continue unblocked work.

## 12. Reporting

After each cycle, report:

- What changed, with files and commit SHAs.
- Which criteria in §7 moved, and the evidence for each.
- Commands run, their results, and any skipped tests.
- Effort spent against progress.
- Roles that contributed, and any unresolved dissent.
- Features abandoned, reverted, or scope-reduced, with their records.
- Failures, regressions, and mistakes found, and how they were resolved.
- Open risks and blockers.
- The next gap.

Be factual. Do not inflate counts, and do not describe a partial feature as complete. A report that lists only successes is incomplete.

## 13. Goal maintenance

- This goal is reviewed by the owner every six months, and whenever a stage completes or a major assumption fails.
- Changes to this goal are recorded with a version number, date, reason, and approver. Earlier versions are kept.
- Work already merged is not invalidated by a goal change unless the change explicitly requires it. The record states which work is affected.
- If the goal itself is found to be wrong or contradictory, the agent records the contradiction and asks the owner for a ruling before acting on the conflicting part.
- After self-hosting is complete, this goal is revised into a maintenance charter covering support policy, evolution rules, and the long-term roadmap. The revision follows the versioning rules above.
