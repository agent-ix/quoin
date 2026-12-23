---
type: how-to
description: Record a synthetic verification run and prepare its change-assurance history.
---

# Record a synthetic verification run

The fixture contains a fictional desk sensor requirement, fabricated test
output, a software bill of materials, and a change-assurance record. Use
Quoin v0.47.0 and Engineering Assurance from a temporary project. Run these
commands from the Quoin repository root to set it up.

```sh
example_dir=$(mktemp -d)
cp -R docs/examples/regulated-baseline/project "$example_dir/project"
cd "$example_dir/project"
export IX_HOME="$example_dir/ix"

git init
quoin module ensure-defaults
git add .
git commit -m "Add synthetic verification inputs"
```

The JUnit file is a fabricated input. These commands record it and inspect how
its trace link appears in the test matrix.

```sh
quoin evidence record --repo . --suite example-checks \
  --tool "sample-runner 1.0.0" --adapter junit \
  --results sample-test-results.xml --timestamp 2026-11-25T00:00:00Z
quoin evidence inspect-mocks --repo . --suite example-checks \
  --timestamp 2026-11-25T00:00:00Z
quoin matrix --repo .
quoin evidence audit --repo .
```

The run records one synthetic passing result. `inspect-mocks` finds its test in
`tests/sensor_status.rs` and reports `tests inspected: 1 of 1`. The matrix shows
`FR-001-AC-1` as `bound`. When the command reports a test as `NOT INSPECTED`,
see [Inspect tests for mocks](../../how-to-inspect-tests-for-mocks.md).

## Prepare the change history

Retain the supplied change-assurance record and commit it:

```sh
quoin change-assurance write-record --repo . --input change-assurance-record.json
git add spec/evidence/change-assurance/records
git commit -m "Add synthetic change-assurance record"
git rev-parse HEAD
```

Copy `release-history-request.template.json` to `release-history-request.json`.
Set `repository` to the absolute project path shown by `pwd`. Set
`baseline_commit` to the full commit id printed above. Submit the request:

```sh
engineering-assurance release-history --request - < release-history-request.json
```

The result names the synthetic record at
`spec/evidence/change-assurance/records/CA-001/1.json`. See the
[release evidence guide](../../how-to-capture-release-evidence.md) for preparing
the test result that accompanies a real release.
