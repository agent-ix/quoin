---
id: FR-303
title: "Report traces lost between two matrices"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-301"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-115"
    type: "depends_on"
---

# FR-303: Report traces lost between two matrices

## Description

When `quoin reconcile` is given an old and a new matrix, each as written by
`quoin matrix --json`, Quoin SHALL name each requirement whose code trace or test trace
exists in the old matrix and not in the new one. Each is a `lost` difference of
FR-301, and the verdict is that of FR-301.

## Inputs

`matrix` of the request has `old` and `new`, the two files.

## Behavior

- Quoin SHALL count a code trace for a requirement when a mark on production code names
  it or one of its criteria.
- Quoin SHALL report each requirement with a code trace in the old matrix and none in
  the new one as `lost`, with the requirement id as key and the field `code`.
- Quoin SHALL count a test trace for a criterion that has a test binder or a test case
  binder that is not ignored.
- Quoin SHALL report each criterion with a test trace in the old matrix and none in the
  new one as `lost`, also when the criterion or its requirement is gone, with the
  requirement id as key and the field `test <criterion id>`.
- Quoin SHALL state in the report the number of traced requirements and criteria of each
  matrix.
- Quoin SHALL refuse with exit 2 a file that is not a matrix in full, a requirement or
  criterion id given twice and an old matrix without a requirement or without a
  trace.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-303-AC-1 | A requirement that lost its code mark, a criterion that lost its tests, one whose only test is now ignored and a requirement missing from the new matrix are each named. | Test |
| FR-303-AC-2 | Matrices whose traces moved to other files and symbols exit 0, and an explanation of a retired requirement makes its loss pass. | Test |
| FR-303-AC-3 | A file with an unknown member, a repeated requirement id and an empty old matrix are refused. | Test |

## Dependencies

- **Upstream**: [FR-301](./FR-301-reconcile-source-and-target-data.md), [FR-115](./FR-115-evidence-backed-test-matrix.md).
