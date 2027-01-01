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

Version 2 `review_proof` resolves attributable ordinary review/proof evidence. It supplies no qualification result. Version 2 `qualification` requires both the exact owning run and an independently established `qualification_fit` to produce a verified disposition. Authenticate the original terminal E319 from the Assurance Owner's Recorded result and outbox. Compare the original run identity and revision, accepted plan revision, required method identity and revision, assessed subject and head, model and implementation pins, limits and recorded result, including its original cleanup or authorized transfer readback. Resolve the basis recorded with that E319 rather than choosing a basis from locally visible receipts.

| Original E319 basis | Required independent readback |
|---|---|
| Sealed comparison | Authenticate the bound original E318, immutable comparator cut and version, original E317 lineage, expected manifest and attributable authoritative outcome. Match it to the same pinned run, method and scope. Passed and Failed require this basis. A sealed scoped Inconclusive result supplies insufficient evidence. |
| Winning interruption or qualified expiry | For Inconclusive only, authenticate original E512 and the authorized harness supervisor and compare the original run revision, generation, cause and applicable deadline and clock domain. Verify the winning original admission and fence in the same owning journal that admits sealed comparisons. Verify on that cut that no eligible original sealed comparison exists. An eligible prior seal keeps the comparison path, including when its event arrives later. The original E319 must commit this interruption as the terminal result basis. |

The interruption-only path requires attributable owner proof of absence. Missing E318, a wrong or stale E512, unknown journal or clock, an unresolved fence, or a conflicting or still-eligible comparison cannot establish the path. Do not manufacture a comparison or qualify a claimed Passed or Failed from interruption. A valid interruption gives only verified insufficient evidence, with no adverse or coverage credit. Superseded or foreign original evidence remains attributable history and grants no authority on a successor plan.

The fit record preserves the original qualification facts, owner readback and derived disposition. For sealed E318, preserve the exact comparator cut and any applicable mismatch row and qualification case references. For interruption-only evidence, preserve the exact original E512, same-run winning journal cut and fence, and the owning verdict that no eligible comparison exists. Independently determine whether each attributable ordinary mismatch is in scope, outside scope or unknown by comparing its original observations with the required method. A matching in-scope mismatch gives an adverse result even if other observations or coverage are unreadable. This inference requires the exact authenticated run, sealed comparator cut and the row's own proof. Unknown outer scope or a contradictory owner join supplies no classification.

| Verified result and fit | Evidence readback |
|---|---|
| Failed with an attributable in-scope mismatch | Adverse. Preserve the independently qualified original mismatch as the deciding proof. |
| Failed with the complete attributable mismatch set verified outside | Insufficient with a diagnostic reference. Grant no coverage and no adverse disposition. |
| Failed with no positive in-scope mismatch and unknown applicability or mismatch set | Hold classification. Grant no coverage, diagnostic insufficiency or adverse disposition. |
| Passed with verified sufficient fit or proved inadequate fit | Accepted for this exact method only when sufficient. Inadequate fit is insufficient. Unknown fit holds. |
| Scoped Inconclusive with verified sealed comparison or qualified winning interruption | Insufficient. Grant no adverse or coverage credit. |

The canonical disposition is a claimed outcome of this readback. A contradiction between the claim and derived result is recorded against the original occurrence. It cannot establish eligible or insufficient evidence, and it cannot suppress a proved adverse fact for current acceptance. Use only attributable validated inputs for a state change.

## Guard selection on partial evidence

The [current-use cut](current-use-readback.md) and [plan-scoped qualification disposition](qualification-disposition.md) reuse these exact original-version/basis/fit rules. They independently derive complete policy/agreement method membership and current/latest applicable original M76 runs from its authoritative index, ordering and supersession facts. Unknown index/applicability is not not-required or a choice of an earlier visible pass. Multiple required methods/runs require every per-method binding; a proved applicable adverse fact is retained even with unknown outer coverage. These readbacks preserve original reference order and create no E282/E318/E512/E319 occurrence.

M70 owns the exact classification projection for these guards. Authenticate the original E282 and its recorded version, resolve the required method from the current agreed plan, and match the exact issuer, scope and revision. Classify from that method binding and the applicable version. A v2 `review_proof` must match an ordinary method; legacy ordinary evidence is selected by the same owning plan-method readback under the v1 decoder. Independently attributable ordinary proof for that method establishes a nonadverse classification of this incoming event. It supplies a verified false `BoundFailure` and does not require E319 or E318. A missing or unresolved method, original proof, issuer or scope leaves classification unknown.

Only a qualification method reads the original qualification owners. The legacy version uses its original exact E319 proof; v2 verifies the E319 basis above. Evaluate the no-adverse prerequisite for each competing E282 branch on that same cut. An independently proved current in-scope mismatch makes that prerequisite false for every competing success, held or insufficient branch before reading their remaining predicates. Unknown total coverage or another unreadable row cannot leave any competitor unknown once the prerequisite is false. Without a proved in-scope mismatch, unknown mismatch applicability or an unreadable mismatch set leaves the prerequisite unknown.

Verified interruption-only Inconclusive makes `BoundFailure` false and the incoming receipt insufficient. The competing coverage and held-resume guards are false before generic coverage or hold-clearance readback. The insufficient diagnostic guard is true without asserting those other facts. Unknown interruption or comparison basis supplies no such verdict. A verified nonadverse classification of one incoming event cannot remove a separately verified current adverse veto on the plan.
