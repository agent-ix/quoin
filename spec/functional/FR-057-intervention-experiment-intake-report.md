---
id: FR-057
title: "Intervention-experiment intake and claim-centered reporting"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-015"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-044"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-056"
    type: "requires"
---

# FR-057: Intervention-experiment intake and claim-centered reporting

## Description

When a producer submits an intervention-experiment record, Quoin SHALL validate
the record and its governing definition before changing the evidence store.

When an intervention-experiment record is accepted, Quoin SHALL retain its exact
semantic content and raw-evidence links as one atomic store entry.

When a report includes intervention-experiment evidence, `dossier report` SHALL
render the record under claims, evidence, counterevidence, gaps, owner, and action.

## Inputs

- A record conforming to
  [FR-056](./FR-056-intervention-experiment-record.md)
- The retained files addressed by every raw-evidence path in the record
- The active authored plan that owns the record's definition version
- The existing evidence store defined by
  [FR-030](./FR-030-evidence-store.md) and
  [FR-044](./FR-044-plan-governed-measurements.md)

## Outputs

- One canonical intervention-experiment store entry, or an actionable refusal
- Human and canonical-JSON report views derived from the same report object

## Behavior

- If schema or cross-record integrity validation fails, then Quoin SHALL refuse the
  record with stable reason code `invalid_record` plus every failing JSON path and
  reason.
- If a raw-evidence path is unsafe or absent, then Quoin SHALL refuse the record with stable reason
  code `raw_evidence_mismatch`, identify the path, and write no record.
- If the governing plan is absent, then Quoin SHALL refuse the record by naming
  the requested definition and stable reason code `governing_plan_absent`.
- If the record's definition differs from the governing plan, then Quoin SHALL
  refuse the record with stable reason code `definition_mismatch` by naming the
  expected and observed definitions.
- When validation succeeds, Quoin SHALL commit the complete entry by one atomic
  same-directory no-replace publication that cannot overwrite an entry created by
  a concurrent writer.
- When identical canonical bytes already exist for a record id, Quoin SHALL treat
  the intake as idempotent.
- If different canonical bytes already exist for a record id, then Quoin SHALL
  refuse the collision with stable reason code `record_id_collision` without
  replacing the retained entry.
- While a record is failed, inconclusive, or `cause_not_established`, Quoin SHALL
  preserve it as queryable evidence.
- When rendering a causal claim, `dossier report` SHALL place measured effects and
  raw references under evidence.
- When rendering a causal claim, `dossier report` SHALL place uncontrolled or unknown
  interactions and confounders under counterevidence.
- When rendering a causal claim, `dossier report` SHALL place the record's declared
  gaps under gaps.
- `dossier report` SHALL NOT compute or display an overall trust, confidence, or
  quality score from intervention-experiment records.
- Human and canonical JSON output SHALL derive from the same deterministically
  ordered report object.
- If a version-2 record ([FR-056](./FR-056-intervention-experiment-record.md)) names a file
  that does not have the digest of its entry, then intake SHALL refuse it with
  `raw_evidence_mismatch`, identify the entry, and write no record.
- Each time Quoin builds a report, it SHALL compare every raw-evidence file that a record
  names with the digest of its entry, with the algorithm of that digest, and SHALL NOT
  store the digest it computes. The report SHALL carry the record's conclusion as a claim
  only when every file has its digest.
- In every other case the entry SHALL have no claim, and a gap for each file that names the
  record and the file, gives the reason in plain words, and says what the user can do. The
  reasons are those of the operational report ([FR-060](./FR-060-operational-evidence-intake-report.md)):
  the file has another digest (the gap also states both digests), the file is absent, is no
  file, cannot be read or leaves the evidence store (the digest of the file is `none`), or
  the record holds no digest, which is every version-1 record. These gaps SHALL NOT remove
  measured effects, counterevidence or declared gaps, and SHALL NOT refuse the report.
- A version-1 record stays readable and is not rewritten. The user gets the claim back by
  producing the record again from its source files, so that the producer writes a version-2
  record with their digests, under another record id or after removing the old record from
  `spec/evidence/interventions`.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-057-AC-1 | Valid intake writes one complete canonical record by one atomic same-directory no-replace publication; a concurrent destination cannot be overwritten. | Test |
| FR-057-AC-2 | Invalid schema or cross-record integrity input writes nothing and returns `invalid_record` with every failing JSON path and reason. | Test |
| FR-057-AC-3 | An absent governing plan returns `governing_plan_absent`; a mismatch returns `definition_mismatch`; both write nothing and name the requested, expected, and observed definitions that apply. | Test |
| FR-057-AC-4 | Repeating an identical record id and canonical payload is byte-idempotent. | Test |
| FR-057-AC-5 | Reusing a record id for different semantic bytes returns `record_id_collision` without replacing the retained entry. | Test |
| FR-057-AC-6 | Completed, failed, inconclusive, and `cause_not_established` records remain independently queryable with their raw-evidence references. | Test |
| FR-057-AC-7 | The report renders conclusion statements as claims and measured effects plus raw references as evidence. | Test |
| FR-057-AC-8 | Uncontrolled or unknown interactions and confounders render as counterevidence; declared gaps render separately beside owner and actions. | Test |
| FR-057-AC-9 | Neither human nor JSON output contains an aggregate trust, confidence, or quality score derived from experiment records. | Test |
| FR-057-AC-10 | Re-rendering an unchanged store is byte-identical, and human and JSON views expose the same claims, evidence, counterevidence, gaps, owners, and actions. | Test |
| FR-057-AC-11 | Unsafe or missing raw evidence returns `raw_evidence_mismatch`, identifies each mismatch, and writes no record. | Test |
| FR-057-AC-12 | A version-2 record whose files have their digests carries its conclusion as a claim. After its raw-evidence file is deleted, and after it is changed, the report carries no claim, and a gap names the record and the file, with both digests for the changed file and `none` for the deleted one. A version-1 record carries no claim, and a gap says that it holds no digest. The measured effects and the other gaps stay. | Test |
| FR-057-AC-13 | Intake refuses a version-2 record of which a file has another digest than its entry with `raw_evidence_mismatch`, and writes nothing. | Test |

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-057-CON-1 | Quoin SHALL NOT execute an experiment or producer while recording or reporting evidence. | Architecture | Static |
| FR-057-CON-2 | Quoin SHALL NOT infer causality from an effect, confidence label, missing confounder, or empty gap list. | Integrity | Test |
| FR-057-CON-3 | Existing measurement collections and pre-experiment evidence SHALL remain readable without migration. | Compatibility | Test |

## Dependencies

- [FR-056](./FR-056-intervention-experiment-record.md) defines the accepted JSON
  shape.
- [FR-030](./FR-030-evidence-store.md) defines evidence-store integrity and
  no-producer-execution boundaries.
- [FR-044](./FR-044-plan-governed-measurements.md) defines plan resolution,
  producer provenance, and deterministic reporting.
