---
id: M70AssessmentRefusal
title: "Local assessment request refusal"
type: value_object
object: value_object
---

# [M70AssessmentRefusal] Local assessment request refusal

M70 records this result under the original authenticated request and plan revision. Exact replay returns the recorded result without reevaluating a later evidence cut. Altered content under the same identity conflicts. Reconsideration uses a fresh authorized request and its exact current revision. This result confers only the named diagnostic and emits no numbered event.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| plan | JsonObject | 1..1 | |
| original_request | JsonObject | 1..1 | |
| evidence_cut | JsonObject | 1..1 | |
| refusal_kind | String | 1..1 | |
| risk_inputs | JsonObject | 0..* ordered | |
| missing_methods | JsonObject | 0..* ordered | |

## Refusal arms

| Kind | Required details | Outcome |
|---|---|---|
| `risk_unverified` | Each missing or unavailable required risk input, its owning authority and the lookup result. Method diagnostics absent. | Retain Proposed. Store neither a risk classification nor a depth decision. |
| `evidence_incomplete` | Nonempty exact set of uncovered method identities and revisions from the required set and stored-evidence comparison. Risk diagnostics absent. | Retain Gathering or Held, including its original hold. No acceptance, rejection, evidence attachment or E283. |

Unknown scope, authorization, method-set applicability or cut completeness uses the common refusal or wait. Unreadable evidence is not an assertion that an exact method lacks evidence. A current exact Failed qualification remains adverse under D-125 and takes its owning rejection path.
