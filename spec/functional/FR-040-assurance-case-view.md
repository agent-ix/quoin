---
id: FR-040
title: "Evidence inputs for derived assurance cases"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-153"
    type: "references"
---

# FR-040: Evidence inputs for derived assurance cases

## Description

Quoin supplies requirement ownership, exact evidence bindings, and auditor
verdicts to derived assurance-case consumers. The ownership of an obligation
comes from its criterion ID because Quire mints the obligation from its owning
artifact.

The test matrix and any derived assurance case use the auditor's findings and
retained evidence for the same obligation. The verdict and evidence identity
come from the store and audit result. Dossier constructs, renders, and exports
the derived case.

### Native composed-proof evidence

Quoin's composed-proof inspection consumes the paired planner request/result
retained under FR-030 and the wire contract in FSL
[FR-1061](ix://agent-ix/filament-spec-language/FR-1061)
and [FR-530](ix://agent-ix/filament-spec-language/FR-530), using RFC 8785
canonical request bytes as specified by FSL
[FR-259](ix://agent-ix/filament-spec-language/FR-259) and guarantee admission
rules in FSpec [FR-492](ix://agent-ix/filament-specification/FR-492).
Quoin requires the trusted producer verifier to admit the pair at intake, then
projects its retained fields to typed `ComposedProofEvidenceRecord` and
`ComposedProofViewRecord` values; a
structurally readable pair alone is never treated as admitted. It does not
rerun settlement or the theorem. The projection preserves the
producer's component subjects, implementation correspondence, premise links,
assumptions, fairness, extent, trust and certification facts, and the result's
distinct outcome states and failed-premise details. These facts do not flatten
into the FR-032 auditor verdict or by themselves support a claim.

Quoin exposes this projection through `quoin evidence composed-proofs`, in
human-readable and JSON form. The human output gives each emitted result
discharge its slot, resolved producer guarantee identity, subject, conclusion,
external assumptions, fairness, outcome, certification and extent, alongside the
unchanged pair. This is a producer-owned evidence inspection; it does not
replace Dossier's derived-case construction, rendering or export.

For freshness, the caller supplies the current complete planner request for
the same source claim. Quoin compares its canonical bytes with the retained
complete request bytes. A changed request marks the retained result stale or
invalidated; it never changes that result to refuted. If the current request is
unavailable, currentness remains unavailable; Quoin does not infer staleness
from absence. This pair-currentness classification is independent of the
FR-032 auditor verdict and existing suite freshness.

Quoin's explicit source claim ID is compared with the current Quire obligation
IDs. Exactly one match is reported as matched; zero and multiple matches stay
separate as unmatched and ambiguous. No match changes or supports an audit
verdict. Sibling compositions use the same path. Human and JSON inspection
outputs preserve the same pair, admission, currentness, join and discharge
facts.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-040-AC-7 | An obligation's owning requirement is derived from its id. | Test |
| FR-040-AC-21 | The Quoin evidence and matrix projection preserves the owning requirement, bound evidence, and auditor state needed by the derived case. | Test |
| FR-040-AC-22 | A paired planner result is projected as typed `ComposedProofViewRecord` evidence, preserving component subjects, implementation correspondence, premise links, assumptions, fairness, extent, trust, certification, distinct result states and failed-premise details without replacing the FR-032 verdict or supporting a claim by itself. | Test |
| FR-040-AC-23 | Freshness compares retained and current complete request values by FSL FR-259 canonical bytes; a changed request makes the retained result stale or invalidated, while an unavailable current request remains unavailable, and neither changes the original result to refuted. | Test |
| FR-040-AC-24 | `quoin evidence composed-proofs` compares each explicit source claim ID with the current Quire obligation IDs: exactly one is `matched`, zero is `unmatched`, and multiple is `ambiguous`; sibling compositions are each reported independently and none changes or supports an audit verdict. | Test |
| FR-040-AC-25 | The human and JSON composed-proof inspection outputs preserve the same retained pair, producer-admission state, currentness, obligation-join state and unreadable-record names; missing verifier configuration remains visible as admission unavailable. | Test |
| FR-040-AC-26 | A shared contract fixture and a real cross-repository reference result demonstrate the producer-admitted paired request/result path, guarantee links and visible trust and assumption facts. | Test |
| FR-040-AC-27 | For each actual producer-admitted result discharge with a `by.guarantee` reference, structured and human inspection resolves the result slot and guarantee array references and shows the producer guarantee identity/request, subject, conclusion, external assumptions, fairness, original outcome, certification and extent. A request proposal absent from the result is not presented as a discharge. Inspection does not independently judge the guarantee's semantic relation to a premise. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-040-CON-1 | Quoin SHALL NOT collect data for this view. It reads the store and the specification. | Design | Inspection |
| FR-040-CON-3 | Quoin SHALL NOT re-derive freshness or suspicion. The auditor supplies the verdict. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md), [FR-032](./FR-032-evidence-auditor.md), [FR-115](./FR-115-evidence-backed-test-matrix.md), FSL [FR-1061](ix://agent-ix/filament-spec-language/FR-1061), [FR-530](ix://agent-ix/filament-spec-language/FR-530), [FR-259](ix://agent-ix/filament-spec-language/FR-259), and FSpec [FR-492](ix://agent-ix/filament-specification/FR-492).
- **Downstream**: [Dossier FR-040](ix://agent-ix/dossier/FR-040) defines the derived case, [Dossier FR-234](ix://agent-ix/dossier/FR-234) defines GSN, and [Dossier FR-226](ix://agent-ix/dossier/FR-226) defines SACM.
