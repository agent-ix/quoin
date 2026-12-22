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
