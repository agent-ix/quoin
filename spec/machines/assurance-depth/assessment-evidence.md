---
id: M70AssessmentEvidence
title: "Revision-bound assessment evidence"
type: value_object
object: value_object
---
# [M70AssessmentEvidence] Revision-bound assessment evidence

Each original E282 EvidenceRef resolves this record and the actual producer's immutable receipt. The wire remains required_method and evidence. Requalification uses a newly attributed original evidence item under the successor plan, never copies the old receipt into a new plan's acceptance set. Verify complete plan, subject and applicability provenance before using any result. Unknown proof remains unknown, even when an unrelated item passed.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| plan_id | String | 1..1 | minLength: 1 |
| plan_revision | String | 1..1 | minLength: 1 |
| subject | JsonObject | 1..1 | |
| subject_revision_or_head | String | 1..1 | minLength: 1 |
| required_method | JsonObject | 1..1 | |
| original_producer | JsonObject | 1..1 | |
| producer_receipt | JsonObject | 1..1 | |
| evidence_references | JsonObject | 1..* ordered | |
| disposition | String | 1..1 | |
| qualification_run | JsonObject | 0..1 | |

## Invariants

### OriginalEvidencePresent

```filament
present(self.evidence_references) and size(value(self.evidence_references)) >= 1
```

For a qualification method, the optional member becomes mandatory. Resolve it to the original M76 qualification run, its recorded E319, exact model revision and immutable implementation revision or repository-qualified commit, matched subject and plan revisions, limits and evidence refs. The original M76 outcome determines admissibility. Passed may satisfy the exact required method. Inconclusive has no coverage. An eligible Failed result is adverse and selects rejection before the ordinary evidence routes. A known applicable Failed cannot be weakened by other coverage. An unverifiable or foreign record supplies neither coverage nor adverse authority.
