---
id: FR-228
title: "Select retained evidence for derived assurance cases"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-115"
    type: "requires"
---

# FR-228: Select retained evidence for derived assurance cases

## Description

Quoin SHALL expose the retained run selected for each evidence binding in the
matrix. The selection SHALL identify the exact suite and retained run that
supplies a result for that binding. When the suite lacks a qualifying run
for the binding, the association omits the run and preserves the obligation's
evidence state.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-228-AC-8 | Given a healthy retained run and an open obligation whose bound suite has no retained run for that binding, the matrix identifies the healthy run and preserves the open obligation without a substitute run reference. | Test |

## Dependencies

- **Upstream**: [FR-032](./FR-032-evidence-auditor.md) defines evidence state. [FR-115](./FR-115-evidence-backed-test-matrix.md) defines the typed matrix projection.
- **Downstream**: [Dossier FR-228](ix://agent-ix/dossier/FR-228) defines how the SACM export presents and identifies the selected retained runs.
