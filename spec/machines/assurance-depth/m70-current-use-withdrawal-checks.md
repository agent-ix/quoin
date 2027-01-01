---
id: M70-current-use-withdrawal-checks
title: "Current assessment use and original withdrawal bounded checks"
type: value_object
object: value_object
---
# Current assessment use and original withdrawal bounded checks

Focused SWM-1547 specification evidence for corrected design Q1–Q6. The independent design disposition fixes the E331 route to existing T20 captureT20Design*/OriginalRetirement/source_reader and preserves T22's assessment-decider route. These checks establish finite owner-interface safety cases, not production serialization, deployment, human acceptance or full cross-owner agreement.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| check_command | String | 1..1 | |
| observed_result | String | 1..1 | |
| bounded_scope | String | 1..1 | |
| assumptions | String | 1..1 | |

## Owning definitions and consumers

[Current-use readback](current-use-readback.md) defines the complete original accepted decision/current owner revision-fence cut. [Qualification disposition](qualification-disposition.md) independently derives required/not-required/unknown from actual complete policy/agreement membership and selects every required original M76 result using its index/order/supersession facts and existing original-version method-fit rules. [Pre-approval withdrawal readback](preapproval-withdrawal-readback.md) defines complete same-admission fenced no-match without a plan, or actual matching first-candidate capture and settled owner receipt. [M02](../design-approval.md) resolves these exact contracts, current cut and original request; a historical E283, cached true value, missing run or boundary caption supplies no authority.

The existing T20 source-read family accepts original E331 as subject_retirement, promptly fences new work and freezes the original agreement/method/request cut before waiting for terminal M68/M31 proof. M02's matching guard stays unknown while captured_pending. T22's original decision request/actor/guard remains unchanged. Complete no-match fences the same source/admission namespace that could create a later plan, without inventing a plan record or reopening terminal Accepted/Rejected history. Current-use compares that source fence as well as pending retirement, so withdrawal blocks prospective use of historical accepted evidence.

## Current-use stateful witness

[m70-current-use-joins.fsl](m70-current-use-joins.fsl) and its [positive request](m70-current-use-joins.run.json) retain read and use cuts, protected plan/policy/subject/pin/method/finding/evidence/qualification/source-fence revisions, two original method identities, independent qualification applicability/index completeness and selected run ordinals, original accepted decision, evidence ordering, owner-request content/UUID and E018 receipt/event/outbox count. Scalar references normalize actual owner identities; they do not define peer codecs.

Three positive contexts qualify one approval: two required qualification methods Passed; independently proven ordinary methods excluding qualification with no run; and a positively agreed empty required set. Exact replay returns the same E018 and outer-record/inner-reference order with count one, even after later invalidation. Conflicting request content refuses without another event. The request, receipt, event and outbox identities remain distinct.

Twenty-four current-source histories after the read deny fresh approval: policy revision; method membership/revision; subject revision; pin revision; reopened findings; evidence eligibility; old run1 Passed followed by distinct current run2 Failed; pending retirement; incomplete run index; Inconclusive; insufficient fit; a second required run missing; foreign run scope; superseded selected run; missing policy; wrong accepted decision; unreadable owner; unsupported fence; unknown membership; Running; Unknown result; missing required run; source withdrawal fence without changing terminal plan version; or unknown applicability. A fully qualified policy-only change fails the revision comparison. An independently proved current applicable failure remains Denied despite unknown outer index coverage, while index uncertainty alone remains Unknown. Failed does not mutate the old immutable Passed run.

| Function | Expected and observed | Concrete weakened history |
|---|---|---|
| checkAll | true | Three positive contexts,24 denied current cuts, original replay/order/conflict and adverse precedence |
| negativeHistoricalSnapshot | false | Old accepted/read cut is reused after a later applicable Failed result; a forbidden fresh E018 appears |
| negativeAbsentRunNotRequired | false | An actually required missing run is misclassified not-required and approval occurs |
| negativeFlattenReordered | false | Outer record and inner reference order are reversed in E018 |
| negativeRepeatPublication | false | Replaying the original request allocates a second E018 instead of returning its original receipt |

Selected traces use one subject/plan and owner request, methods A/B, source revisions/qualification ordinals1–2 and observation cuts0–1. The publication counter exposes one additional mutant effect. Truthful authenticated original owner reads, complete independently derived membership/applicability, correct original-version qualification and protected source-fence comparisons are enabling assumptions. The model does not prove actual distributed currentness or reverse an approval that already won.

## E331 source and first-candidate witness

[m70-e331-settlement.fsl](m70-e331-settlement.fsl) and its [positive request](m70-e331-settlement.run.json) retain original E331/content/specification/revision, complete/ambiguous/in-flight source index, admission fence and negative receipt, original plan/version and six open phases, first E331/E020/E196/assessment candidate, frozen original agreement/E281/outbox and two method/key/settlement-request identities, original M68 method instances/states, independent M31 custody and original E283 decision/publication count.

Complete no-match has no plan id, commits its negative fence with lookup and excludes delayed/aliased same-revision admission. Exact replay preserves the negative receipt. Partial/ambiguous/in-flight lookup is unknown. Admission winning first is captured; withdrawal winning first excludes later plan/method admission, including aliases. Original agreement/method-scope reservation and request-key proof remain separate; an alias cannot allocate another instance or change frozen membership.

Each of the six source phases promptly captures RetirePending without terminal proof or E283. Matching M02 use waits for the actual original first-candidate settlement and exact source-to-winner coverage. If E020 won before E331, the readback reports that real winner and its actual settled coverage; missing coverage cannot pass. Changed content/foreign scope refuses. Genuine E331 uses source_reader and cannot require or impersonate assessment_decider; the independent T22 assessment route remains a valid control.

Finalization requires complete original key/agreement/method/index/frozen-cut proofs and separately owned M31 custody. Seventeen independent proof substitutions hold: incomplete method or request index, wrong frozen cut, absent-at-cut with a later separate fence, marker-only state, accepted-unclosed, overdue, wrong method/agreement, extra obligation, unowned/wrong-scope effect, unretired clock, missing independent acceptance, missing custody, alias key or unauthenticated owner. Actual Active/Submitted/Accepted/Overdue/Marker states also hold with otherwise matching readbacks. For genuine no-instance, independently removing no-admission, no-later-application or same-boundary fence proof prevents settlement. Positive traces cover complete native final_nonadmission and actual Closed; the predicate retains the existing independently authorized Waived alternative.

The first winner, original requests and cut survive capture/progress/final replay and lost replies; only final Superseded publishes one E283. Late adverse history cannot reopen or re-publish. An earlier Rejected remains terminal; an Accepted historical record is not fabricated into an open plan. Original publication and canonical E331 ids are distinct from local lookup/settlement receipts.

| Function | Expected and observed | Concrete weakened history |
|---|---|---|
| checkAll | true | Source/admission races, six capture phases, pending/settled M02, original winner/replay, duty/effect and complete absence controls |
| negativeEmptyLookup | false | Empty lookup is called final without the same-admission fence; a delayed alias plan is then admitted |
| negativeReplaceFirstCandidate | false | A second valid E020 overwrites original E331 and re-journals settlement requests |
| negativeUnclosedDuty | false | An actual Accepted-but-unclosed original duty is treated as settled and finalizes too early |
| negativeE331RequiresDecider | false | A genuine E331 source read is incorrectly forced through the assessment-decider route and cannot capture |

The finite traces have one plan/specification scope, two original method/request slots, four candidate kinds, six open phases and original versions progressing through capture/finalization. Original request count is0 before agreement or2 after; the replacement mutant exposes4. Owner instance counts remain0–1 per original agreed method, with canonical keys and ordered frozen scope. Authenticated owner readbacks, real original M68 dual-index/admission fences, independent acceptance/clock/custody and serializable compares are assumed, not implemented here. Native marker presence proves no missing full settlement evidence.

## Execution and limits

Both final native checks pass S4, diagnostics empty. Ten final interpreter requests complete exit0/S6a, diagnostics empty: two true suites and eight false meaningful controls. False is the expected concrete safety-oracle disagreement, not a native refusal. Reserved identifiers were corrected before execution. Current-run ordering/adverse/source-fence and independent absence controls were strengthened during authoring, and only their changed new models were rechecked; no old unrelated suite or aggregate ran. Exact commands/raw exits/source provenance remain externally under reports/AIDLC-2026-12-31/quoin1547/author. Normative Markdown contains no repository-model checksum tracking.

Changed-document validation/extraction and exact graph comparisons accompany that external receipt. No canonical wire/event, runtime code, Cargo, Docker or CI change. Board's actual published M47/M31 sources and unchanged M68 agreement-method protocols are consumed as independently attributed owner evidence, never new direct subscriptions. Human SWM-1620/SWM-1708 decisions, installed-provider qualification, full SWM-1547 agreement and SWM-1325 use remain separate.
