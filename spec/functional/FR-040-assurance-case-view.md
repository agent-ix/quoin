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

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-040-AC-7 | An obligation's owning requirement is derived from its id. | Test |
| FR-040-AC-21 | The Quoin evidence and matrix projection preserves the owning requirement, bound evidence, and auditor state needed by the derived case. Dossier consumes those inputs in its derived GSN and SACM exports. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-040-CON-1 | Quoin SHALL NOT collect data for this view. It reads the store and the specification. | Design | Inspection |
| FR-040-CON-3 | Quoin SHALL NOT re-derive freshness or suspicion. The auditor supplies the verdict. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md), [FR-032](./FR-032-evidence-auditor.md), and [FR-115](./FR-115-evidence-backed-test-matrix.md).
- **Downstream**: [Dossier FR-040](ix://agent-ix/dossier/FR-040) defines the derived case, [Dossier FR-234](ix://agent-ix/dossier/FR-234) defines GSN, and [Dossier FR-226](ix://agent-ix/dossier/FR-226) defines SACM.
