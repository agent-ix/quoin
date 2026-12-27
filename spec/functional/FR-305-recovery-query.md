---
id: FR-305
title: "Answer what is needed to recover a system"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
---

# FR-305: Answer what is needed to recover a system

## Description

`quoin recovery <system>` SHALL report, for a system and every system that
needs it, in the order in which they can be restored: the owner, the recovery
target, the last good backup, the runbook and the last drill. What is missing or
cannot be trusted `quoin` SHALL report as a gap.

## Inputs

- The system: an `ix://` address, or an id that one record of the named
  repositories has.
- `--repo <org>/<name>=<dir>`, repeated: the repositories to read.
- `--module <dir>`, repeated, optional: the exact modules. Without it the
  installed modules are used.
- `--as-of <date or time>`, optional: the time of the question. Without it, the
  current time. A date is 00:00 UTC.
- `--draft`, optional: prepare a draft from source records for the service owner.

The records are those of the `governed_asset`, `recovery_target`, `backup`,
`recovery_drill` and `runbook` types. A link is a frontmatter `relationships`
entry or a row of the `## Relationships` table.

## Behavior

- A system needs each system that it names with `depends_on` or `runs_on`.
- The answer is JSON with `restore_order`, one entry for the named system and
  one for every system that needs it, directly or through others. A system
  stands after every system of the list that it needs. `order` is 1 for a system
  that needs none of the list, and otherwise one more than the highest `order`
  of those it needs.
- `prerequisites` names every system that a system of the list needs, directly
  or through others, and that the list does not hold.
- A system on or behind a cycle of needs has no `order`, and the cycle is a
  gap.
- The last good backup is the backup of the system with the latest `checked_on`
  whose `check_result` is `passed`. A check dated after the time of the question
  does not count. A backup whose last check failed, or that was never checked,
  is a gap and never the last good backup. A check older than the backup's
  `retention_days` is a gap.
- The last drill is the drill of the system with the latest `ended` that is not
  after the time of the question. Of drills that ended at the same time, one
  that did not pass is taken, and the tie is a gap.
- A drill that followed a runbook whose `## Restore Order` does not list the
  system is a gap, and that runbook is not the system's.
- A limit of the target that cannot be read leaves the drill uncompared, which
  is a gap of the drill.
- A drill is in effect when it passed, its `validity_interval` covers the day of
  the question and no gap stands against it. A drill that reads as passed while
  a step did not pass, a measure exceeds its target, or its validity is longer
  than the target's `test_interval_days`, is a gap. So is a drill measured
  against another system's target, or restored from another system's backup.
- A drill, backup or target of one system never counts for another. One that
  names no system, several, or one that cannot be found is a gap of the answer.
- The runbooks of a system are those whose `## Restore Order` names it and the
  one its last drill followed. A restore order that omits a system that a
  system it lists needs, or does not restore it first, is a gap.
- A file that was not read, an id that two records have, a key given twice and a
  link to no record are gaps.
- All tables of all sections of a name are read. A second section, a row outside
  a table, a table without the columns, a relationship without a verb, a verb
  written another way and a comment or code block that is never closed are
  gaps.
- `depends_on` or `runs_on` written as a frontmatter key of a system, or in a
  list item under its `## Relationships`, is not a link and is a gap.
- A drill measured against a target that gives one of its limits twice is not
  in effect.
- `complete` is true only when the answer has no gap.
- A system that no record names, an id that several records have, and a record
  that is no `governed_asset` are refused with an error and no answer.

With `--draft`, the initial restore order includes the affected systems and
their prerequisites. Each read value identifies its record, file, revision and
field or relationship. A record transcribed from a client document can supply
field-level locators in a `## Draft Sources` table and carry unplaced material
in a `## Recovery Intake Questions` table. Unresolved dependencies, missing
values and missing or conflicting locators become questions for named roles.
The result uses `plan_form: recovery_draft` of the Operational runbook template and links unambiguous sourced targets. It cannot express approval or supply runbook or drill evidence for recovery readiness.

## Dependencies

The record types are those of the governance and operational modules.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-305-AC-1 | For a system with an owner, a target, a checked backup, a runbook and a passed drill in effect, the answer holds each of them, has no gap and is complete. | Test |
| FR-305-AC-2 | The answer holds the named system and every system that depends on or runs on it, each after what it needs and with its own five answers; other needs are prerequisites; a cycle is a gap that leaves its systems without an order. | Test |
| FR-305-AC-3 | A missing owner, target, backup, runbook or drill, and a value that cannot be read, is a gap of that system and the answer is not complete. | Test |
| FR-305-AC-4 | A newer failed or unchecked backup, and a check dated in the future, is not the last good backup and is a gap. | Test |
| FR-305-AC-5 | A drill of another system is not reported, the latest drill is taken and a tie does not read as passed. | Test |
| FR-305-AC-6 | A passed drill with a step that did not pass, a missed target, too long a validity, an ended validity or another system's target, backup or runbook, or a target limit that cannot be read, is not in effect and is a gap. | Test |
| FR-305-AC-7 | An unknown system, an id that two records have and a record that is no system are refused. An unread file, a duplicate id, a link to no record, a repeated key and text that is not read are gaps. | Test |
| FR-305-AC-8 | A restore order that omits a needed system or restores a system before it is a gap. | Test |
| FR-305-AC-9 | A recovery draft names its affected systems and prerequisites in dependency order. The selected system information, deployment, dependencies and recovery targets carry field-level source references. | Test |
| FR-305-AC-10 | A missing source value or unresolved dependency becomes a question for a named role. An unresolved dependency or cycle suppresses the restore order. The result uses `plan_form: recovery_draft` and stays unsigned regardless of the supplied approval text. A recovery draft does not satisfy the runbook or drill checks. | Test |
| FR-305-AC-11 | A draft from normalized client records preserves original field locators and unplaced-document questions. A field with a missing or conflicting locator in a declared source ledger is omitted and reported as a question. | Test |
