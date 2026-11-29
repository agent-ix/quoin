# Assurance workflows

These workflows use project-owned contracts and synthetic or independently
authored rule sets. They do not distribute or claim compatibility with an
external assurance-argument format.

## 1. Evaluate applicability

Quire evaluates a versioned module-supplied ClauseSet. Applicability has three
outcomes: `binding`, `not_binding`, and `unresolved`. An omitted context value
therefore cannot silently become false.

```bash
quire clauses evaluate \
  --module ./modules/widget \
  --authority example.invalid \
  --set widget-rules \
  --version 1.0.0 \
  --context product=widget \
  --format json > binding.json
```

The report binds the exact ClauseSet version. Use `quire
clauses diff` to review changes between exact versions.

## 2. Account for discharge

Create a JSON array of facts. A direct fact cites evidence; a disposition
records an authorized decision. Both carry an attestation and expiry.

```json
[
  {
    "kind": "direct",
    "clauseId": "SYN-001",
    "evidenceRefs": ["evidence://run/one"],
    "attestation": {
      "attestedBy": "reviewer-1",
      "authority": "release reviewer",
      "attestedAt": "2026-08-01T00:00:00Z",
      "expiresAt": "2026-09-01T00:00:00Z"
    }
  }
]
```

```bash
quoin discharge --binding binding.json --facts discharge-facts.json \
  --as-of 2026-08-28T00:00:00Z --json > discharge.json
```

Every binding clause appears exactly once as direct, disposition, or open.
Unresolved applicability remains separate, expired facts reopen their clauses,
and no aggregate score is emitted.

## 3. Render an authored argument

After explicitly installing the private engineering-assurance module from an
authorized checkout, author an `AssuranceArgument` document under `spec/`.
The top claim, reasoning, sufficiency criteria, assumptions, participants,
authority, independence, challenges, and expiries are authored facts; Quoin
does not invent them. The public default installer never fetches this module.

Each criterion needs a decision whose `decidedBy` participant and `authority`
exactly match the authored participant:

```json
[
  {
    "reasoningId": "ARG-1",
    "criterion": "Every binding synthetic clause has a current disposition.",
    "state": "satisfied",
    "evidenceRefs": ["evidence://discharge/widget-1"],
    "decidedBy": "reviewer-1",
    "authority": "may accept or reject this release",
    "decidedAt": "2026-08-01T00:00:00Z",
    "expiresAt": "2026-09-01T00:00:00Z"
  }
]
```

```bash
quoin assurance --repo . --argument AA-001 \
  --decisions sufficiency-decisions.json \
  --discharge discharge.json \
  --as-of 2026-08-28T00:00:00Z
```

The argument's `top_claim.status` is required: `open`, `supported`,
`challenged` or `rejected`, and a `supported` claim lists `evidence_refs`. An
authored `challenged` or `rejected` claim stays open.

Missing, open, future, or expired decisions remain open. An assumption supports
the claim only when it is `confirmed` and its review is not due. A `resolved`
or `accepted` challenge is closed only when it names a `resolution_ref` that the
`--evidence` index records as resolved. Other challenges, open binding clauses,
and unresolved applicability also keep the top claim open.

`quoin assurance --formalization-records records.json` accepts a top-level
array of Contract IR FR-071 coverage-state records. It joins each record to
Quire's `(source, document, id)` identity and shows gaps separately from
formalization evidence; those records do not change matrix coverage.
The consumer can validate an address that is present, including its FR-012
source identity and revision. For `unknown` and `unavailable`, determining
whether an omitted address corresponds to a clause requires the selected
package's clause inventory, which this consumer input does not include; Quoin
preserves the producer's address presence as a closed-in-ticket limitation.
An FR-071 `proved` state without an evidence envelope, or with an envelope
that carries validation errors, is preserved as a gap and receives no credit.

## 4. Publish immutable evidence

`record-experiment` accepts `experiment-record-v1`; `record-operational`
accepts `operational-evidence-record-v1`. Both require the same closed producer
provenance tuple:

```json
{
  "schemaVersion": "producer-provenance-v1",
  "identity": "example.invalid/synthetic-runner",
  "version": "1.2.3",
  "capabilities": ["synthetic-experiment-v1"],
  "artifacts": [
    {
      "name": "raw-result.json"
    }
  ]
}
```

The writer validates the complete input, assigns a random UUID `recordId` (or accepts the one the record was given),
and atomically publishes under `spec/evidence/experiments/` or
`spec/evidence/operational/`. Repeating identical input is idempotent. Different
bytes at an existing immutable path are reported and never overwritten.

The producer tuple applies to measurement collections and these two new record
kinds. Existing FR-030 run records remain unchanged; changing that contract
requires a separately versioned decision and migration.
