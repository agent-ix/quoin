---
title: Capture release evidence
type: how-to
description: Export retained test evidence for a release review.
---

# Capture release evidence

From the project root, use Quoin v0.47.0 to export a retained test run as an in-toto statement.

## Before you start

You need Quoin, a committed Git project, a suite registry, a recorded run,
and a signed execution-provenance file from your release workflow.
Engineering Assurance supplies the optional release-history input. Dossier
assembles the release snapshot from that history. See the
[v0.47.0 migration note](release-notes/v0.47.0.md).

## Prepare release history for a snapshot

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

The run states the Git object ids of its tests and of their requirements. To cover the
product code too, declare what each suite exercises in `spec/evidence/footprints.yaml`:

```yaml
protocol: quoin.evidence-footprint/v1
suites:
  SUITE-001: [src/core, src/main.rs]
```

An entry is a file or a folder in the repository, not a pattern. Record the results
before you change one of these files. Add `--imported` when the results come from
another checkout.

If you mark a test as skipped later, for example with `#[ignore]`, its earlier pass no
longer counts. Quoin 0.53.0 and earlier still count it; with those versions, run the suite
again and record it after you skip a test. Quoin cannot see a skip that only the run decides, such as pytest
`skipif` or Rust `cfg_attr(..., ignore)`. After you add one, run the suite again and
record it.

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

In the release job, Quoin writes the predicate from the matrix and the run record. Omit `--record` when the job produced no run.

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
      "criteria": [{
        "id": "FR-001-AC-1", "static_status": "tagged", "method": "Test",
        "binders": [{"path": "tests/a.rs", "line": 3, "column": 1, "qualified_name": "tests::works", "kind": "test_function"}],
        "test_case_binders": []
      }]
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

Each criterion in `testMatrix` needs an `id`, a `static_status` and a `method`. At least one criterion must have the method `Test` and not be `retired`. `binders` names the tests that carry the criterion's tag at the exported revision. `test_case_binders` names the tests that carry the id of a test case which the criterion names, and is an empty list when there is none. `recordPath` is relative to `spec/evidence/`. A `sha256` of `null` states that the suite produced no run.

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

The export is an unsigned in-toto Test Result statement for the supplied subjects, with a `result` of `PASSED`, `WARNED` or `FAILED`. A criterion whose bound suite has no run in the bundle is listed in `failedTests`.

The export counts a recorded test by the `binders` and `test_case_binders` of the signed `testMatrix`, not by the source in your working tree. A test that carried the tag when it was recorded, and that neither list names, does not count, so its criterion is in `failedTests` when nothing else counts. If the store and the signed matrix do not settle whether the test counts, the criterion is in `warnedTests`. A release signed with Quoin 0.53.0 or earlier has no `test_case_binders`. There, a test that was recorded with the tag and that `binders` does not name is one of these undecided cases. The full rule is in [FR-030](../spec/functional/FR-030-evidence-store.md).
