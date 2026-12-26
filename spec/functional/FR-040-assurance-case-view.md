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

The case consumes the paired planner request/result retained under FR-030 and
the wire contract in FSL [FR-1061](ix://agent-ix/filament-spec-language/FR-1061)
and [FR-530](ix://agent-ix/filament-spec-language/FR-530), using RFC 8785
canonical request bytes as specified by FSL
[FR-259](ix://agent-ix/filament-spec-language/FR-259) and guarantee admission
rules in FSpec [FR-492](ix://agent-ix/filament-specification/FR-492).
Quoin requires the trusted producer verifier to admit the pair at intake, then
projects its retained fields to typed `NativeCompositionEvidence`; a
structurally readable pair alone is never treated as admitted. It does not
rerun settlement or the theorem. The projection preserves the
producer's component subjects, implementation correspondence, premise links,
assumptions, fairness, extent, trust and certification facts, and the result's
distinct outcome states and failed-premise details. These facts do not flatten
into the FR-032 auditor verdict or by themselves support a claim.

For freshness, the caller supplies the current complete planner request for
the same source claim. Quoin compares its canonical bytes with the retained
complete request bytes. A changed request marks the retained result stale or
invalidated; it never changes that result to refuted. If the current request is
unavailable, currentness remains unavailable; Quoin does not infer staleness
from absence. This pair-currentness classification is independent of the
FR-032 auditor verdict and existing suite freshness.

Quoin's explicit source claim ID is mapped to exactly one `Obligation.id`.
Exactly one matching obligation attaches the evidence to that solution. Zero
or multiple matches remain in the top-level unmatched native evidence
collection with their source identity, original result and reason. Sibling
compositions use the same path. Markdown and JSON render the same case so
matched and unmatched evidence and their distinct result/currentness states
remain visible in both.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-040-AC-7 | An obligation's owning requirement is derived from its id. | Test |
| FR-040-AC-21 | The Quoin evidence and matrix projection preserves the owning requirement, bound evidence, and auditor state needed by the derived case. | Test |
| FR-040-AC-22 | A paired planner result is projected as typed native composition evidence, preserving component subjects, implementation correspondence, premise links, assumptions, fairness, extent, trust, certification, distinct result states and failed-premise details without replacing the FR-032 verdict or supporting a claim by itself. | Test |
| FR-040-AC-23 | Freshness compares retained and current complete request values by FSL FR-259 canonical bytes; a changed request makes the retained result stale or invalidated, while an unavailable current request remains unavailable, and neither changes the original result to refuted. | Test |
| FR-040-AC-24 | Quoin's explicit source claim ID maps to exactly one `Obligation.id` to attach; zero or multiple matches remain visible with their reason in the case's unmatched native evidence collection, including for sibling compositions. | Test |
| FR-040-AC-25 | Markdown and JSON render the same case and preserve matched and unmatched evidence plus distinct original result and currentness states. | Test |
| FR-040-AC-26 | A shared contract fixture and a real cross-repository reference result demonstrate the producer-admitted paired request/result path, guarantee links and visible trust and assumption facts. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-040-CON-1 | Quoin SHALL NOT collect data for this view. It reads the store and the specification. | Design | Inspection |
| FR-040-CON-3 | Quoin SHALL NOT re-derive freshness or suspicion. The auditor supplies the verdict. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md), [FR-032](./FR-032-evidence-auditor.md), [FR-115](./FR-115-evidence-backed-test-matrix.md), FSL [FR-1061](ix://agent-ix/filament-spec-language/FR-1061), [FR-530](ix://agent-ix/filament-spec-language/FR-530), [FR-259](ix://agent-ix/filament-spec-language/FR-259), and FSpec [FR-492](ix://agent-ix/filament-specification/FR-492).
- **Downstream**: [Dossier FR-040](ix://agent-ix/dossier/FR-040) defines the derived case, [Dossier FR-234](ix://agent-ix/dossier/FR-234) defines GSN, and [Dossier FR-226](ix://agent-ix/dossier/FR-226) defines SACM.
