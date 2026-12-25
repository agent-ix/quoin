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

`quoin recovery <system>` SHALL report, for a system and every system it
depends on, in the order in which they can be restored: the owner, the recovery
target, the last good backup, the runbook and the last drill. What is missing or
cannot be trusted `quoin` SHALL report as a gap.

## Inputs

- The system: an `ix://` address, or an id that one record of the named
  repositories has.
- `--repo <org>/<name>=<dir>`, repeated: the repositories to read.
- `--module <dir>`, repeated, optional: the exact modules. Without it the
  installed modules are used.
- `--as-of <date or time>`, optional: the time of the question. Without it, the
  current time.

The records are those of the `governed_asset`, `recovery_target`, `backup`,
`recovery_drill` and `runbook` types. A link is a frontmatter `relationships`
entry or a row of the `## Relationships` table.

## Behavior

- The answer is JSON with `restore_order`, one entry for each system. A system
  stands after every system that it names with `depends_on`, directly or
  through others. `order` is 1 for a system that depends on none, and otherwise
  one more than the highest `order` of its dependencies.
- A system on or behind a dependency cycle has no `order`, and the cycle is a
  gap.
- The last good backup is the backup of the system with the latest `checked_on`
  whose `check_result` is `passed`. A check dated after the time of the question
  does not count. A backup whose last check failed, or that was never checked,
  is a gap and never the last good backup. A check older than the backup's
  `retention_days` is a gap.
- The last drill is the drill of the system with the latest `ended` that is not
  after the time of the question. Of drills that ended at the same time, one
  that did not pass is taken, and the tie is a gap.
- A drill is in effect when it passed, its `validity_interval` covers the day of
  the question and no gap stands against it. A drill that reads as passed while
  a step did not pass, a measure exceeds its target, or its validity is longer
  than the target's `test_interval_days`, is a gap. So is a drill measured
  against another system's target, or restored from another system's backup.
- A drill, backup or target of one system never counts for another. One that
  names no system, several, or one that cannot be found is a gap of the answer.
- The runbooks of a system are those whose `## Restore Order` names it and the
  one its last drill followed. A restore order that omits a dependency of a
  system it lists, or does not restore it first, is a gap.
- A file that was not read, an id that two records have, a key given twice and a
  link to no record are gaps.
- `complete` is true only when the answer has no gap.
- A system that no record names, an id that several records have, and a record
  that is no `governed_asset` are refused with an error and no answer.

## Dependencies

The record types are those of the governance and operational modules.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-305-AC-1 | For a system with an owner, a target, a checked backup, a runbook and a passed drill in effect, the answer holds each of them, has no gap and is complete. | Test |
| FR-305-AC-2 | The systems that the named system depends on stand in the answer before those that depend on them, each with its own five answers, and a dependency cycle is a gap that leaves its systems without an order. | Test |
| FR-305-AC-3 | A missing owner, target, backup, runbook or drill, and a value that cannot be read, is a gap of that system and the answer is not complete. | Test |
| FR-305-AC-4 | A newer failed or unchecked backup, and a check dated in the future, is not the last good backup and is a gap. | Test |
| FR-305-AC-5 | A drill of another system is not reported, the latest drill is taken and a tie does not read as passed. | Test |
| FR-305-AC-6 | A passed drill with a step that did not pass, a missed target, too long a validity, an ended validity or another system's target or backup is not in effect and is a gap. | Test |
| FR-305-AC-7 | An unknown system, an id that two records have and a record that is no system are refused. An unread file, a duplicate id and a link to no record are gaps. | Test |
| FR-305-AC-8 | A restore order that omits a dependency or restores a system before it is a gap. | Test |
