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
check the Lean theorems linked by native attributes in the selected modules and emit one revision-bound observation.
The producer does not write to the evidence store. A trusted intake checks
the provenance and independently resolves the signed bindings against the
Quire criterion inventory before treating any result as evidence.

## Inputs and outputs

- `--repo` names the Git checkout. `--modules` is the repo-relative path
  of a committed JSON file with a nonempty, unique list of Lake names in
  `modules`. Module order in the file does not affect the proof report.
- `--toolchain-dir` names the directory of one Lean 4.36.0 distribution,
  pinned to upstream revision `611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9`.
  The selected checkout has a committed root `lean-toolchain` and
  `lake-manifest.json` that pins the supported `ix-trace-lean` dependency.
- The versioned `quoin.lean-proof-observation/v2` report carries the
  committed module list path, the complete native trace manifest, and
  one result per exported binding in the order of the manifest's modules
  and their bindings. The manifest carries the full revision, observed
  Lean toolchain, and every selected module, including modules with zero
  bindings. A result has outcome `checked`, `rejected`, or `unavailable`.
  A completed axiom inspection retains its complete sorted axiom set.
  A rejected or unavailable result includes a reason.
- The report's pure validator rejects unknown versions, unexpected fields,
  invalid native manifests, a missing or extra result, inconsistent outcomes,
  and a report with no bindings. It applies the same toolchain and axiom
  policy as the producer.

## Behavior

The producer SHALL verify that the checkout holds its reviewed revision and
build from a newly materialized copy of that revision. It SHALL read the
module list from the committed blob at that revision. It SHALL use the
committed Lake dependency manifest, reject dependency changes and artifacts
outside the isolated build and pinned installation, and disable access to
existing project, package, and shared artifact caches.

The producer SHALL read the native bindings using the reviewed
`ix-trace-lean` library from the same compiled artifacts used for replay and
proof inspection. It SHALL require the export to name the reviewed
revision, the observed compiler, and exactly the selected modules. It SHALL
verify that exported source paths belong to the committed source tree and
name the exact Lake modules. If the build or export cannot establish a
complete inventory with at least one binding, the producer SHALL fail
with a diagnostic and emit no admissible observation.

For each module with exported bindings, the producer SHALL replay the
freshly built module in a new kernel and inspect each exported theorem
using its structured Lean name in the full imported environment. The
inspected declaration must be a theorem defined by the selected module. The axiom
inspection SHALL walk all transitive dependencies, including imported
inductive constructors, and must complete before the theorem can be checked.
Only the pinned Lean distribution's declarations of `Classical.choice`,
`Quot.sound`, and `propext` are permitted. The inspection SHALL match their
defining modules, resolved artifacts, declaration kinds, types, and universe
parameters against the pinned installation.

Once the complete inventory is established, if a kernel replay or theorem
check fails, the producer SHALL emit a rejected outcome with a diagnostic
reason. If axiom inspection cannot complete, the producer SHALL emit an
unavailable outcome. It SHALL derive outcomes from process status and the
structured theorem inspection.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-240-AC-1 | Given a clean pinned Lake workspace with a native binding on a theorem whose proof passes replay and axiom inspection, the producer emits the revision, committed module list path, complete export and a checked result for that binding. | Test |
| FR-240-AC-2 | Given a theorem using direct or imported sorry or a custom axiom, including through an imported inductive type or sharing a permitted axiom's name, the producer emits a rejected result with the transitive axiom set. | Test |
| FR-240-AC-3 | Given an invalid proof that prevents the module from exporting, the producer fails without an admissible observation. Given an exported name that replay cannot identify as a theorem of the exact module, the producer rejects the check. | Test |
| FR-240-AC-4 | Given a previous valid build artifact and a changed committed source with an invalid proof, the producer checks the changed revision and cannot emit checked for it. | Test |
| FR-240-AC-5 | Given an unavailable tool, failed or incomplete module export, or a complete export with no bindings, the producer fails with a reason and emits no admissible observation. An unavailable inspection after a successful export yields an unavailable result. | Test |
| FR-240-AC-6 | Given an invalid observation version or shape, duplicate binding, missing or extra result, or an incoherent status/axiom combination, the pure validator refuses the report. | Test |
| FR-240-AC-7 | Given an edited or untracked reviewed input, an escaping project artifact, a shadowed tracing library, or a missing, changed, or unsupported dependency lock, the producer cannot emit a checked result from those inputs. | Test |

## Dependencies

- **Upstream** [Quire's theorem tracing and proof evidence boundary](ix://agent-ix/quire-rs/FR-094) defines the theorem and criterion identities.
- **Related** [Quoin's Contract IR evidence view](./FR-205-formalization-as-evidence-kind.md) owns a different evidence input.
