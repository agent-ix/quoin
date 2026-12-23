---
id: FR-060
title: "Operational evidence intake, clocked discharge, and projection"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-044"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-059"
    type: "requires"
---

# FR-060: Operational evidence intake, clocked discharge, and projection

## Description

When a producer submits operational evidence, Quoin SHALL validate the record and
its governing definition before changing the evidence store.

When operational evidence is accepted, Quoin SHALL retain the standing capability
or exercise as one atomic store entry without converting one shape into the other.

When an obligation declares `operational_with_clock`, Quoin SHALL discharge it only
from a scope-matched exercise whose retained clock state demonstrates completion
within the declared deadline.

Quoin SHALL project claims, evidence, counterevidence, gaps, owner, and action
for use by the [Dossier operational-evidence report](ix://agent-ix/dossier/FR-060).

## Inputs

- A record conforming to
  [FR-059](./FR-059-operational-evidence-records.md)
- The retained files addressed by every raw-evidence path in the record
- The active authored plan that owns the record's definition version
- The obligation kind, subject, scope, accepted exercise modes, and exact
  `operational_with_clock` start/deadline condition being evaluated
- The evidence store defined by [FR-030](./FR-030-evidence-store.md) and
  [FR-044](./FR-044-plan-governed-measurements.md)

## Outputs

- One canonical standing-capability or exercise entry, or an actionable refusal
- An explicit discharge, non-discharge, or gap for a clocked obligation
- A deterministically ordered typed report projection for consumers

## Behavior

- If schema, cross-record, or temporal integrity validation fails, then Quoin SHALL
  refuse the record with stable reason code `invalid_record` plus every failing
  JSON path and reason.
- If a raw-evidence path is unsafe or absent, then Quoin SHALL refuse the record with stable reason
  code `raw_evidence_mismatch`, identify the path, and write no record.
- If the governing plan is absent, then Quoin SHALL refuse the record by naming the
  requested definition and stable reason code `governing_plan_absent`.
- If the record's definition differs from the governing plan, then Quoin SHALL
  refuse the record with stable reason code `definition_mismatch` by naming the
  expected and observed definitions.
- When validation succeeds, Quoin SHALL publish the complete entry by one atomic
  same-directory no-replace operation.
- When identical canonical bytes already exist for a record id, Quoin SHALL treat
  the intake as idempotent.
- If different canonical bytes already exist for a record id, then Quoin SHALL
  refuse the collision with stable reason code `record_id_collision` without
  replacing the retained entry.
- Quoin SHALL serialize validation and publication across the entire operational
  store so standalone and pair containers cannot concurrently retain one logical
  record id twice. If an intake lock remains after a process death, Quoin SHALL
  fail closed with `intake_busy`; an operator may remove that lock only after
  confirming no writer is active.
- When an exercise outcome is not `succeeded`, Quoin SHALL preserve the exercise as
  queryable evidence.
- When Quoin reads an exercise with clock status `missed` or `open`,
  Quoin SHALL preserve it as queryable evidence.
- Quoin SHALL derive clock status from the retained timestamps and `observed_at` and
  refuse any producer-supplied status that disagrees with that derivation.
- Quoin SHALL discharge a clocked obligation only when control kind, subject, scope,
  and exercise mode match the obligation, its clock start and deadline identify the
  obligation's exact clock condition, the exercise outcome is `succeeded`, and its
  clock completion timestamp falls within that condition. Quoin SHALL derive this
  result without trusting the producer's status label.
- Each time Quoin builds a report, it SHALL compare every raw-evidence file that a record
  names with the record's `source.digest` ([FR-252](./FR-252-operational-evidence-v2.md)).
  It SHALL compute the digest of the file's bytes with the algorithm that the record names,
  and SHALL NOT store it.
- Quoin SHALL make an affirmative claim from a record only when every raw-evidence file
  that the record names has that digest. In every other case the entry SHALL carry no claim
  and no evidence line that states the control's availability or its completed exercise.
- If the record would make a claim with confirmed raw evidence, a gap SHALL say that no claim
  is made about the control. A record that makes no claim in any case, such as one with the
  status `unknown` or `unavailable`, SHALL NOT get this gap.
- For each file without that digest, a gap SHALL name the record, the file and the digest in
  the record, or `none` if the record holds none. It SHALL give the reason in plain words,
  and SHALL say in a few words what the user can do. A file that the record names twice
  counts as one file. The reasons are:
  - The file has another digest. If it is the only file of the record, the gap SHALL also
    state the digest of the file.
  - The file is absent, the path is no file, the file cannot be read, or its path or link
    leaves the evidence store. Evidence that is kept elsewhere is absent. The gap SHALL
    state `none` as the digest of the file, and SHALL NOT contain the path of the repository
    on the host.
  - The record holds no digest, so the evidence cannot be compared. This is every
    version-1 record, and a version-2 record without `source`.
  - The record names several files, and one digest cannot cover files that differ. Each file
    without the digest gets its own gap, which SHALL give this reason, so that it does not
    read as if the file were damaged.
- No gap SHALL advise the user to record the digest of a file that is already kept, or to
  write a new record for such a file. That would turn a changed file into confirmed evidence.
  If the record holds no digest, or names several files, the gap SHALL give only the advice
  to import the evidence again from its source system, as a version-2 record with one
  raw-evidence file, and SHALL NOT state the digest that the kept file has now.
- A claim shows that the file has the digest in the record. Quoin cannot tell whether the
  file was changed before its digest was recorded.
- If a record names no raw evidence, a gap SHALL say so.
- These gaps SHALL appear for every record, also for one that makes no claim. They SHALL
  NOT remove counterevidence, a declared gap or an unknown state, and SHALL NOT refuse the
  report.
- A Rust consumer of the Markdown report MAY supply a renderer for the
  operational section. The renderer SHALL receive the ordered operational
  entries from the report object. Quoin SHALL render the other sections
  through the same path used by its default report.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-060-AC-1 | Valid intake writes one complete canonical record by one atomic same-directory no-replace publication. | Test |
| FR-060-AC-2 | Invalid schema, cross-record, or temporal input returns `invalid_record`; unsafe or missing raw evidence returns `raw_evidence_mismatch`; both identify every mismatch and write nothing. | Test |
| FR-060-AC-3 | An absent governing plan returns `governing_plan_absent`; a mismatch returns `definition_mismatch`; both write nothing and name the requested, expected, and observed definitions that apply. | Test |
| FR-060-AC-4 | Repeating an identical record id and canonical payload is byte-idempotent whether the retained record is standalone or a member of an atomic pair. | Test |
| FR-060-AC-5 | Reusing a record id for different semantic bytes returns `record_id_collision` without replacement; store-wide serialization prevents standalone/pair writers from retaining that logical id twice, and a stale intake lock fails closed as `intake_busy`. | Test |
| FR-060-AC-6 | Standing capabilities and succeeded, failed, partial, and aborted exercises remain independently queryable with their raw-evidence references. | Test |
| FR-060-AC-7 | A clocked obligation discharges only from a control-kind, subject, scope, and accepted-mode-matched exercise whose clock start/deadline identify the exact obligation clock condition, whose outcome is `succeeded`, and whose completion falls within that condition; every other case remains a named non-discharge or gap. | Test |
| FR-060-AC-8 | The shared projection distinguishes available capabilities and succeeded, clock-satisfying exercises in claims and evidence. Unavailable, unknown, not-applicable, adverse, missed, and open states appear in counterevidence or gaps alongside the record's owner and actions. AC-12 to AC-17 state when the raw evidence allows a claim. | Test |
| FR-060-AC-9 | The shared operational evidence projection and its library views contain no aggregate trust, confidence, or quality score. | Test |
| FR-060-AC-10 | The shared operational evidence projection is deterministic across equivalent inputs. Its library Markdown and JSON views carry the same claims, evidence, counterevidence, gaps, owners, and actions. | Test |
| FR-060-AC-11 | A caller-supplied operational renderer receives the ordered report entries and replaces only the operational section. Quoin's default route still renders the established operational section. | Test |
| FR-060-AC-12 | A version-2 record whose only raw-evidence file has the record's `source.digest`, sha256 or sha512, keeps its claim, and the report adds no gap. | Test |
| FR-060-AC-13 | After a change of the only raw-evidence file of a record, its deletion, or a record digest of 64 zeros, the report makes no claim from the record. A gap names the record, the file, the digest in the record and the digest of the file, or `none` for an absent file. This holds for the repository report and the portfolio, and in Markdown and JSON where they show operational entries. | Test |
| FR-060-AC-14 | A record without a digest, a record with several raw-evidence files of which one lacks the digest, a file outside the evidence store, a file that exists and cannot be read, a directory at the path of the file, and a record that names no raw evidence give no claim, and a gap states the reason. The report is still built, and no gap contains the path of the repository on the host. | Test |
| FR-060-AC-15 | Unconfirmed raw evidence removes no counterevidence, declared gap or unknown state, and the other records of the report keep their claims. | Test |
| FR-060-AC-16 | A record that names several raw-evidence files keeps its claim when every file has the record's digest: the same path twice, or a file and its exact copy. If one file differs, the record gives no claim, and only that file gets a gap. | Test |
| FR-060-AC-17 | For a record without a digest, and for a file that differs in a record with several files, the gap advises only to import the evidence again from its source system, as a version-2 record with one raw-evidence file. The operational entry does not contain the digest that the kept file has now. | Test |

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-060-CON-1 | Quoin SHALL NOT invoke, drill, or alter an operational control while recording or reporting evidence. | Architecture | Static |
| FR-060-CON-2 | Existing measurement collections and pre-operational evidence SHALL remain readable without migration. | Compatibility | Test |

## Dependencies

- [FR-059](./FR-059-operational-evidence-records.md) defines both accepted JSON
  shapes.
- [FR-252](./FR-252-operational-evidence-v2.md) defines `source.digest`, which a claim needs.
- [FR-030](./FR-030-evidence-store.md) defines evidence-store integrity and the
  no-producer-execution boundary.
- [FR-044](./FR-044-plan-governed-measurements.md) defines plan resolution,
  producer provenance, and deterministic reporting.
