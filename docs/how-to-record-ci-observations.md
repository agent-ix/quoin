---
title: Record what a CI job ran
type: how-to
description: Observe documentation examples in CI, sign the observation and use it in the test matrix.
---

# Record what a CI job ran

Have a CI job record the documentation examples it ran, sign that record, and use it as evidence for criteria with the verification method `Test`.

## Before you start

You need:

- A Rust repository in a GitHub organization, with requirements under `spec/` and a suite registry in `spec/evidence/suites.md`.
- Quoin on the CI runner and on your machine.
- Engineering Assurance with the `execution-observation-verify` command. Check `engineering-assurance --help`.
- `gh`, signed in to an account that can read the run and organization membership.
- An allowed-signers file of the organization owners.
- A [trust decision](how-to-record-inspections-and-waivers.md#decide-what-to-rely-on) for the use `qualify-doctest-act`, committed with an owner's signature before the CI run. Its `name` is `cargo` and its `version` is the line `cargo --version` prints on the runner.

Follow these steps:

1. Name the trusted workflow.
2. Observe the run.
3. Sign the observation.
4. Use it in the matrix.

## Name the trusted workflow

Commit this to `main` as `.engineering-assurance/workflow-identities.json`, with your repository:

```json
{
  "protocol": "engineering-assurance.workflow-identities/v1",
  "identities": [
    {
      "role": "execution_observer",
      "issuer": "https://token.actions.githubusercontent.com",
      "repository": "example/sensor",
      "workflow_path": ".github/workflows/evidence-observation.yml",
      "ref": "refs/heads/main"
    }
  ]
}
```

The workflow must have that path, run on `main`, and start by `push` or `workflow_dispatch`. The person who started the run must be an active organization owner.

## Observe the run

In the job, `quoin observe` runs the command and adds what it saw to a journal:

```sh
mkdir -p build
quoin observe doctest --journal build/journal.json -- cargo test --doc
```

Use only package, feature, target and build-mode options with `cargo test --doc`, and no arguments after a second `--`. To record another step of the job, use `observe exec`:

```sh
quoin observe exec --journal build/journal.json \
  --id format --procedure format-check -- cargo fmt --check
```

Both exit nonzero when the command fails. A program that Quoin cannot identify is recorded as an error.

Record the run in the evidence store. `build/results.json` lists each example with the criteria it covers:

```json
{"entries": [{"symbol": "sensor::alarm", "outcome": "pass", "traceIds": ["FR-001-AC-1"]}]}
```

```sh
quoin evidence record --suite SUITE-001 --kind Unit \
  --tool "cargo $(cargo --version | cut -d' ' -f2)" \
  --results build/results.json
```

Then write the observation and the checksums of the files it covers. `--subject` is relative to `spec/evidence`:

```sh
quoin observe seal --journal build/journal.json --job evidence \
  --target '{"source":"acceptance-criterion","document":"spec/functional/FR-001-alarm.md","id":"FR-001-AC-1","origin":"authored-row"}' \
  --subject "runs/SUITE-001/<run file>.json" \
  --out build/observation.json \
  --checksums build/subjects.sha256
```

Repeat `--target` for each criterion the job is asked to cover. `--job` must be the name of the CI job.

## Sign the observation

Give the job `id-token: write` and `attestations: write`, attest the files, and keep the bundle and the run record as artifacts. This workflow step is untested:

```yaml
- uses: actions/attest@v2
  id: attest
  with:
    predicate-type: application/vnd.agent-ix.execution-observation.v1+json
    predicate-path: build/observation.json
    subject-checksums: build/subjects.sha256
- uses: actions/upload-artifact@v4
  with:
    name: observation
    path: |
      ${{ steps.attest.outputs.bundle-path }}
      spec/evidence/runs/
```

## Use it in the matrix

Check out the commit the job ran on. Copy the run record from the artifact to the same path under `spec/evidence/` and the bundle to `build/bundle.json`. Do not commit them first: the matrix compares the signed commit with the checked-out one.

Save this as `build/run-observation.json`. `record` is the run's path under `spec/evidence`:

```json
{
  "protocol": "quoin.analysis-run-observation/v2",
  "record": "runs/SUITE-001/<run file>.json",
  "ci_observation": "bundle.json"
}
```

```sh
quoin matrix --repo . \
  --run-observation build/run-observation.json \
  --engineering-assurance "$(command -v engineering-assurance)" \
  --allowed-signers "$HOME/allowed_signers" \
  --github-repository example/sensor \
  --json |
  jq '.requirements[].criteria[] | {id, evidence: .analysis_evidence}'
```

## Result

A criterion whose example ran and passed reads `qualified-record`. A criterion that is not counted has a `cause` and a `detail`. An empty list means the observation was not admitted: check the verifier command, the `gh` sign-in and the workflow identity.

The observation itself proves nothing until it is signed and verified.
