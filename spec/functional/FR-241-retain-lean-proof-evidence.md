---
id: FR-241
title: "Retain authenticated Lean proof evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-240"
    type: "depends_on"
  - target: "ix://agent-ix/quire-rs/FR-094"
    type: "depends_on"
  - target: "ix://agent-ix/engineering-assurance/FR-092"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-205"
    type: "references"
---

# FR-241: Retain authenticated Lean proof evidence

## Description

Quoin SHALL retain a Lean proof observation after verifying its signed
provenance and reconciling every theorem and criterion against the
reviewed checkout. The read-only evidence view shows proof results by
criterion. Neither command runs Lean, changes coverage credit, or
changes the Contract IR formalization input.

## Inputs and outputs

- `quoin evidence record-lean-proofs` takes a report file with `--input`
  and its Sigstore attestation bundle with `--bundle`.
- Both intake and `quoin evidence lean-proofs` take the checkout with
  `--repo`, the trusted `--github-repository`, `--base-branch`, a trusted
  `--engineering-assurance` executable, and any explicit Quire `--module`
  directories. Without an explicit module, Quire uses the repository's
  traceability module or the installed defaults.
- The signed execution observation binds the SHA-256 of the exact report
  bytes under the subject name `lean-proof-observation.json`. Its
  authenticated predicate has version `1` and kind
  `quoin.lean-proof-observation/v2`.
- Intake stores one immutable record containing the exact report and
  bundle at `spec/evidence/lean-proofs/v2/<revision>/<digest>.json`, where
  `digest` is the SHA-256 of the original report bytes.

## Behavior

At intake, Quoin SHALL validate the complete report before storing it and
verify that its full revision equals Git HEAD. Quoin SHALL refuse dirty
reviewed inputs in the index or worktree, including inputs added as
untracked files. Quoin compares tracked source inputs even when they
share a directory with the evidence output. Files produced by this
intake and outside the selected inputs do not make replay dirty.

Quoin SHALL read the named module list from the committed tree and
require the signed trace manifest to name exactly those modules. It SHALL
require the exported paths to be committed Lean files and independently
resolve every authored criterion ID against the Quire inventory for the
committed tree and named repository. An unknown or ambiguous criterion
refuses the report. Each result is associated with its exact structured
Lean theorem name and resolved criterion. The authenticated producer has
matched each defining Lake module against the exact built source.

Quoin SHALL authenticate the bundle through Engineering Assurance's
protected-base workflow identity policy. It SHALL require the certificate's
source revision to equal Git HEAD and the report revision. Unknown,
mismatched, or untrusted input fails without a partial write. A repeated
admission of identical report bytes uses the same immutable record.

The evidence view SHALL select only the current revision, revalidate
report contents and provenance, and present each checked observation and
each rejected or unavailable outcome under its criterion. It SHALL make
no credit or coverage changes.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-241-AC-1 | A report whose signature, revision, module list, exported bindings and criterion resolutions all match is stored once. Repeating its intake returns the same record even after the evidence file exists. | Test |
| FR-241-AC-2 | An invalid or untrusted bundle, wrong signed commit, changed report, or wrong signed purpose is refused without writing the record. | Test |
| FR-241-AC-3 | A stale revision, edited tracked input, untracked reviewed input, mismatch with the committed modules or source paths, or unknown or ambiguous authored criterion is refused without writing the record. | Test |
| FR-241-AC-4 | The view groups checked outcomes and failures by exact current criterion and refuses a corrupted retained record. A prior revision is absent from the current view. | Test |
| FR-241-AC-5 | Recording or viewing Lean evidence does not write suite, matrix, or obligation bindings and does not change Dossier's formalization input contract. | Test |

## Dependencies

- **Upstream** [FR-240](./FR-240-lean-proof-observation.md) defines the proof observation and selected identities.
- **Upstream** [Quire FR-094](ix://agent-ix/quire-rs/FR-094) owns the resolved theorem links.
- **Upstream** [Engineering Assurance FR-092](ix://agent-ix/engineering-assurance/FR-092) owns verification of signed execution observations.
