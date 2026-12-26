---
type: how-to
description: Prepare and retain verification and change-assurance evidence for a software release review.
---

# Prepare verification records for a release review

Use Quoin v0.47.0 to maintain the requirements, test evidence, and change-assurance
records that a release reviewer will inspect. Run the commands from the project
root with the modules used by the project's specification.

1. Review the requirements and their trace-linked results with
   `quoin matrix --repo .`. Review evidence findings with
   `quoin evidence audit --repo .`. A check that is not evaluated is open; see
   [Inspect tests for mocks](how-to-inspect-tests-for-mocks.md).
2. Retain the [dependency scan results](how-to-record-dependency-scans.md),
   including the software bill of materials and any license-policy findings.
3. [Write the change-assurance record](how-to-write-a-change-record.md) for the
   revision and commit it. Keep approval and release-verification evidence from
   Engineering Assurance with the release inputs.
4. When the release depends on settings of an ERP, SaaS or other vendor system,
   [record them as a baseline](how-to-record-outside-configuration.md).
5. [Export the release test result](how-to-capture-release-evidence.md) from the
   retained run, matrix, and provenance bundle.

The [synthetic example](examples/regulated-baseline/README.md) exercises Quoin
evidence retention, audit, and release-history input preparation. Dossier
provides the risk, anomaly, SOUP, and document-review steps. See the
[v0.47.0 migration note](release-notes/v0.47.0.md) for the corresponding routes.
