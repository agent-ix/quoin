---
id: FR-308
title: "Answer what is needed to keep a process going"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-305"
    type: "references"
---

# FR-308: Answer what is needed to keep a process going

## Description

`quoin continuity <process>` SHALL report how a process goes on while its
systems are down: the manual workaround, its steps, how long it can last and
when it was last tried, where people work, the fewest people needed and who to
contact. What is missing or cannot be trusted `quoin` SHALL report as a gap.

## Inputs

- The process: an `ix://` address, or an id that one record of the named
  repositories has.
- `--repo`, `--module` and `--as-of`, as [FR-305](./FR-305-recovery-query.md)
  reads them.

The answer is read from records of the `process`, `runbook`, `governed_asset`
and `recovery_target` types. The operational module names the sections of a plan
that hold it.

## Behavior

- The plans of a process are the runbooks with `plan_form: recovery_plan` that
  name it with `continues` or in one of the sections. A recovery draft is no
  plan. A link without a row, and a row without a link, is a gap.
- The answer is JSON with `plans`. Each holds `workarounds`, `steps` in order,
  `work_sites`, `minimum_staff`, `contacts`, `systems_down` and
  `max_downtime_minutes`. Only the rows of the process asked about are shown.
- A process without a workaround in a complete plan is a gap. A plan without
  steps, a work site, staff or contacts for the process is a gap for each.
- `systems_down` holds the systems of the plan's `## Restore Order` and every
  system that needs one of them, directly or through others. A plan without a
  restore order is a gap.
- A contact list on a system that is down cannot be read. A contact whose every
  list is on such a system, or at a place that cannot be found, is a gap.
  A list on a system whose own needs cannot be read is not taken as readable.
- `max_downtime_minutes` is the longest downtime that a recovery target allows a
  system of the restore order. A workaround that lasts less is a gap. A system
  of the restore order without a target is a gap.
- A workaround that failed its last try, was never tried, or has a try after the
  time of the question is a gap. So is more than one workaround for a process in
  one plan, because a step does not say which one it belongs to.
- A role is any record but a system, a process, a target or a plan. A role that
  no record is, and a step whose role has no minimum staff, is a gap.
- A value that cannot be read, an empty cell, and what FR-305 reports for a file,
  an id, a key, a table or a section are gaps.
- `complete` is true only when the answer has no gap.
- A name that no record has, an id that several records have, and a record that
  is no `process` are refused with an error and no answer.

`quoin` reports what the plan states. It does not say that a workaround is good
enough or that a person is available.

## Dependencies

The record types are those of the business, governance and operational modules.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-308-AC-1 | For a process with a complete plan, the answer holds its workaround, last try, steps in order, work site, minimum staff and contacts, has no gap and is complete. | Test |
| FR-308-AC-2 | A process that no complete plan gives a workaround is a gap, also when a draft names it. | Test |
| FR-308-AC-3 | A missing part, a role or process that names nothing, a step whose role has no staff, and a link and rows that differ are gaps. | Test |
| FR-308-AC-4 | A workaround that failed, was never tried, was tried after the time of the question, or lasts less than the longest downtime allowed is a gap. | Test |
| FR-308-AC-5 | A contact with lists only on systems that the plan restores, or that need one of those, is a gap. A second list elsewhere removes it. | Test |
| FR-308-AC-6 | The recovery answer of a plan is the same with and without its continuity parts. | Test |
| FR-308-AC-7 | What is no process is refused. Text that is not read is a gap. | Test |
