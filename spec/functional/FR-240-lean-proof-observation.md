---
id: FR-240
title: "Produce a revision-bound Lean proof observation"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/FR-094"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-205"
    type: "references"
---

# FR-240: Produce a revision-bound Lean proof observation

## Description

When a consumer CI job invokes `quoin observe lean-proofs`, Quoin SHALL
check the selected Lean theorems and emit one revision-bound observation.
The producer does not write to the evidence store. A trusted intake checks
the provenance and independently reconciles the selections with the Quire
trace graph and criterion inventory before treating any result as evidence.

## Inputs and outputs

- `--repo` names the Git checkout. `--selection` is the repo-relative path
  of a committed JSON file with a nonempty `selections` list. Each selection carries a repo-relative `.lean`
  path, the defining Lake module, a theorem's qualified Lean name and Quire
  symbol id, and the full Quire criterion identity (`source`, `document`, `id`).
- `--toolchain-dir` names the directory of one Lean 4.36.0 distribution,
  pinned to upstream revision `611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9`.
  The selected checkout has a committed root `lean-toolchain` and
  `lake-manifest.json`.
- The versioned `quoin.lean-proof-observation/v1` report carries the full
  revision, committed selection path, observed Lean version and compiler
  commit when available, and one observation per selection. An observation keeps the selection and a
  typed result with outcome `checked`, `rejected`, or `unavailable`.
  A completed axiom inspection retains its complete sorted axiom set.
  A rejected or unavailable result includes a reason.
- The report's pure validator rejects unknown versions, unexpected fields,
  inconsistent outcomes, unsafe source paths or mismatched symbol identities,
  and duplicate selections. It applies the same toolchain and axiom policy
  as the producer.

## Behavior

The producer SHALL verify that the checkout holds its reviewed revision and
build from a newly materialized copy of that revision. It SHALL read the
selection from the committed blob at that revision. It SHALL use the
committed Lake dependency manifest, reject dependency changes and artifacts
outside the isolated build and pinned installation, and disable access to
existing project, package, and shared artifact caches.

For each selected source path, the producer SHALL build its exact Lake
module and dependencies, then replay the module in a fresh kernel and
inspect the selected theorem in the full imported environment. The inspected
declaration must be a theorem defined by the selected module. The axiom
inspection SHALL walk all transitive dependencies, including imported
inductive constructors, and must complete before the theorem can be checked.
Only the pinned Lean distribution's declarations of `Classical.choice`,
`Quot.sound`, and `propext` are permitted. The inspection SHALL match their
defining modules, resolved artifacts, declaration kinds, types, and universe
parameters against the pinned installation.

If a module build, kernel replay or theorem check fails, the producer SHALL
emit a rejected outcome with a diagnostic reason. If a required tool or
check environment cannot be established, the producer SHALL emit an
unavailable outcome. It SHALL derive outcomes from process status and the
structured theorem inspection, without parsing human proof diagnostics.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-240-AC-1 | Given a clean pinned Lake workspace and a selected theorem whose proof passes replay and axiom inspection, the producer emits the full observed revision, committed selection path, toolchain, theorem and criterion identities and a checked result. | Test |
| FR-240-AC-2 | Given a theorem using direct or imported sorry or a custom axiom, including through an imported inductive type or sharing a permitted axiom's name, the producer emits a rejected result with the transitive axiom set. | Test |
| FR-240-AC-3 | Given an invalid proof, a non-theorem name, or a theorem owned by an unrelated module, the producer emits a rejected result with a reason. | Test |
| FR-240-AC-4 | Given a previous valid build artifact and a changed committed source with an invalid proof, the producer checks the changed revision and cannot emit checked for it. | Test |
| FR-240-AC-5 | Given an unavailable required tool or build environment, the producer emits unavailable with a reason. | Test |
| FR-240-AC-6 | Given an invalid observation version or shape, duplicate selection, inconsistent symbol identity, or an incoherent status/axiom combination, the pure validator refuses the report. | Test |
| FR-240-AC-7 | Given an edited or untracked reviewed input, an escaping project artifact or a missing or changed dependency lock, the producer cannot emit a checked result from those inputs. | Test |

## Dependencies

- **Upstream** [Quire's theorem tracing and proof evidence boundary](ix://agent-ix/quire-rs/FR-094) defines the theorem and criterion identities.
- **Related** [Quoin's Contract IR evidence view](./FR-205-formalization-as-evidence-kind.md) owns a different evidence input.
