---
type: how-to
description: Retain experiment and operational records in the Quoin evidence store.
---

# Retain experiment and operational evidence

Run Quoin v0.47.0 from the repository that owns the evidence. Use
`quoin evidence record-experiment` for an experiment and
`quoin evidence record-operational` for a standing capability or exercise.

```sh
quoin evidence record-experiment --repo . --input experiment.json
quoin evidence record-operational --repo . --input operational.json
```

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

Dossier uses retained evidence in authored assurance arguments and discharge
reports. See the [v0.47.0 migration note](release-notes/v0.47.0.md).

## Report the role independence of a release

`quoin role-independence` reports who held each role in a release and which
rules of your independence policy are not met or cannot be shown
([FR-299](../spec/functional/FR-299-role-independence-report-command.md)).
Write the `release_roles` record, copy a policy into `spec/`, reference it from
the record with a `references` relationship, and pass each approval trail and
the release history of Engineering Assurance:

```sh
quoin role-independence spec/safety/RELEASE-ROLES-001.md \
  --trail CAR-101.json --release-history release-history.json --strict
```

Add `--json` for the report as JSON. An approval counts only for the newest
revision of its change record stored below `spec/evidence/change-assurance/`,
and only when the release history lists that revision and no higher one. Otherwise
the command gives no report.

The command also gives no report when a document holds record data that it would
not read, such as a row after a blank line or a table with the columns of
`## Roles` elsewhere; the message names the line. Write a pipe in a text as code.

## Show policy questions beside configured access

`quoin policy-analysis access` joins results that you already recorded. For each
question of a generated set it shows the recorded verdict about the policy text,
the approved and the configured decision for each person who holds the role, and
what changed since an earlier point. It runs no analyzer.

```sh
quoin policy-analysis access --request request.json \
  --module modules/spec-objects-governance --module modules/spec-objects-security
```

The verdict and the configured decision are separate statements. A row with a gap
is incomplete, whatever its verdict: for example, the question set no longer
matches the records, or nobody supplied the deployed policy text. You state which
question set the recorded run read; no recorded result proves it. The fields, the
gaps and the fixed limits are in
[FR-279](../spec/functional/FR-279-policy-questions-beside-configured-access.md).
