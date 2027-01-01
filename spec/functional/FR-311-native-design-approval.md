---
id: FR-311
title: "Native operation of specification and design approval"
type: FR
relationships:
  - type: traces_to
    target: ix://agent-ix/quoin/StR-004
  - type: implements
    target: ix://agent-ix/quoin/US-005
  - type: references
    target: ix://agent-ix/quoin/M02
  - type: depends_on
    target: ix://agent-ix/quoin/FR-021
  - type: depends_on
    target: ix://agent-ix/quoin/FR-096
---
# FR-311: Native operation of specification and design approval

## Description

Quoin SHALL operate [M02](../machines/design-approval.md) through one
native lifecycle authority per enrolled deployment. The accepted M02
artifact supplies the states, transitions, and guards.

## Behavior

- The operator SHALL configure a protected enrollment independently of the
  candidate and caller. Enrollment SHALL pin the approved model and common
  contract, command source, verifier and allowed signers, principal grants,
  exact enrolled program and specification scope, modules, and store.
  The operator SHALL serialize changes to the enrollment and its verifier
  and signer sources with Quoin using the stable sibling
  `<enrollment-file>.lock`. An enrolled store SHALL retain its protected
  initialization record together with its snapshot.
- The submit operation SHALL resolve an exact introducing commit and input
  path in the enrolled Git source. It SHALL verify that commit and bind its
  original command, principal, current grant, model, and subject before
  admitting input. The request SHALL carry only the original locator and
  expected lifecycle coordinate. The submit operation SHALL distinguish
  original input custody from a selected lifecycle decision.
- Managed workflow launches SHALL reserve an exact enrolled subject and
  workflow/run binding before accepting a managed action. Managed lifecycle
  actions SHALL resolve their original input and use the same authority as
  direct dispatch. The design-gate evaluator, human gate, and spec-review
  analysis SHALL preserve their standalone purposes.
- An unavailable owner source SHALL leave its guard unknown. Governing
  publication SHALL compare the qualified current owner evidence within
  the owning serialization boundary.
- Quoin SHALL expose the current governing revision separately from
  immutable original input and decision readbacks. Exact replay SHALL
  return the committed result with its original identities. Reused identities
  with changed immutable content SHALL refuse. Interrupted inputs SHALL
  retain custody under their original identity and subject.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-311-AC-1 | Given the approved deployment and two distinct authenticated Git inputs, native submit admits steward declaration and planner specification on the same immutable revision. A missing, stale, or mismatched model, grant, author record, signer, or target cannot authorize a move. | Test |
| FR-311-AC-2 | Normal native dispatch and managed specify, review, and design-gate actions use the same M02 authority. Missing managed bindings refuse. Standalone review and the design-gate evaluator and human decision continue independently. | Test |
| FR-311-AC-3 | A qualified same-cut owner comparison and revision compare protect governing publication. Missing source coverage or invalidated evidence leaves the applicable guard unknown. Proof of a current applicable adverse veto denies approval. | Test |
| FR-311-AC-4 | Exact original input, receipt, and output identities survive restart and replay. Caller-version drift does not erase pending custody or change the returned committed result. Conflicting reuse cannot publish. Historical approval and current governing readbacks are distinct. | Test |
| FR-311-AC-5 | Independent conformance cases from the pinned M02 states, typed transitions, and output bindings exercise all rows and cover refusal, unknown evidence, exact outputs, and aggregate invariants through the implemented lifecycle authority. | Test |

## Dependencies

- [M02](../machines/design-approval.md) supplies lifecycle semantics and the
  approved common operating contract.
- [StR-004](../stakeholder/StR-004-governed-workflows.md) and
  [US-005](../usecase/US-005-start-gated-spec-workflow.md) identify the
  spec authors and reviewers who need durable, governed review runs. ix-flow
  owns run progression and human gates. M02 owns governing-revision approval.
- [FR-021](./FR-021-launch-ix-flow-runs.md) supplies native ix-flow
  launch and run identity.
- [FR-096](./FR-096-versioned-rust-engine-boundary.md) supplies the native
  command boundary, response taxonomy, and diagnostics.
