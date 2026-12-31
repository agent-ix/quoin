---
id: qualification-disposition
title: "Plan-scoped original qualification disposition"
type: value_object
object: value_object
---
# Plan-scoped original qualification disposition

M70 independently derives qualification applicability and current original results for one [current-use cut](current-use-readback.md). The owning M76 records/results remain dev-team authority. This logical readback reuses actual owner codecs and [original-version method-fit](assessment-evidence.md); it adds no direct E318/E512 subscription or invented peer schema.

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
| required_methods | JsonObject | 0..* ordered | |
| evidence_cut | String | 1..1 | |
| applicability | String | 1..1 | |
| applicability_basis | JsonObject | 1..1 | |
| owner_index_readbacks | JsonObject | 0..* ordered | |
| required_method_results | JsonObject | 0..* ordered | |
| current_M76_run | JsonObject | 0..1 | |
| all_required_passed | Boolean | 0..1 | |
| current_adverse_veto | JsonObject | 0..* ordered | |
| completeness_disposition | String | 1..1 | |

## Applicability and complete owner selection

`applicability` is required, not_required or unknown, independently derived from the exact original governing policy/agreement and complete required-method definitions/revisions in the same plan/version, subject/pins and evidence cut. not_required requires complete positive owner proof excluding qualification; absent runs, caller flags or ordinary review evidence cannot select it. required enumerates every exact applicable qualification method and required scope. Unknown policy, membership or applicability supplies no passing authority.

For each required member, independently retrieve M76's actual original run/result index with complete applicable-scope coverage. `owner_index_readbacks` retains its attributable owner revisions/fences and original ordering/supersession facts. Select current/latest applicability from those immutable owner facts, not event arrival, a caller maximum timestamp or newest locally visible E319. `required_method_results` retains one exact per-method binding to its selected original run/revision and terminal result, or its attributable missing/in-progress/unknown disposition. `current_M76_run` may project one run only when it resolves the complete required qualification scope; multiple distinct members/runs require the ordered per-method bindings and all-required predicate.

Independently resolve each selected original E319 and Recorded result/outbox, accepted plan revision, required method identity/revision, actual subject/model/implementation pins, limits, evidence and original cleanup or authorized custody transfer. Apply the existing E282 v1/v2 decoder, sealed E318 or qualified E512 basis and same-run journal/fence rules unchanged. Unsupported original codecs or contradictory joins remain unknown. An unrelated, foreign or superseded Passed run gives no credit. Latest applicable in-progress, missing, unreadable, Inconclusive, insufficient-fit or unknown results give no Passed authority.

All required members must independently pass with complete applicability/index coverage for `all_required_passed=true`. Preserve any proved applicable adverse fact under the existing in-scope mismatch rules even when other coverage is unknown; outer index gaps cannot hide that veto. Unknown outer scope or contradictory joins cannot invent an adverse classification either. This record never converts historical results, cancels duty/effect custody or grants a current-use verdict on its own; its qualified owner revisions/fences participate in the current-use protected comparison.

Each required logical collection must have an independently verified value, including positively proved emptiness. Storage multiplicity 0..* cannot turn a missing method/result/index/veto collection into an empty qualified one. completeness_disposition is complete, incomplete or unknown under that owning proof, not a caller declaration.
