---
id: M70AssuranceDepthPolicy
title: "Assurance depth authority and duration policy"
type: value_object
object: value_object
---
# [M70AssuranceDepthPolicy] Assurance depth authority and duration policy

Resolve this policy from the exact subject and owning organisation at a pinned revision. A typed role definition, task-kind definition and their revisioned capability grant establish who may propose, assess or decide for that declared scope. Role labels describe deployed profiles. They do not confer capability. The D-114 proposal profile is the authorized code-lead capability. An independently authorized reviewer agrees or disputes the exact proposal and differs from every subject author and the proposer. A recorded owner exception can select a different authorized independent route for its exact scope. It cannot give the author or proposer sole approval, satisfy a missing required method, or override a matching Failed required M76 result.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| policy_revision | String | 1..1 | minLength: 1 |
| subject_scope | JsonObject | 1..1 | |
| method_selection_rules | JsonObject | 1..1 | |
| declared_capability_bindings | JsonObject | 1..* ordered | |
| agreement_due | JsonObject | 0..1 | |
| evidence_due_per_method | JsonObject | 0..1 | |

## Invariants

### PolicyAuthorityPresent

```filament
present(self.declared_capability_bindings) and size(value(self.declared_capability_bindings)) >= 1
```

## Durations

M68 owns the duty instances and their registrations. The agreement duration starts from the original committed Chosen revision, keyed by plan, revision and agreement duty. An applicable method evidence duration starts from original Agreed, keyed by plan, revision and required method. A configured duration binds positive elapsed amount, unit, clock domain and the immutable originating event. Both durations are declared, unset parameters with no defaults in the current design. Either or both may be absent under the policy. Chosen, Agreed and terminal result writes still commit.

Scheduler publishes the original [E248](ix://agent-ix/dev-team/E248). Read back its original identity and occurrence, scheduled job, deadline and missing proof kind from Scheduler. Independently read the exact M68 duty and configured registration and the owning watch record. On one authoritative cut, join the scheduled job, deadline and proof kind to that watch, the duty identity and revision, and the current assessment plan, revision, policy, subject pins and originating event. Only this join qualifies a current deadline observation. Stale or retired instances remain historical, and unknown watch or ownership evidence supplies no elapsed verdict. Any duty follow-up uses M68's original instance; the observation supplies no agreement, rejection, qualification result or merge authority.

Current evidence, an authorized revision successor, or an independently verified matching terminal duty closure retires only the actual registered instance. Missing source, partial evidence, duplicate delivery, placement in Held and replay do not reset it.
