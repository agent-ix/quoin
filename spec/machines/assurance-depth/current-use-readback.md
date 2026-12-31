---
id: M70-current-use-readback
title: "Complete current assessment-use cut"
type: value_object
object: value_object
---
# Complete current assessment-use cut

M70 owns this logical readback over original [assessment plan](assessment-plan.md), [policy](assurance-depth-policy.md) and [evidence](assessment-evidence.md) records. It qualifies prospective use of one immutable accepted decision. Historical E283 or a previously passing E319 cannot establish current use. JsonObject fields resolve the actual original issuer-qualified owner records/codecs; this definition adds no canonical event, direct subscription or peer inner layout.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| plan_id | String | 1..1 | |
| plan_revision | String | 1..1 | |
| protected_plan_version | String | 1..1 | |
| subject | JsonObject | 1..1 | |
| subject_revision | String | 1..1 | |
| subject_pins | JsonObject | 1..* ordered | |
| governing_policy | JsonObject | 1..1 | |
| independent_agreement | JsonObject | 1..1 | |
| required_methods | JsonObject | 0..* ordered | |
| accepted_decision | JsonObject | 1..1 | |
| original_E283_outbox | JsonObject | 1..1 | |
| findings_record | JsonObject | 1..1 | |
| current_evidence | JsonObject | 0..* ordered | |
| subject_owner_status | JsonObject | 1..1 | |
| evidence_cut | String | 1..1 | |
| owner_revisions_and_fences | JsonObject | 1..* ordered | |
| qualification_disposition | JsonObject | 1..1 | |
| completeness_disposition | String | 1..1 | |
| current_use_verdict | String | 1..1 | |
| is_complete | Boolean | 0..1 | |
| authorizes_current_use | Boolean | 0..1 | |

## Original identities and completeness

Independently resolve plan id/revision and protected record version, repository-qualified subject/revision and complete ordered pins, the governing policy identity/revision, original independent agreement and its complete ordered required method definitions/revisions. Derive requirements from that policy/agreement, never submitted passes, absent runs or completed duties. An empty set needs positive original owner proof that none are required. Preserve record order and each record's evidence-reference order. Duplicate aliases cannot cover a missing method. Unknown membership, coverage, owner identity or codec is not empty or not-required.

`accepted_decision` and `original_E283_outbox` resolve the immutable original M70 result and its one original event/occurrence, subject, accepted plan revision and causal record. `findings_record` independently covers every applicable finding and current qualified closure. `current_evidence` resolves complete eligible evidence for every required member under its authenticated original E282 version and method-fit rules, retaining each original producer/run/receipt and inner reference order. `subject_owner_status` resolves the current authoritative original specification/candidate/member status and revision, including withdrawal or replacement. The [qualification disposition](qualification-disposition.md) must share this exact plan/version, subject/pins, policy/method set and evidence-cut identity.

`owner_revisions_and_fences` is the attributable map of each independently authenticated owner record/revision and qualified currentness or invalidation fence required for this cut: plan/agreement/policy/methods, subject/pins, findings, evidence eligibility, qualification applicability/index/result, pending-retirement state and the same-specification/revision source-index withdrawal/no-match fence. That source fence blocks fresh use of historical Accepted evidence even though the terminal plan itself is not reopened. Every logical member has resolvable actual owner identity and original occurrence where applicable. Completeness is complete only when those required owners prove full scope and index coverage without a contradictory join. Missing/unreadable required sources or unsupported fence interfaces remain unknown, with the exact member/owner named; collection presence alone proves nothing.

## Current-use comparison and replay

`current_use_verdict` is allowed, denied or unknown. Only complete authoritative coverage with an original accepted decision, exact current subject/pins/policy/methods, current finding closure, complete eligible evidence, no pending-retirement/source-withdrawal/no-match fence or owner withdrawal/replacement, and all required independently qualified M76 scopes without an applicable adverse veto yields allowed. A proved applicable adverse fact denies prospective use even when other coverage is unknown; preserve its original attribution. Missing applicability, index coverage or currentness cannot authorize. `is_complete` and `authorizes_current_use` are projections present only when their facts are established; absent never defaults to false, true or not-required.

At M02's protected approval comparison, independently resolve this exact cut and compare its current owner revisions/fences, serialized with each relevant invalidation. The approved owner request, immutable cut and resulting E018/outbox are joined in that original comparison. A source/plan/policy/finding/evidence/qualification/retirement change after read invalidates the old cut; a cached true Boolean is insufficient. If the actual owner interface cannot establish that serialization, current use is unknown and E018 cannot publish. This is an interface obligation, not a distributed transaction or installed-provider qualification claim.

Keep the distinct original owner-request UUID, canonical event UUID and original outbox binding. Exact replay reads committed E018 and the same ordered evidence without another write/event; changed content under that request conflicts. If approval already won before a later invalidation, retain its original effect/receipt without rollback or renewed authority. Flatten acceptance_evidence only from the exact qualified ordered evidence cut. Historical Accepted remains historical when current use is blocked; it does not reopen or reverse a provider effect. Board M47 consumes the M70 portion as independent source evidence; this readback grants neither its other guards nor a provider call.
