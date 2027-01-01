---
id: M70EvidenceDutyHandoff
title: "Assessment evidence duty handoff"
type: value_object
object: value_object
relationships:
  - type: references
    target: ix://agent-ix/ix-board/M68
  - type: references
    target: ix://agent-ix/ix-board/M68-one-shot-duty
  - type: references
    target: ix://agent-ix/ix-board/M68-one-shot-input
  - type: references
    target: ix://agent-ix/ix-board/M68-one-shot-disposition
  - type: references
    target: ix://agent-ix/ix-board/M68-one-shot-absence
  - type: references
    target: ix://agent-ix/ix-board/M31
---

# [M70EvidenceDutyHandoff] Assessment evidence duty handoff

Before T06 commits, verify the current protected plan version and absence of the [pending-retirement fence](pending-retirement.md), and freeze the exact approved method set, including verified emptiness when applicable. In the same protected write as verified E281 agreement, record one request per method under the unique key of plan id, plan revision and required method identity and revision. Capture the program, subject pins, original agreement, required proof, governing policy revision, source authority and current readback route. If the optional deadline is absent, retain an untimed local intent with verified no dispatch and no registration. M68's published one-shot receiver requires an actual declared deadline. An untimed intent does not block Agreed or independent evidence collection. A changed request under the same key conflicts, including adding a deadline later. A successor revision has distinct keys and cannot reuse prior duty references.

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

The Board M68 assessment profile introduced by #457 and the protected [one-shot contract at `368528085dcac9ad2d89e2699da50f972a249041`](https://github.com/agent-ix/ix-board/blob/368528085dcac9ad2d89e2699da50f972a249041/spec/contracts/M68-one-shot-duty.md) receive the timed request through the local M68-one-shot-input admission command. The protected Quoin request is the original request and revision. Preserve its issuer-qualified owner and original per-method key, original E281/outbox and exact owning agreement record/revision; independently capture complete ordered original approved method membership and full subject pins. The receiver additionally reserves the permanent original plan/revision + agreement record/revision + method definition/revision scope across request aliases. Read both original request-key and agreed-method-scope indexes; wrappers, alternate keys, deadlines or latest registry methods cannot widen that frozen tuple. Terminal settlement/pruning retains the original occupied/retired-scope marker without inventing missing full settlement proof. Preserve the exact original per-method key; map its assessment plan, subject and method revisions, program, purpose, required result and any selected original run into the receiver's declared scope and duty definition. Independently resolve the exact declared role and task-kind revisions and the applicable M12 Assignment and AssignmentCaseBinding, or obtain positive owner proof of authorized autonomous scope. Resolve the principal, lifecycle and independent receiver profiles and original scoped issuance authority. The declared deadline is the exact absolute deadline from the configured duration and original Agreed cut in the supported clock domain, bound to the original arming cause and policy revision.

Fresh M68 T34 admission requires current independent scoped authority and a protected compare against that same current plan version and absence of the retirement fence. The adapter preserves the common admission fence with the M70 retirement capture. If it cannot prove that comparison, the request creates no duty. E281 supplies the original agreement, and the local handoff supplies the lookup; neither authorizes duty creation or a provider effect. M68 allocates one instance and retains its original admission, authority, deadline and dispatch. Same key and terms read the original via T35, changed terms conflict, and unknown or lost replies preserve custody until authoritative original-key readback. No periodic registration or fresh E243 is required. Quoin emits no E243, E274 or E276.

Evidence arrives through its existing authority. M76 issues no M68 duty request. Original E319 may be a completion artifact for an exact admitted qualification method only when the declared purpose maps it and the exact run, outcome, cleanup and custody readback qualify. The receiver independently accepts qualified completion. A duty disposition supplies neither E282 nor M70 method credit, fitness or adverse authority. Any M67 E273 evidence remains subject to its own exact scope and receiver-authority checks.

Verify the Board-owned request key, current duty revision, registration if present, and exact method and subject pins through the original readback. Record the reconciled owner outcome by compare and exact key. E274 records original assignment to a role and never proves an unassigned duty absent. A linked timeout, missing E274 or undelivered response does not prove that the request was unused. Preserve the same original intent and protected conflict key until an admitted effect has an attributable result or final no-application proof. Where a declared effect uses M31, independently join its original intent, attempt, provider, target and argument digest, conflict key and scope to its durable settlement or accepted reconciliation custody. An unknown effect is neither safe to retry nor evidence of a closed duty. A proven finally unused operation permits only a separately authorized next effect on the same logical duty; it cannot reset, recreate or retime any existing instance.

## Retirement and custody

The first [retirement capture](pending-retirement.md) freezes the plan-owned request cut and records one owning settlement request for every unresolved key, before waiting for owning readback. The request binds the original handoff key, original retirement and expected plan version, exact current duty when known, requested disposition and reason, and the authorized Board route if available. Exact replay uses the same lookup. The settlement request grants neither new duty creation nor E276 waiver authority. The owner decides which existing settlement applies, including the ordinary acceptance path for submitted work. A request with no qualifying available owner route remains pending with the original custody. Independently read the owning duty index through the frozen cut, including durable proof when requests were never created or were verified empty. For each original request or duty, settle both authorities:

| Boundary | Sufficient proof | Pending or refusal |
|---|---|---|
| M68 duty | For an admitted one-shot, independently read the exact M68-one-shot-disposition under the original owner/key, request/revision, terms, admission and duty instance. Require the original Closed or Waived outcome, independent acceptance or actual authorized waiver/cancellation, clock and custody disposition, terminal revision and stable acknowledgement/outbox. A local T38 waiver also retains its exact committed clock-retirement fact. A historical scheduled duty uses its qualified original E275/E494, E276 or E495/E494 terminal route and same-instance finality. For a request that could have reached M68 and has no instance, require Board's scoped M68-one-shot-absence with final_nonadmission from one protected complete request-key AND original agreement/method-scope index comparison. Require BOTH no-admission and no-later-application proof at the exact frozen original cut, with the final unadmitted-scope fence retained under that same M68 admission/scope-reservation boundary. For an untimed local-only intent, require the exact frozen Quoin record proving it was never sent and the later-admission fence. | An admitted, active, submitted, accepted-but-unclosed or overdue duty supplies no settled acknowledgement. Missing or conflicting readback keeps retirement fenced. An `absent_at_cut` result does not qualify even when a later, independently read fence is present. No observation, E319, caller cancellation or unaccepted E276 substitutes for the terminal owner receipt. |
| Admitted protected effect | Exact original effect never admitted, durably settled, finally unused, or durably accepted by M31 for reconciliation through an applicable declared handoff. The receipt names the original intent and attempt, outstanding provider claims, conflict key, lookup, target, scope and named custodian. If an M14 claim is actually involved, the M31 handoff also binds its original obligation, claim, epoch, attempt ordinal and budget revision. | No second mutation while the effect is uncertain. An M14-specific custody receipt cannot stand for an unenrolled M70 request. An unresolved original operation stays with its actual custodian. M31 custody alone cannot prove M68 settlement or no-admission. |

T20 source capture (including original E331) or the unchanged independent T22 decision route captures the first original retirement and fences the old plan. E331's owner readback must bind that actual winner and settled receipt to the exact source/scope; captured_pending stays unknown for M02 progress. Finalization publishes one local supersession decision only once both checks are satisfied for every exact retained duty in the same durable comparison. Recover the original retirement and receipt after interruption. Preserve the recorded successor pointer and original late evidence, which reconciles its own effect without reopening the plan, awarding successor credit or publishing another E283.
