---
title: Capture release evidence
type: how-to
description: Build a release snapshot and export retained test evidence for review.
---

# Capture release evidence

From the project root, combine the release inputs into a snapshot and export a retained test run as an in-toto statement.

## Before you start

You need Quoin, Quire CLI, Engineering Assurance, and:

- A committed Git project with a `spec/soup/` directory.
- A clause-binding report, here `binding.json`.
- A suite registry and a recorded run, for the export.
- A signed execution-provenance file from your release workflow, for the export.

Follow these steps:

1. Write the release history.
2. Write the release snapshot.
3. Declare the suites and record a run.
4. Prepare the export inputs.
5. Export the test result.

## Write the release history

Run `mkdir -p build`, then save this request as `build/release-history-request.json`. Set `repository` to the absolute path of your project and `baseline_commit` to a full commit id. `previous_release_tag` is `null` for a first release.

```json
{
  "protocol": "engineering-assurance.release-history-request/v1",
  "repository": "/path/to/project",
  "baseline_commit": "0123456789abcdef0123456789abcdef01234567",
  "previous_release_tag": null,
  "records_dir": "spec/evidence/change-assurance/records"
}
```

Engineering Assurance writes the history to standard output:

```sh
engineering-assurance release-history --request - \
  < build/release-history-request.json > build/release-history.json
```

## Write the snapshot

```sh
quoin release snapshot \
  --repo . \
  --baseline-commit 0123456789abcdef0123456789abcdef01234567 \
  --history build/release-history.json \
  --binding binding.json \
  --as-of 2026-11-25T00:00:00Z \
  --out build/release-snapshot.json
```

The snapshot records the supplied inputs and the evidence state Quoin reads. The command runs no Git operations and refuses an existing output path.

## Declare the suites and record a run

The export reads `spec/evidence/suites.md`. Suite ids have the form `SUITE-001`:

```markdown
---
id: SR-001
type: SuiteRegistry
title: "Example suite registry"
---

# SR-001: Example suite registry

## Suites

| ID | Name | Command | Tool | Evidence Kind |
|----|------|---------|------|---------------|
| SUITE-001 | Example checks | `make test` | sample-runner | Unit |
```

Record a run of a declared suite. `--tool` takes a tool name and an exact version:

```sh
quoin evidence record --repo . --suite SUITE-001 \
  --tool "sample-runner 1.0.0" --adapter junit \
  --results test-results.xml --timestamp 2026-11-25T00:00:00Z
```

The command writes the run under `spec/evidence/runs/SUITE-001/`.

## Prepare the export inputs

The subject file lists the released files. Each entry has a name, a SHA-256 digest and the full commit id as `annotations.revision`:

```json
[
  {
    "name": "app.tar.gz",
    "digest": {"sha256": "<64 hex characters>"},
    "annotations": {"revision": "<full commit id>"}
  }
]
```

The execution-provenance file is a Sigstore bundle in JSON. Your release workflow writes it when it attests the released files. The `actions/attest` GitHub action is one possible producer; this route is untested. The signed in-toto statement has these parts:

- `subject`: the same names and digests as the subject file.
- `predicateType`: `application/vnd.agent-ix.execution-provenance.v2+json`.
- `predicate`: the object below.

In the release job, Quoin writes the predicate from the matrix and the run record. `quoin evidence release-provenance` is in no release yet: use Quoin built from main, or the next release. Omit `--record` when the job produced no run:

```sh
quoin matrix --repo . --json > build/matrix.json
quoin evidence release-provenance \
  --matrix build/matrix.json \
  --record "spec/evidence/runs/SUITE-001/<run file>.json" \
  --source-revision "$(git rev-parse HEAD)" \
  --tag v1.0.0 \
  --workflow-run-id 1 --workflow-run-attempt 1 --workflow-name release \
  --evidence-exit-code 0 \
  --predicate-out build/predicate.json
```

Besides the predicate, the command writes `spec/evidence/test-matrix.json` and `spec/evidence/release-provenance.json`.

The predicate has this shape:

```json
{
  "version": 2,
  "sourceRevision": "<full commit id>",
  "suiteDeclarationsSha256": "<SHA-256 of spec/evidence/suites.md>",
  "testMatrix": [
    {
      "id": "FR-001",
      "criteria": [{"id": "FR-001-AC-1", "static_status": "untagged", "method": "Test"}]
    }
  ],
  "runs": [
    {
      "suite": "SUITE-001",
      "recordPath": "runs/SUITE-001/2026-11-25T00~3A00~3A00Z.json",
      "sha256": "<SHA-256 of the run record>"
    }
  ]
}
```

Each criterion in `testMatrix` needs an `id`, a `static_status` and a `method`. At least one criterion must have the method `Test` and not be `retired`. `recordPath` is relative to `spec/evidence/`. A `sha256` of `null` states that the suite produced no run.

Quoin checks the bundle's structure and digests. It does not verify the signature, so verify the bundle's signer before the export.

## Export the test result

```sh
quoin evidence export-test-result \
  --evidence-dir spec/evidence \
  --subject build/subjects.json \
  --execution-provenance build/execution-provenance.dsse.json \
  --output build/test-result.intoto.json
```

The command prints `Exported in-toto Test Result statement to build/test-result.intoto.json`. A missing `suites.md` or an unusable bundle exits 2 with `evidence_provenance_invalid` and writes no file.

## Result

The snapshot is written to the requested path. The export is an unsigned in-toto Test Result statement for the supplied subjects, with a `result` of `PASSED`, `WARNED` or `FAILED`. A criterion whose bound suite has no run in the bundle is listed in `failedTests`.
