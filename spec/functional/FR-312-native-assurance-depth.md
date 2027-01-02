---
id: FR-312
title: "Native operation of assurance depth and assessment"
type: FR
relationships:
  - type: traces_to
    target: ix://agent-ix/quoin/StR-004
  - type: implements
    target: ix://agent-ix/quoin/US-005
  - type: references
    target: ix://agent-ix/quoin/M70
  - type: depends_on
    target: ix://agent-ix/quoin/FR-311
  - type: depends_on
    target: ix://agent-ix/quoin/FR-096
  - type: references
    target: ix://agent-ix/ix-board/M31
  - type: references
    target: ix://agent-ix/ix-board/M68
---
# FR-312: Native operation of assurance depth and assessment

## Description

Quoin SHALL operate the [M70 assessment machine](../machines/assurance-depth/machine.md)
through one protected writer for each enrolled assessment authority.

## Behavior

- The embedding service SHALL bind a nonroot private store, model, program,
  original source readers, authority and clock independently of the requester.
  Native submit and reconciliation SHALL resolve authenticated original bytes
  and compare the expected plan version under the current owner fences.
- The service SHALL read a workflow observation only under its independently
  enrolled relation of plan, scope and required method to one invocation and
  definition, with the owner's read fence held through publication. The request
  or a Flow run key SHALL NOT supply that relation.
- The writer SHALL commit the original result, evidence cut, plan change and
  authorized publication together. Original readback SHALL preserve the exact
  input, decision and outbox through recovery. Current use SHALL requalify
  the applicable owner records through the downstream publication.
- The writer SHALL confirm
  the original Runtime permission disposition for the whole affected source
  family before publishing any local invalidation. Only a non-authoritative intent may precede this confirmation.
  Unavailable authority, expiry qualification or readback SHALL hold the
  affected operation. Recovery SHALL reuse its exact original request.
- Retirement SHALL retain the first candidate, frozen original obligations
  and independent duty and effect proofs. Pre-agreement withdrawal
  requires positive proof that no agreement was committed for the
  captured Proposed or Chosen revision and that later admission is fenced.
  Earlier revisions retain their own obligations.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-312-AC-1 | Authenticated admission selects a unique frozen subject including every batch member. Policy, risk, grants, independent agreement and decision authority are checked against the original scope. Missing risk and uncovered methods identify the exact local refusal. | Test |
| FR-312-AC-2 | Original-version ordinary and qualification evidence produces the pinned adverse, insufficient, eligible or unknown disposition. Only scoped eligible evidence counts. Stored evidence alone supports decisions. Workflow and duty observations confer no credit. A workflow observation is read only when exactly one service-enrolled relation matches its plan, scope, required method, invocation and definition. | Test |
| FR-312-AC-3 | The protected writer compares revisions and fences and retains exact original inputs, evidence, results and E283 bytes across restart. Duplicate, stale and conflicting requests cannot repeat effects. | Test |
| FR-312-AC-4 | Current use and M02 approval require the same complete ordered owner comparison, including every applicable latest qualification. A later adverse result vetoes fresh use without changing the historical decision. | Test |
| FR-312-AC-5 | Withdrawal fences admission and retains the first candidate through settlement. The matched route verifies pre-agreement absence or actual agreement and every original timed or untimed duty and independent effect. Unknown settlement stays pending. | Test |
| FR-312-AC-6 | Each effective invalidation follows the matching original Runtime group pend, including empty membership. Missing or conflicting authority, frame, audit, commit or fence cannot authorize the write. Recovery after lost acknowledgement retains the original bytes and identity. | Test |
| FR-312-AC-7 | Independent cases derived from the pinned machine exercise every row, guard disposition, state, effect and emission, plus admission, replay and terminal boundaries. | Test |

## Dependencies

- [FR-096](FR-096-versioned-rust-engine-boundary.md) supplies dispatch and diagnostics.
- [FR-311](FR-311-native-design-approval.md) supplies M02 originals and governing publication.
- [M70](../machines/assurance-depth/machine.md) defines the operating table and owner joins.
  Board owns M31 and M68. Runtime owns the permission comparison and its original receipt.
