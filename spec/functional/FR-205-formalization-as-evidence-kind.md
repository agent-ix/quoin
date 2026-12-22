---
id: FR-205
title: "Keep formalization independent of matrix coverage"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-204"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-153"
    type: "references"
  - target: "ix://agent-ix/filament-contract-ir/FR-071"
    type: "references"
---

# FR-205: Keep formalization independent of matrix coverage

## Description

The Quoin matrix SHALL compute obligation coverage from the declared
verification method and retained evidence. The presence of a Contract IR
FR-071 formalization record gives no coverage credit to a Test, Analysis, or
Inspection obligation. Analysis credit follows the FR-153 qualification outcome.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-205-AC-5 | Given a corpus and obligations with or without formalization evidence, every obligation has identical coverage credit in `quoin matrix`; formalization evidence alone grants no credit to Test, Analysis, or Inspection obligations. | Test |

## Dependencies

- [FR-204](./FR-204-formalization-coverage-state.md) defines formalization state.
- [FR-153](./FR-153-analysis-result-counting-by-disposition.md) defines the qualification route for an Analysis obligation.
- [Dossier FR-205](ix://agent-ix/dossier/FR-205) validates, joins, and presents FR-071 records in an assurance case.
