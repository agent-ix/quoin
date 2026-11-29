---
id: FR-047
title: "Authored assurance arguments and explicit sufficiency decisions"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-040"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-046"
    type: "requires"
---

# FR-047: Authored assurance arguments and explicit sufficiency decisions

## Description

Quoin SHALL render the module-owned `AssuranceArgument` contract without
manufacturing, narrowing, or rewriting its top claim. Each authored
sufficiency criterion becomes supported only through a current decision that
names the decision maker, authority, and
evidence references.

Assumptions, participants, authority, independence, challenges, accepted
risks, and expiries SHALL remain visible as separate facts. Missing decisions,
open, invalid or overdue assumptions, unresolved challenges, and expired
decisions SHALL keep the top claim open. The view SHALL NOT emit an aggregate
score. When the caller supplies `--gsn`, the authored argument is exported by
[FR-234](./FR-234-gsn-model-export.md); when the caller supplies `--sacm`, it
is exported as SACM XMI by [FR-226](./FR-226-sacm-export.md).

The top claim MAY cite evidence references. A claim that cites none, cites a
reference the caller's evidence index does not resolve, or cites evidence the
evidence index records as stale or vacuous (the auditor's own
states, `quoin_finding_types::FindingKind`) SHALL keep the top claim open,
with one reason per failing reference, in authored order, naming the
reference and which condition failed.

The top claim SHALL carry the module contract's `status`, one of `open`,
`supported`, `challenged` or `rejected`, and a `supported` claim SHALL list
`evidence_refs`. The authored status never makes the view supported: `open` and
`supported` leave the verdict to the evaluation above. An authored `challenged`
or `rejected` claim SHALL keep the view's top claim open, with a reason naming
the authored status.

The module schema is authoritative for the argument's shape, with one
exception: `top_claim.evidence_refs` items are not yet checked for the `ix://`
prefix the schema requires. An assumption status is `open`, `confirmed` or
`invalid`. A challenge has `id`, `target`,
`statement`, `status` (`open`, `resolved` or `accepted`), `owner` and an optional
`resolution_ref`, an `ix://` reference, and no other field. A relationship type
is `supports` or `references`. `top_claim.evidence_refs`, when present, is a
non-empty list of unique references. A `resolved` or `accepted` challenge is
resolved in the view only when it names a `resolution_ref` that the caller's
evidence index records as resolved; a missing, stale or vacuous one keeps the
challenge open with a reason naming that condition. The Markdown view names each
challenge's declared status and resolution reference.

## Inputs

An operation that renders an already-built discharge report document
(`render_discharge`, `build_authored_argument`) takes the store or `--repo`, the
engineering-assurance flags and the installed module set as explicit inputs, so
FR-211 can re-run evidence resolution and approval verification. Without them a
clause that needs either is open with a stated reason and is never reported as
verified.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-047-AC-1 | The view preserves the authored claim, subject, owner, participants, authority, and independence, and emits no score. | Test |
| FR-047-AC-2 | A criterion without an explicit sufficiency decision remains open even when evidence references exist elsewhere. | Test |
| FR-047-AC-3 | Expired or future decisions and confirmed assumptions whose review is due reopen their branch and the top claim. | Test |
| FR-047-AC-4 | A `resolved` or `accepted` challenge whose `resolution_ref` the evidence index records as resolved is resolved in the view; when `open`, without a reference, or with a missing, stale or vacuous one, it stays open. | Test |
| FR-047-AC-5 | The closed authored contract, decision shape, uniqueness, and timestamps are validated before rendering. | Test |
| FR-047-AC-6 | Markdown and JSON preserve every open reason and render unchanged input deterministically. | Test |
| FR-047-AC-7 | An authored instant naming a day, hour, minute or second that does not exist is refused, rather than rolled forward into a different instant that then decides a reported status. | Test |
| FR-047-AC-8 | The top claim is reported unbacked — kept open, with a stated reason — when it has no evidence references, when a cited reference does not resolve in the caller's evidence index, or when a cited reference is recorded stale or vacuous; every failing reference is reported, and an evidence index naming one reference twice is refused. | Test |
| FR-047-AC-9 | When an authored challenge's current view status is open, `--gsn` exports it as a `counter_claim` node connected to its target by a `challenges` edge, never as a context node; the top claim remains open. | Test |
| FR-047-AC-10 | When an authored challenge is open, SACM retains its counter-claim Claim and either its counter inference or its unmapped strategy-target diagnostic as specified by [FR-226](./FR-226-sacm-export.md). The top claim remains open with or without signed acceptance metadata. | Test |
| FR-047-AC-11 | An argument whose `top_claim.status` is `open`, `challenged`, `rejected`, or `supported` with at least one evidence reference parses and keeps that status; a missing or other status, and a `supported` claim with no evidence reference, are refused. | Test |
| FR-047-AC-12 | With every criterion decided and every reference resolved, an authored `challenged` or `rejected` top claim is reported open with a reason naming that status; `open` and `supported` are reported supported. | Test |
| FR-047-AC-13 | The assumption statuses `open`, `confirmed`, `invalid`, the challenge statuses `open`, `resolved`, `accepted`, an optional `ix://` `resolution_ref`, and the relationship types `supports`, `references` parse; any other status or relationship type, a non-`ix://` or null `resolution_ref`, and any other challenge field are refused. | Test |
| FR-047-AC-14 | A `top_claim.evidence_refs` that is empty or repeats a reference is refused. | Test |
| FR-047-AC-15 | Each Markdown challenge line names the declared status, and the resolution reference when there is one. | Test |

## Constraints

- A test result or coverage result is evidence, not a sufficiency decision.
- The evaluator reads no wall clock; callers provide the `asOf` instant.

An instant is validated in full, not merely matched for shape. `Date.parse` does
not reject an impossible value — it rolls it, so `2026-02-30T00:00:00Z` becomes
March 2 and `T24:00:00Z` becomes the following day. The parsed number is then
compared against `asOf` to decide whether an assumption is due for review or a
decision has expired, which makes a date nobody can have meant into a
reported status rather than into an error (`agent-ix/quoin#436`). The strict
reader is shared with the measurement surfaces rather than written a third time.
- The authored contract remains owned by the separately installed private
  engineering-assurance module.
- No external argument notation is emitted by default. GSN and SACM exports are produced only through the explicit `--gsn` and `--sacm` options specified by [FR-234](./FR-234-gsn-model-export.md) and [FR-226](./FR-226-sacm-export.md).
- The evaluator resolves no evidence itself. The caller states what the
  evidence store found for each reference (an evidence index, the same shape
  `asOf` and the clause discharge report already arrive as); a reference named
  in the index but cited by neither the claim nor a challenge, and vice versa,
  is ordinary and decides nothing on its own. `quoin assurance --argument` takes the index
  from `--evidence <path>`; without it every cited reference is unresolved.
- With `--gsn`, an unbacked top claim SHALL be exported as an open goal with
  its reason, as specified by [FR-234](./FR-234-gsn-model-export.md).

## Dependencies

- FR-040 supplies the existing read-only view and CLI surface.
- FR-046 supplies clause discharge populations when an argument cites them.
