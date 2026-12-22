---
id: FR-093
title: "Use-specific evidence-producer trust decisions and invalidation"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
---

# FR-093: Use-specific evidence-producer trust decisions and invalidation

## Description

Quoin records why one bounded decision may rely on one evidence-producer use, then makes
changes to the accepted context visible without awarding the producer a global badge.

A decision identifies its intended use, permitted downstream decisions, validation
evidence, accepted limitations, and accountable owner. It preserves accepted and observed
producer, configuration, adapter, validation-corpus, input-contract, and environment
identity. The observed context is explicit: its absence cannot be interpreted as agreement.

Quoin SHALL compute the resulting assessment from the accountable decision and the selected
revalidation triggers. An accepted decision with matching context is accepted (or accepted
with limitations); a selected mismatch is invalidated; no observation is unobserved; an
explicit refusal is not accepted. The same producer can therefore be acceptable for an
advisory review use and unacceptable for automatic release approval.

`quoin evidence trust` transcribes completed JSON into the canonical evidence store. It does
not run or validate the producer. `dossier assurance` renders the assessment as context; the
assessment does not turn any claim into a supported claim.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-093-AC-1 | Quoin identifies each trust decision, intended producer use, permitted downstream decisions, decision owner, and acceptance time. | Test |
| FR-093-AC-2 | Quoin preserves producer, version, configuration, adapter, validation-corpus, input-contract, environment, validation-evidence, and limitation identity without naming a supported analyzer in engine policy. | Test |
| FR-093-AC-3 | When an observed context differs from an accepted context on a selected trigger, Quoin reports the decision as invalidated and names every changed trigger. | Test |
| FR-093-AC-4 | When an accepted decision has no observed context, Quoin reports it as unobserved rather than accepted or rejected. | Test |
| FR-093-AC-5 | Quoin permits two uses of one producer to carry different reliance decisions. | Test |
| FR-093-AC-6 | Quoin stores valid decisions canonically and reports unreadable or invalid stored decisions without hiding the remaining decisions. | Test |
| FR-093-AC-7 | Quoin renders trust assessments as assurance context without altering any claim status. | Test |
| FR-093-AC-8 | A trust decision is append-only under its id: an identical replay is a no-op, and a different decision under an occupied id is refused with `RecordIntegrity` and the stored decision unchanged. A changed judgement is a new decision with a new id. | Test |
| FR-093-AC-9 | For one use, the decision with the latest `decidedAt` governs; a revalidation or revocation is a new decision under a new id. Two distinct decisions for the use that share the latest `decidedAt` leave the use with no governing decision, so no reliance is reported. | Test |
| FR-093-AC-10 | For qualification, a stored decision relies on nothing unless the commit that introduced its exact bytes verifies to an allowed-signers principal (an organization owner). A decision the checked-out commit holds that is missing or edited in the checkout refuses the read, as does a commit admitting no signer that removed or rewrote an admitted decision's bytes the checkout does not hold again. A shallow checkout admits no decision. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-093-CON-1 | Quoin SHALL NOT infer trust from producer name, vendor, version, or absence of a decision. | Design | Inspection |
| FR-093-CON-2 | Quoin SHALL NOT run, certify, approve, or globally qualify a producer. | Design | Inspection |
| FR-093-CON-3 | Quoin SHALL NOT silently convert invalidated or unobserved reliance to accepted reliance. | Design | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) for canonical machine records and [FR-040](./FR-040-assurance-case.md) for the read-only assurance view.
- **Downstream**: profile-selected independent verification and release-policy consumers may use the effective state; absence remains neutral.
