---
id: M70AssessmentPlan
title: "Immutable assessment plan"
type: aggregate_root
object: aggregate_root
---
# [M70AssessmentPlan] Immutable assessment plan

Quoin owns one plan revision for a frozen specification revision, individual candidate head or whole frozen batch. A batch reference resolves the entire member set, member heads and recorded anchor from M43's original record. The same head on another subject gives no evidence credit. The protected write compares the expected plan revision and one evidence snapshot. Only the original commit publishes its authorized outcome. A history link preserves the old plan, original evidence and prior decisions without giving that evidence credit on a successor.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| plan_id | String | 1..1 | identity, minLength: 1 |
| plan_revision | String | 1..1 | minLength: 1 |
| subject | JsonObject | 1..1 | |
| subject_revision | String | 1..1 | minLength: 1 |
| subject_pins | JsonObject | 1..* ordered | |
| governing_policy | JsonObject | 1..1 | |
| required_methods | JsonObject | 0..* ordered | |
| independent_depth_agreement | JsonObject | 0..1 | |
| evidence_duty_handoffs | JsonObject | 0..* ordered | |
| pending_retirement | JsonObject | 0..1 | |
| current_evidence | JsonObject | 0..* ordered | |
| prior_revision | String | 0..1 | |
| current_findings_record | JsonObject | 0..1 | |

## Invariants

### FrozenSubjectPresent

```filament
present(self.subject_pins) and size(value(self.subject_pins)) >= 1
```

## Exact decision readback

Prospective accepted use resolves the single [complete current-use cut](current-use-readback.md) and its [qualification disposition](qualification-disposition.md). Their protected plan version and attributable source revision/fence map qualify the original decision at the downstream protected compare; a historical accepted E283 or stored Boolean supplies no shortcut. The original plan, policy, agreement, evidence order and accepted decision remain immutable history when fresh use is denied or unknown.

`governing_policy` resolves the original [assurance policy](assurance-depth-policy.md) and each `current_evidence` entry resolves the original [revision-bound evidence](assessment-evidence.md). These mandatory readbacks establish scope and eligibility independently of the structural carrier.

After T06, `evidence_duty_handoffs` is the exact [request set](evidence-duty-handoff.md) committed with the original agreement. An independently verified empty method set creates zero requests. A missing index or incomplete owner response cannot stand for an empty set. `pending_retirement` references the immutable [first protected capture](pending-retirement.md) and the original request cut. The current protected plan version and absence of that fence are required for every fresh plan mutation and duty-creation admission. Terminal supersession records the independently verified complete duty and custody readbacks against the same first candidate and frozen cut.

An immutable result joins plan id and revision, repository-qualified subject, revision or head, full frozen member and qualification pins where applicable, the current authority and governing method set, complete finding review, the original decision or hold cause, and its evidence-cut identity. The original E283 references that record through the envelope and the commit lookup. For an authorized current downstream move, independently verify the accepted decision and current subject, policy, finding and M76 outcome cut. Apply the original E282 decoder and current [method-fit readback](assessment-evidence.md) where applicable. A later verified adverse qualification blocks prospective use; missing applicability proof for a potentially binding failure leaves authority unknown. The prior historical decision stays attributed to its actual cut. D-125 does not grant an automatic reversal of an already recorded provider effect.
