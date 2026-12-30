---
id: M70EvidenceDutyHandoff
title: "Assessment evidence duty handoff"
type: value_object
object: value_object
relationships:
  - type: references
    target: ix://agent-ix/ix-board/M68
  - type: references
    target: ix://agent-ix/ix-board/M31
---

# [M70EvidenceDutyHandoff] Assessment evidence duty handoff

Before T06 commits, verify the current protected plan version and absence of the [pending-retirement fence](pending-retirement.md), and freeze the exact approved method set, including verified emptiness when applicable. In the same protected write as verified E281 agreement, record one request per method under the unique key of plan id, plan revision and required method identity and revision. Capture the program, subject pins, original agreement, required proof, governing policy revision, source authority and current readback route. An absent optional deadline leaves the intended duty untimed. It supplies no default duration or scheduled registration. A changed request under the same key conflicts. A successor revision has distinct keys and cannot reuse prior duty references.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| original_request | String | 1..1 | minLength: 1 |
| plan | JsonObject | 1..1 | |
| method | JsonObject | 1..1 | |
| original_agreement | JsonObject | 1..1 | |
| registration_policy | JsonObject | 0..1 | |
| owner_disposition | JsonObject | 0..1 | |
| effect_custody | JsonObject | 0..1 | |
| retirement_request | JsonObject | 0..1 | |

## Request and owning readback

The local request is offered to the authorized Board schedule owner using the declared owner interface. It conveys intent and the exact original lookup. It does not admit a provider effect. A fresh duty-creation admission must compare the same protected plan version and absence of the retirement fence. A route that cannot participate in that compare supplies no new admission. M68 owns the duty and any registration and emits its own receipts. Its published declaration path starts at an authorized E243. Neither E281 nor this local handoff supplies that authority. Until Board declares an applicable registration or an approved adapter for the requested method duty, retain the request with a named missing M68 route. The plan may be Agreed while a request is pending. Quoin emits no E243, E274 or E276. Evidence arrives independently through its existing authority, and an owner readback cannot grant E282 or method credit.

Verify the Board-owned request key, current duty revision, registration if present, and exact method and subject pins through the original readback. Record the reconciled owner outcome by compare and exact key. E274 records original assignment to a role and never proves an unassigned duty absent. A linked timeout, missing E274 or undelivered response does not prove that the request was unused. Preserve the same original intent and protected conflict key until an admitted effect has an attributable result or final no-application proof. Where a declared effect uses M31, independently join its original intent, attempt, provider, target and argument digest, conflict key and scope to its durable settlement or accepted reconciliation custody. An unknown effect is neither safe to retry nor evidence of a closed duty. A proven finally unused operation permits only a separately authorized next effect on the same logical duty; it cannot reset, recreate or retime any existing instance.

## Retirement and custody

The first [retirement capture](pending-retirement.md) freezes the plan-owned request cut and records one owning settlement request for every unresolved key, before waiting for owning readback. The request binds the original handoff key, original retirement and expected plan version, exact current duty when known, requested disposition and reason, and the authorized Board route if available. Exact replay uses the same lookup. The settlement request grants neither new duty creation nor E276 waiver authority. The owner decides which existing settlement applies, including the ordinary acceptance path for submitted work. A request with no qualifying available owner route remains pending with the original custody. Independently read the owning duty index through the frozen cut, including durable proof when requests were never created or were verified empty. For each original request or duty, settle both authorities:

| Boundary | Sufficient proof | Pending or refusal |
|---|---|---|
| M68 duty | Exact M68 terminal instance. A completed instance has its original E275 acceptance and qualified E494 closure. A waiver has original authorized E276 and the persisted Waived outcome. An owner-qualified lapse carries original E495/E494 and same-instance finality. Any successor instance that still carries this plan's responsibility prevents closure. With no instance, require an affirmative no-admission and no-later-application verdict for the exact request. | An accepted or submitted duty without its owning terminal disposition stays open. Missing or conflicting readback and pending closure keep the original retirement fenced. |
| Admitted protected effect | Exact original effect never admitted, durably settled, finally unused, or durably accepted by M31 for reconciliation through an applicable declared handoff. The receipt names the original intent and attempt, outstanding provider claims, conflict key, lookup, target, scope and named custodian. If an M14 claim is actually involved, the M31 handoff also binds its original obligation, claim, epoch, attempt ordinal and budget revision. | No second mutation while the effect is uncertain. An M14-specific custody receipt cannot stand for an unenrolled M70 request. An unresolved original operation stays with its actual custodian. M31 custody alone cannot prove M68 settlement or no-admission. |

T20 or T22 captures the original retirement and fences the old plan. Finalization publishes one local supersession decision only once both checks are satisfied for every exact retained duty in the same durable comparison. Recover the original retirement and receipt after interruption. Preserve the recorded successor pointer and original late evidence, which reconciles its own effect without reopening the plan, awarding successor credit or publishing another E283.
