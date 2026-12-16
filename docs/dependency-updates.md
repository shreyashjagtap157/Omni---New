# Dependency update policy

Classification: Operational supply-chain policy

Last verified: 2026-12-16

## Pinned toolchain

The repository pins Rust **1.95.0** in `rust-toolchain.toml`. Dependency updates
must not raise that pin without a separate owner-level decision. A dependency
whose published `rust-version` is greater than 1.95.0 cannot pass the
repository's Rust 1.95.0 CI jobs.

## MSRV compatibility evidence

The crates.io versions API was queried for each crate on 2026-12-16 using
`https://crates.io/api/v1/crates/<crate>/versions`. The comparison below uses
the published `rust_version` field. Stable releases are the update candidates;
pre-releases are listed separately because Dependabot does not target Cargo
pre-releases by default. Older publications without a `rust_version` field are
reported as **undeclared**, not as proof of Rust 1.95.0 compatibility.

| Crate | Newest stable | Newest explicit MSRV <= 1.95.0 | First explicit MSRV > 1.95.0 | Dependabot ignore |
| --- | --- | --- | --- | --- |
| `cranelift-codegen` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-frontend` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-module` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-object` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `0.135.11`, `>=0.136.0` |
| `cranelift-entity` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-control` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-codegen-shared` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-bforest` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-isle` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-srcgen` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `cranelift-assembler-x64` | 0.138.1 | 0.135.11 | 0.136.0 (rustc 1.96.0) | `>=0.136.0` |
| `wasmtime-internal-core` | 51.0.1 | 48.0.11 | 49.0.0 (rustc 1.96.0) | `>=49.0.0` |

The exact stable-publication classification is:

- For every listed cranelift crate, explicit Rust 1.95.0-compatible stable
  publications end at 0.135.11. The common publication range is 0.112.0
  through 0.135.11, except `cranelift-assembler-x64`, which starts at 0.117.0,
  and `cranelift-srcgen`, which starts at 0.119.0. Earlier stable publications
  for most of these crates do not declare an MSRV.
- The explicit incompatible cranelift publications are 0.136.0 through 0.136.7
  (rustc 1.96.0), 0.137.0 through 0.137.4 (rustc 1.97.0), and 0.138.0 through
  0.138.1 (rustc 1.97.0).
- `wasmtime-internal-core` explicitly declares Rust 1.95.0-compatible stable
  publications from 42.0.0 through 48.0.11. Its incompatible publications are
  49.0.0 through 49.0.7 (rustc 1.96.0), 50.0.0 through 50.0.4 (rustc 1.97.0),
  and 51.0.0 through 51.0.1 (rustc 1.97.0). Version 0.0.0 has no declared MSRV.
- The 0.139.0-rc.1 cranelift pre-releases and 52.0.0-rc.1
  `wasmtime-internal-core` pre-release declare rustc 1.98.0. They are outside
  Dependabot's default stable-update set.

## Dependabot configuration

`.github/dependabot.yml` applies the table's ranges to the root Cargo
workspace. The ranges are deliberately bounded by the Rust 1.95.0 pin. When
the pin moves, query crates.io again, recompute each boundary, update the
configuration, and run the locked qualification checks before removing or
changing an ignore.

`cranelift-object` 0.135.11 has an additional exact-version ignore. It is
MSRV-compatible, but Dependabot PR #54 showed that the upgrade is not source
compatible with the current compiler implementation: the build fails on the
new `cranelift_module::module::Module` trait boundary. That release must be
handled by a dedicated migration, not by an automatic dependency-only PR.

## Pull-request disposition

| PR | Disposition | Evidence |
| --- | --- | --- |
| [#52](https://github.com/shreyashjagtap157/Omni---New/pull/52), `syn` 3.0.6 to 3.0.10 | Candidate merge after current-main merge and green CI | PR diff changes only `Cargo.lock`; `syn` 3.0.10 declares rustc 1.71. Upstream releases add parser fixes, `Punctuated::retain`, and an internal rescan optimization, with no removed public API. |
| [#53](https://github.com/shreyashjagtap157/Omni---New/pull/53), `cranelift-codegen` 0.138.1 | Close | Run 49559587521 reports that the 0.138.1 graph requires rustc 1.97.0. |
| [#54](https://github.com/shreyashjagtap157/Omni---New/pull/54), `cranelift-object` 0.135.11 | Close as an automatic update | The selected versions are MSRV-compatible, but run 49559610619 reports 39 source/API errors. This is not an MSRV failure. |
| [#55](https://github.com/shreyashjagtap157/Omni---New/pull/55), `cranelift-module` 0.138.1 | Close | The 0.138.1 graph requires rustc 1.97.0, above the pinned 1.95.0 toolchain. |
| [#57](https://github.com/shreyashjagtap157/Omni---New/pull/57), `cranelift-frontend` 0.138.1 | Close | The 0.138.1 graph requires rustc 1.97.0, above the pinned 1.95.0 toolchain. |

## Proposed real upgrade

**PROPOSED:** migrate the direct Cranelift dependencies together to the
0.135.11 release family. It is the newest explicitly MSRV-compatible family
under the current toolchain, and PR #54 demonstrates that source-level API
migration is required. This proposal is not an automatic Dependabot update and
is not merge-ready without manifest and lockfile updates, source adaptation,
and full locked qualification. Do not update only one direct Cranelift crate
and assume the family is aligned.

## Evidence classification

- **VERIFIED:** crates.io `rust_version` classifications, PR diffs, PR check
  conclusions, the Rust 1.95.0 toolchain pin, and the failure causes cited
  above were directly observed.
- **PROPOSED:** the aligned Cranelift 0.135.11 source migration.
- No dependency lockfile or compiler source is changed by this policy update.
