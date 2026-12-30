---
id: M70AssessmentEvidence
title: "Revision-bound assessment evidence"
type: value_object
object: value_object
---
# [M70AssessmentEvidence] Revision-bound assessment evidence

Each original [E282](../../events/E282.md) evidence reference resolves this record and the actual producer's immutable receipt. Preserve the exact original wire version, payload and identity. Requalification uses a newly attributed original evidence item under the successor plan, never copies the old receipt into a new plan's acceptance set. Unknown proof stays unknown even when an unrelated item passed. Select the decoder from the authenticated original envelope and use only its own field and eligibility rules.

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
| qualification_fit | JsonObject | 0..1 | |

## Invariants

### OriginalEvidencePresent

```filament
present(self.evidence_references) and size(value(self.evidence_references)) >= 1
```

## Versioned qualification readback

Version 1 evidence remains under its original exact plan, subject, method, producer and immutable qualification run rules. Its `qualification_run` joins the original M76 E319, model and implementation pins, limits and evidence when the method is a qualification. It can establish the legacy exact bound Passed, Failed or Inconclusive outcome without a v2 fit arm. Do not reclassify that original record using v2 row criteria.

Version 2 `review_proof` resolves attributable ordinary review/proof evidence. It supplies no qualification result. Version 2 `qualification` requires both the exact owning run and an independently established `qualification_fit` to produce a verified disposition. Resolve the exact original E319 and its bound authenticated E318, including run identity, pinned implementation and model, immutable comparator cut and version, original E317 lineage, expected manifest and the authoritative outcome. Join the accepted plan revision, required method identity and revision, assessed subject/head and applicable limits. A mere E319 reference or caller assertion is insufficient to establish fit.

The fit record preserves those facts, the comparison cut, exact mismatch row and qualification case references where applicable, owner readback and derived disposition. For each attributable ordinary mismatch, its method applicability is independently in scope, outside scope or unknown. Compare observations, not payload declarations about row applicability. A matching in-scope mismatch gives an adverse result even if other observations or coverage are unreadable. This inference requires the exact authenticated run/cut and the row's own proof; unknown outer scope or a contradictory owner join supplies no classification.

| Verified result and fit | Evidence readback |
|---|---|
| Failed with an attributable in-scope mismatch | Adverse. Preserve the independently qualified original mismatch as the deciding proof. |
| Failed with the complete attributable mismatch set verified outside | Insufficient with a diagnostic reference. Grant no coverage and no adverse disposition. |
| Failed with no positive in-scope mismatch and unknown applicability or mismatch set | Hold classification. Grant no coverage, diagnostic insufficiency or adverse disposition. |
| Passed with verified sufficient fit or proved inadequate fit | Accepted for this exact method only when sufficient. Inadequate fit is insufficient. Unknown fit holds. |
| Scoped Inconclusive with verified source evidence | Insufficient. Grant no coverage. |

The canonical disposition is a claimed outcome of this readback. A contradiction between the claim and derived result is recorded against the original occurrence. It cannot establish eligible or insufficient evidence, and it cannot suppress a proved adverse fact for current acceptance. Use only attributable validated inputs for a state change.

## Guard selection on partial evidence

M70 owns the exact classification projection for these guards. Authenticate the original E282 and its recorded version, resolve the required method from the current agreed plan, and match the exact issuer, scope and revision. Classify from that method binding and the applicable version. A v2 `review_proof` must match an ordinary method; legacy ordinary evidence is selected by the same owning plan-method readback under the v1 decoder. Independently attributable ordinary proof for that method establishes a nonadverse classification of this incoming event. It supplies a verified false `BoundFailure` and does not require E319 or E318. A missing or unresolved method, original proof, issuer or scope leaves classification unknown.

Only a qualification method reads the original qualification owners. The legacy version uses its original exact E319 proof; v2 qualification requires its bound E319 and E318. In the same cut, evaluate the no-adverse prerequisite for each competing E282 branch. An independently proved current in-scope mismatch makes that prerequisite false for every competing success, held or insufficient branch, before reading their remaining predicates. Unknown total coverage or another unreadable row cannot leave any of those branches unknown once the prerequisite is false. With no proved in-scope mismatch and unknown mismatch applicability or an unreadable mismatch set, the prerequisite remains unknown. Verified ordinary evidence satisfies the incoming nonadverse prerequisite without losing any separate current adverse veto already present on the plan. Apply the same veto when rechecking current accepted use.
