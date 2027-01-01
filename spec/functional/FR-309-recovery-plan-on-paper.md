---
id: FR-309
title: "Find what is wrong with a recovery plan before any drill"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-305"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-308"
    type: "references"
---

# FR-309: Find what is wrong with a recovery plan before any drill

## Description

Tracked by PLAT-3245. A plan can be wrong in ways that nobody needs a drill to
find. `quoin recovery <system>` ([FR-305](./FR-305-recovery-query.md)) SHALL
report them as gaps with its other gaps, so that every reader of that answer has
them.

## Behavior

The checks of steps, copies and contact lists read each runbook with
`plan_form: recovery_plan` whose `## Restore Order` names a system of the
answer. The checks of backups and keys read each system of the answer.

| Code | Meaning |
| --- | --- |
| `step_without_owner`, `step_without_stand_in` | A row of `## Recovery Steps` names nobody, or something that is no person or unit. A stand-in who is the owner is none. |
| `expected_time_over_target` | A system is back later than its target allows, by the expected minutes of the steps. |
| `backup_interval_over_target` | Every backup of the system is made less often than its target for lost data allows. |
| `key_on_system_not_back` | The key of a backup is held only on the system that it unlocks, on one that needs that system or on one that the plan does not restore first. |
| `plan_kept_on_system_it_restores` | Every place in `## Plan Copies` is a system that is down when the plan is needed. |
| `contact_list_down` | Every list with a contact is on such a system. |
| `step_before_its_needs` | A step starts before a later step has brought back what its system needs. |
| `system_without_a_step` | The restore order names a system, and no step brings it back. |
| `unreadable_recovery_steps`, `unresolved_key_place`, `unresolved_plan_place`, `plan_place_not_stated` | A value that a check needs is missing or cannot be read, so the check was not made. |

- The time is counted one step at a time from the start of the plan. A step
  waits for the earlier steps of its system and of everything that its system
  needs, and for the earlier steps of the same person. Other steps run side by
  side and count once. A team can do two steps at once.
- The systems that are down are those of the restore order and every system
  that needs one of them. A place that is written in words and not as an
  address is taken as a place that can be reached.
- The detail of a gap in a step names the step. When one step cannot be read,
  the time and the order of the steps are not judged.
- An ordinary runbook and a draft are not checked as a plan.
- FR-305 already reports a backup that failed its check or was never checked, a
  system without an owner or a backup, a dependency cycle and a restore order
  that contradicts the dependencies. These checks do not repeat it.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-309-AC-1 | A plan that holds has no gap. A step without an owner or stand-in, with one that is no person or unit, or with one person for both has its gap. | Test |
| FR-309-AC-2 | Steps in a row over the target are a gap. The same minutes side by side are none, unless one person does them. | Test |
| FR-309-AC-3 | A backup made less often than the target allows is a gap, unless another backup of the system is made often enough. | Test |
| FR-309-AC-4 | A key held on the system it unlocks or on one restored later is a gap, and one on a system restored before it is none. | Test |
| FR-309-AC-5 | A plan or a contact list with every copy on a system that is down is a gap. | Test |
| FR-309-AC-6 | A step before the step of what it needs, and a system without a step, are gaps. | Test |
| FR-309-AC-7 | A value that cannot be read has its own gap, and no check that needs it is taken as passed. | Test |
| FR-309-AC-8 | An ordinary runbook and a draft get none of the gaps of a plan. | Test |

## Dependencies

- **Upstream**: FR-305 for the records, and `spec-objects-operational` for
  `## Recovery Steps`, `## Plan Copies` and `## Key Held At`.
- **Downstream**: the recovery gaps report of Dossier shows each gap.
