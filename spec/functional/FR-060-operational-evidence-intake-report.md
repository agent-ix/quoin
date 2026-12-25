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
  result without trusting the producer's status label. An exercise with a time that is wrong
  under the 5-minute rule below SHALL NOT discharge an obligation, and the reason SHALL name
  the exercise and both times.
- Each time Quoin builds a report, it SHALL compare every raw-evidence file that a record
  names with its digest in the record ([FR-252](./FR-252-operational-evidence-v2.md)): the
  digest of its own entry in a version-3 record, and the record's `source.digest` in a
  version-2 record. It SHALL compute the digest of the file's bytes with the algorithm that
  the record names, and SHALL NOT store it.
- Quoin SHALL make an affirmative claim from a record only when every raw-evidence file
  that the record names has its digest. In every other case the entry SHALL carry no claim
  and no evidence line that states the control's availability or its completed exercise.
- A version-3 record that names one path twice is refused by intake. A record in the store
  that names one path twice anyway is unreadable, like any other stored record that does not
  validate.
- A claim SHALL be a dated observation of one subject. It SHALL name the control, the
  time, the subject, the service and the environment of the record. The time is the
  `observed_at` of a standing capability, and the `completed_at` of an exercise.
- No line that Quoin derives from the state of a record SHALL say that a control is available,
  unavailable or unknown now. Counterevidence and gaps about that state SHALL name the time,
  the subject, the service and the environment too.
- Quoin SHALL compare the records that have the same control kind, control id, service,
  environment and subject id, each spelled exactly the same. The population SHALL NOT separate
  records. A record of another control, service, environment or subject SHALL have no effect on
  a claim: an observation in a staging environment says nothing about production, and a kill
  switch is another control than a rollback with the same id.
- Quoin SHALL order these records by the instant that the claim names: `observed_at` of a
  capability and `completed_at` of an exercise, also between an exercise and a capability. An
  exercise can be recorded long after it was completed, so its `observed_at` SHALL NOT decide,
  except as the next rule says.
- An exercise can be recorded while its clock is `open`, and again after the clock has ended.
  Both records have the same `completed_at`. The open record SHALL count as older than a record
  that was observed later only if that record says the same with more knowledge. In every other
  case both records stay current and neither makes a claim. For an open record and a record of
  the same `completed_at` in one comparison that was observed later:

  | Outcomes | Clock of the later record | Its start and deadline | Current | Claim | Attention items |
  | --- | --- | --- | --- | --- | --- |
  | Both `succeeded` | `met` | Same | Later | Later | None |
  | Both `succeeded` | `missed` | Same | Later | None | Later |
  | Both `failed`, both `partial` or both `aborted` | `met` or `missed` | Same | Later | None | Later |
  | Different | `met` or `missed` | Same | Both | None | Both |
  | Same or different | `met` or `missed` | Another start or deadline | Both | None | Both |
  | Same or different | `open` | Same or another | Both | None | Both |
  | Same or different | `not_applicable` | It has none | Both | None | Both |

  The table is for two records with confirmed raw evidence and without a newer exercise. Starts
  and deadlines are compared as instants. The column for the attention items leaves out the gaps
  that a record has for another reason, such as a declared one. A record that was observed at the
  same time as the open one, or earlier, does not end its clock.
- Among records of one shape, only the newest record SHALL make a claim.
  Standing capabilities and exercises are separate claims, so an available capability does not
  replace a successful exercise, and an exercise does not replace a capability.
- An older record that would make a claim stays in the report as history. If the newest record
  of its shape makes a claim, an evidence line of the older one SHALL give its observation
  with the time, and name the newer record.
- Doubt about a record SHALL NOT support a claim and SHALL NOT remove a warning. A warning is a
  capability record with another status than `available`, or an exercise that did not succeed
  within its clock. A warning ends only when a newer record of its shape replaces it, whose raw
  evidence is confirmed and whose times are possible under the 5-minute rule below.
- A newer record stops the claim of an older one, also when it makes no claim itself:
  - A warning that has not ended stops the older claims of its shape. Its raw evidence need not
    be confirmed for this and its times need not be possible, and the gap SHALL say so if they
    are not.
  - A newest record whose raw evidence is not confirmed stops them too.
  - A capability warning that has not ended also stops the claim of an exercise that was
    completed at the same time or earlier.
- If two records of one shape have the same time, neither counts as older, and one of them
  states that the control was not available or that the exercise did not succeed within its
  clock, neither SHALL make a claim.
- For each claim that another record stops, a gap SHALL name both records, both times and what
  the other record states.
- A record is current if no record of its shape in the same comparison is newer or makes it
  count as older. A warning is current until it ends, so a newer record with changed raw
  evidence or without `source` does not hide an outage.
- Quoin cannot know whether two spellings mean the same place. If a current record differs from
  the record of a claim only in letter case, or in spaces at the ends, of the control id, the
  service, the environment or the subject id, the entry of the claim SHALL get a gap. The gap
  SHALL name that record and both spellings, and SHALL say to spell the name the same way in
  every record. The claim stays.
- The summary of the Markdown report SHALL NOT give an all-clear that the operational evidence
  does not support. For each current record whose entry has counterevidence or a gap, a declared
  gap included, the attention items SHALL have one line. It names the control, the subject, the
  service, the environment and the record, gives the number of each, and points to the
  operational section. The items of records with counterevidence SHALL come before those of
  records with gaps only. This does not depend on the renderer of that section.
- For each readable repository, the Markdown portfolio SHALL state the number of operational
  records, of claims, and of current records with counterevidence or a gap, or that there is no
  operational record. It SHALL NOT add these numbers up over repositories.
- If the subject of a record is empty, or its time cannot be read, the record SHALL make no
  claim and have no effect on another record, and a gap SHALL name the record. Intake and the
  reader of the store refuse such a record, so only a caller of the library can pass one.
- The report has no period and no evaluation time, so Quoin SHALL NOT check the age of an
  observation. An old observation keeps its dated claim, and the reader sees the date.
- Nothing is observed after it was pulled from its source system. If the `observed_at` of a
  record, or the time when its exercise or its clock was completed, is more than 5 minutes
  after its own `source.pulled_at`, one of the two times is wrong, and Quoin cannot know which.
  The record SHALL then make no claim, a gap SHALL name the record and both times and say what
  the user can do, and the record is current while it is in the store. It SHALL NOT replace
  another record. If it is a warning, it still stops the claims that are older than the time it
  states. If it is not, it SHALL have no effect on another record. Up to 5 minutes count as a
  difference between two clocks.
- Such a record cannot be corrected in place, because intake refuses other content under the
  same id, and no later record can be newer than one of 2062. The gap SHALL therefore say to
  import the evidence as a new record with another id, and then to remove the wrong record from
  `spec/evidence/operational`. The file of a pair holds two records, so both are imported again
  before it is removed.
- Quoin cannot see a wrong time if `source.pulled_at` is wrong in the same way, or if the
  record has no `source`. A version-1 or version-2 record without `source` holds no digest, so
  it makes no claim and ends no warning, but with a wrong later time it still stops older
  claims, and with a wrong completion it can discharge an obligation. A version-3 record
  without `source` makes its claim when its files have their digests, and its times are not
  checked against a pull. The user replaces and removes such a record in the same way.
- If the record would make a claim with confirmed raw evidence, a gap SHALL say that no claim
  is made about the control, with the time, the subject, the service and the environment. A
  record that makes no claim in any case, such as one with the status `unknown` or
  `unavailable`, SHALL NOT get this gap.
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
  - A version-2 record names several files, and one digest cannot cover files that differ.
    Each file without the digest gets its own gap, which SHALL give this reason, so that it
    does not read as if the file were damaged.
- No gap SHALL advise the user to record the digest of a file that is already kept, or to
  write a new record for such a file. That would turn a changed file into confirmed evidence.
  For each of the last two reasons, the gap SHALL give only the advice to import the
  evidence again from its source system, as a version-3 record, and SHALL NOT state the
  digest that the kept file has now.
- The user gets a claim back by importing the evidence again from its source system, so that
  the producer reads the files again and writes a version-3 record with their digests. Intake
  keeps one content for each record id, so the new record has another id, or the old record
  is removed from `spec/evidence/operational` first. Importing again from unchanged files
  writes the same bytes, and is idempotent.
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
| FR-060-AC-8 | The shared projection distinguishes available capabilities and succeeded, clock-satisfying exercises in claims and evidence. Unavailable, unknown, not-applicable, adverse, missed, and open states appear in counterevidence or gaps alongside the record's owner and actions. AC-12 to AC-17 state when the raw evidence allows a claim, and AC-18 to AC-28, AC-31, AC-32 and AC-34 which record makes it and how it is dated. | Test |
| FR-060-AC-9 | The shared operational evidence projection and its library views contain no aggregate trust, confidence, or quality score. | Test |
| FR-060-AC-10 | The shared operational evidence projection is deterministic across equivalent inputs. Its library Markdown and JSON views carry the same claims, evidence, counterevidence, gaps, owners, and actions. | Test |
| FR-060-AC-11 | A caller-supplied operational renderer receives the ordered report entries and replaces only the operational section. Quoin's default route still renders the established operational section. | Test |
| FR-060-AC-12 | A version-2 record whose only raw-evidence file has the record's `source.digest`, sha256 or sha512, keeps its claim if there is no later record of the same control, and the report adds no gap. | Test |
| FR-060-AC-13 | After a change of the only raw-evidence file of a record, its deletion, or a record digest of 64 zeros, the report makes no claim from the record. A gap names the record, the file, the digest in the record and the digest of the file, or `none` for an absent file. This holds for the repository report and the portfolio, and in Markdown and JSON where they show operational entries. | Test |
| FR-060-AC-14 | A record without a digest, a record with several raw-evidence files of which one lacks the digest, a file outside the evidence store, a file that exists and cannot be read, a directory at the path of the file, and a record that names no raw evidence give no claim, and a gap states the reason. The report is still built, and no gap contains the path of the repository on the host. | Test |
| FR-060-AC-15 | Unconfirmed raw evidence removes no counterevidence, declared gap or unknown state, and the records of other subjects keep their claims. | Test |
| FR-060-AC-16 | A record that names several raw-evidence files keeps its claim when every file has its digest: a file and its exact copy, or, in a version-2 record, the same path twice. If one file differs, the record gives no claim, and only that file gets a gap. | Test |
| FR-060-AC-17 | For a readable file of a record without a digest, and for a file that differs in a record with several files, the gap advises only to import the evidence again from its source system, as a version-3 record. The operational entry does not contain the digest that the kept file has now. | Test |
| FR-060-AC-18 | A claim names the control, the time, the subject, the service and the environment. An observation of 2021 that no later record follows keeps its claim with that date. No claim, evidence, counterevidence or gap that Quoin derives says that a control is available, unavailable or unknown now. | Test |
| FR-060-AC-19 | Of two sensors that share the control and the service, one stopped: the other keeps its claim, and the claim and the counterevidence name their sensor. A record of another service has no effect either. | Test |
| FR-060-AC-20 | A capability that was observed available makes no claim after a later record says `unavailable`, `unknown` or `not_applicable`, also if the raw evidence of the later record is changed or deleted, and after a later `available` record whose raw evidence is not confirmed. A gap names both records and both times, and says so if the raw evidence of the later record is not confirmed. | Test |
| FR-060-AC-21 | After available, stopped and available again, only the newest record makes a claim. The oldest one gives its observation with the time as history and names the newest one. Times are compared as instants, also with different offsets. | Test |
| FR-060-AC-22 | Two capability records of the same time, `available` and `unavailable`, make no claim, and a gap names both. Two records of the same time that agree keep their claims. | Test |
| FR-060-AC-23 | A successful exercise keeps its claim beside a later available capability. A later failed exercise, or a capability of the same or a later time that is not available, stops it. A failed exercise does not stop the claim of a capability. | Test |
| FR-060-AC-24 | A record with an empty subject or a time that cannot be read makes no claim, and a gap names the record. | Test |
| FR-060-AC-25 | After production was observed unavailable, a later available record of staging makes a claim for staging only. Production has no claim and keeps its counterevidence. A later unavailable record of staging does not stop the claim of production. | Test |
| FR-060-AC-26 | Exercises are ordered by `completed_at`. An `unavailable` capability that was observed after the exercise was completed stops its claim, also if the exercise was recorded later. A newer failed exercise stops the claim of an older successful one that was recorded later, and an old failed exercise that was recorded late does not stop a newer success. Two exercises that were completed at the same time and disagree make no claim. AC-31 says when a record with an `open` clock gives way to another one of the same `completed_at`. | Test |
| FR-060-AC-27 | A rollback and a kill switch with the same control id, service, environment and subject have no effect on each other. | Test |
| FR-060-AC-28 | If a current record spells the environment `Production`, or `production` with a space at the end, the claim about `production` stays, and its entry gets a gap that names that record and both spellings. | Test |
| FR-060-AC-29 | The Markdown report has one attention item for each current record with counterevidence or a gap: changed or deleted raw evidence, an outage, an unknown state, a failed exercise. It says "No factual attention items." when each current record makes its claim without a gap, also if an older record of the same control was unavailable. The items with counterevidence come first. A caller-supplied operational renderer gets the same items. | Test |
| FR-060-AC-30 | The Markdown portfolio states for each readable repository the number of operational records, claims, and current records with counterevidence or a gap. For a repository without operational records it says that there is none. | Test |
| FR-060-AC-31 | For an exercise with an `open` clock and a later observed record of the same `completed_at`, each combination of the two outcomes, the clock of the later record, and the same or another start or deadline gives the current records, the claim and the attention items of the table above. A failed, partial or aborted exercise never gives way to a success. A record that was not observed later does not end the clock. | Test |
| FR-060-AC-32 | A record whose `observed_at` is more than 5 minutes after its `source.pulled_at` makes no claim, and a gap names the record and both times. It replaces no other record. Beside an available record of 2062 that was pulled in 2026, a later outage of 2026 is current and an attention item, and a claim of 2026 stays. A record with such a time that says `unavailable`, `unknown` or `not_applicable`, or that reports a failed exercise, stops the older claims, also if its pull time is the wrong one, and the gap says that one of its times is wrong. While an `unavailable` record of 2062 is stored, a new record of the same control makes no claim. After the wrong record is removed, as the gap says, the new one makes its claim and there is no attention item. Exactly 5 minutes, also in another time offset, give no gap. The same holds for an exercise, also if only the completion of its clock is too late. A `source.pulled_at` that cannot be read gives no claim. | Test |
| FR-060-AC-33 | An exercise that was completed within the clock of an obligation, but more than 5 minutes after its own `source.pulled_at`, does not discharge the obligation, and the reason names the exercise and both times. The same holds if only its `observed_at` or only the completion of its clock is too late. If its times are at most 5 minutes after the pull, the exercise discharges the obligation. | Test |
| FR-060-AC-34 | An outage, an unknown state and an exercise that did not succeed within its clock (`failed`, `partial`, `aborted`, or with a `missed` or `open` clock) stay current, and attention items, beside a newer record that says `available` or reports a success, if the raw evidence of the newer record is changed, or if the newer record has no `source` and says 2062. The outage still stops the claim of an older exercise. A newer record with confirmed raw evidence replaces them, and the report then says "No factual attention items." | Test |
| FR-060-AC-35 | A GitHub release import with its three unchanged raw-evidence files gives its claims, and the report adds no raw-evidence gap. After one of the three files is changed and another deleted, neither record makes a claim, and each of the two files gets a gap that names the record, the file, the digest in the record and the digest of the file, or `none` for the deleted one. The unchanged file gets no gap. | Test |
| FR-060-AC-36 | For a version-3 record, a hand-edited digest, an emptied file, a symbolic link that leaves the evidence store at the path of a file, and a file that cannot be read give no claim and a gap that names the record and the file; an empty file with its digest keeps the claim. A version-3 store record that names one path twice is unreadable, and the report is refused with an error that names the record file and the two entries. | Test |
| FR-060-AC-37 | Importing the GitHub release evidence again from unchanged files writes the same bytes and keeps the claims. After a file changed, importing again under a new record prefix gives the new records their claims, and the old records stay without one. | Test |

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-060-CON-1 | Quoin SHALL NOT invoke, drill, or alter an operational control while recording or reporting evidence. | Architecture | Static |
| FR-060-CON-2 | Existing measurement collections and pre-operational evidence SHALL remain readable without migration. | Compatibility | Test |

## Dependencies

- [FR-059](./FR-059-operational-evidence-records.md) defines both accepted JSON
  shapes.
- [FR-252](./FR-252-operational-evidence-v2.md) defines the digests of raw evidence, which a claim needs.
- [FR-030](./FR-030-evidence-store.md) defines evidence-store integrity and the
  no-producer-execution boundary.
- [FR-044](./FR-044-plan-governed-measurements.md) defines plan resolution,
  producer provenance, and deterministic reporting.
