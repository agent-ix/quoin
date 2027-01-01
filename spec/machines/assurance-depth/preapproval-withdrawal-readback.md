---
id: M70-preapproval-withdrawal-readback
title: "Original pre-approval withdrawal lookup and settlement"
type: value_object
object: value_object
---
# Original pre-approval withdrawal lookup and settlement

M70 owns this complete original E331 lookup and first-candidate settlement readback for M02's pre-approval withdrawal. Authenticate the original Quoin issuer/event identity/content, occurrence, exact specification/revision and authorized reason. Keep that canonical event id distinct from local lookup, plan, settlement or decision receipt ids. M02's owner authorization is independent. This is neither E020 nor an M02-issued E196 and adds no numbered event subscription.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| source_event_id | UUID | 1..1 | |
| original_source | JsonObject | 1..1 | |
| original_occurrence | Timestamp | 1..1 | |
| specification_id | String | 1..1 | |
| revision | String | 1..1 | |
| reason | JsonObject | 1..1 | |
| lookup_cut | JsonObject | 1..1 | |
| lookup_disposition | String | 1..1 | |
| lookup_complete | Boolean | 0..1 | |
| protected_comparison | JsonObject | 1..1 | |
| disposition | String | 1..1 | |
| no_match_fence | JsonObject | 0..1 | |
| matched_plan | JsonObject | 0..1 | |
| first_candidate_receipt | JsonObject | 0..1 | |
| frozen_scope | JsonObject | 0..1 | |
| source_to_winner_binding | JsonObject | 0..1 | |
| settlement_status | String | 0..1 | |
| settlement_owner | String | 0..1 | |
| settlement_boundary | String | 0..1 | |
| settlement_receipt | JsonObject | 0..1 | |
| original_owner_proofs | JsonObject | 0..* ordered | |

## Complete source lookup and conditional arms

The authoritative lookup enumerates all original M70 plans for this exact owning specification revision, including retained pending-retirement and relevant terminal/history records. Live phases are Proposed, Chosen, Agreed, Gathering, Held, Enough and already captured RetirePending. Accepted/Rejected/Superseded remain terminal history and are not invented open plans. Subject withdrawal still blocks prospective use of historical Accepted evidence. Unknown or partial identity/index coverage, ambiguous multiple live matches or unresolved in-flight admission is unknown with a named discrepancy; never select a convenient plan.

`lookup_disposition` records complete, incomplete or unknown coverage; `lookup_complete=true` is present only with independently complete owning proof. `disposition` is no_matching_live_plan, matched_live_plan or unknown. The positive no-match arm has no matched-plan, candidate or settlement fields and never fabricates a plan id/revision. Its `no_match_fence` and `protected_comparison` prove that complete lookup and durable same-specification/revision withdrawal/no-match fencing commit under the same admission boundary that can create a plan from E015/E016 or a delayed scoped admission. Every queued, prepared or aliased same-revision admission rechecks that fence before commit. Empty lookup followed by a separate later fence is insufficient. Retain the original negative result/fence across retry/pruning. Unknown in-flight admission keeps no-match unqualified.

The positive matched arm requires the exact original plan id/revision, protected record version and subject/pins in `matched_plan`, plus the real first-candidate receipt, unchanged frozen agreement/method/request cut, source-to-winner binding and current progress/settlement. M70's existing T20 design/source capture family (`captureT20Design*`, OriginalRetirement, source_reader) authenticates E331 via [M70-ScopedReadback](scoped-readback.md) assessment_effect subject_retirement. Preserve T22's independent M70-DecisionEvaluation/assessment_decider route. No terminal M68/M31 proof is required merely to capture/fence promptly.

## First winner, pending and settled

If E331 wins, commit its original identity/content/reason, RetirePending fence, frozen original duty/effect cut and one settlement request per unresolved original key together. Fence fresh agreement/admission/evidence credit/current use. If another valid original E020/E196/assessment candidate already won, preserve that winner and its original cut/requests; `source_to_winner_binding` proves how this exact E331/specification/revision withdrawal is covered by that actual original settlement. A boundary label or named owner alone is insufficient. Changed content under one source identity conflicts; foreign/stale E331 grants no current authority. Exact replay returns original capture/progress/final result with no new requests or E283.

`settlement_status` is captured_pending, settled or unknown. Captured/pending already fences fresh work but M02's positive matched-plan guard remains unknown until `settlement_receipt` independently proves the original first candidate settled and covers this exact E331/scope. `settlement_owner=M70` and `settlement_boundary=first_candidate` only identify responsibility; they cannot substitute for the receipt.

`frozen_scope` retains original plan/revision, original agreement record/revision, complete ordered method definitions/revisions, original E281/outbox, canonical request owner/key and complete subject pins. Request aliases, wrappers, deadlines or later registry revisions never widen the original tuple. Independently read both Board M68 request-key and agreement/method-scope indexes. A missing admitted duty qualifies only with native final_nonadmission: complete original frozen-cut coverage, no-admission AND no-later-application, retained atomically under that same admission/scope-reservation fence. absent_at_cut, partial coverage, a later separate fence or an occupied/retired marker without full proof cannot settle it. An admitted duty requires actual Closed or authorized Waived, original terminal clock disposition, independent acceptance/waiver and custody. M31 effect settlement or accepted custody is independently required. E331/E281/E319/caller cancellation cannot fabricate E274/E276 or discharge custody.

Preserve the existing handoff's distinct untimed local-only arm: when the original frozen Quoin record positively proves no request was ever sent and the plan/adapter admission fence prevents all later issuance, that owning never-sent proof can settle the local intent without inventing an M68 request, deadline or native receipt. The native dual-index final_nonadmission requirement above applies to an original request that could have reached M68. Missing or uncertain dispatch cannot select the local-only arm, and either arm still requires the separate applicable effect/custody proof.

Final compare preserves the first candidate, unchanged scope and original request identities, verifies complete owning M68/M31 proofs and publishes one original E283 only on Superseded finalization. Lost reply returns that decision/outbox. Late original adverse evidence remains old-scope history without reopening, successor credit or another decision. A Failed result that already won Rejected remains terminal truth; qualify withdrawal without inventing a Rejected retirement transition. All protected lookup/currentness/final-nonapplication fences are owner interface obligations, not claims that production adapters already implement them.
