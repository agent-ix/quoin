---
title: Record what a CI job ran
type: how-to
description: Observe documentation examples in CI, sign the observation and use it in the test matrix.
---

# Record what a CI job ran

Have a CI job record the documentation examples it ran, sign that record, and use it as evidence for criteria with the verification method `Test`.

Quoin verifies observations with `engineering-assurance execution-observation-verify` and an engineering-assurance release that supports the `source_ref_prefix` form of the `execution_observer` entry (0.13.0 and later). The Quoin commands on this page are in Quoin 0.40.0 and later.

## Before you start

You need:

- A Rust repository in a GitHub organization, with requirements under `spec/` and a suite registry in `spec/evidence/suites.md`.
- Quoin on the CI runner and on your machine.
- To use the observation in the matrix, Engineering Assurance 0.13.0 or later, which has `execution-observation-verify` and the `source_ref_prefix` form of the `execution_observer` entry.
- `gh`, signed in to an account that can read the run and organization membership.
- `.engineering-assurance/allowed_signers` on the default branch, listing the organization owners. The file must be added (by `engineering-assurance release-setup`, merged through a PR) before Inspections verify.
- A [trust decision](how-to-record-inspections-and-waivers.md#decide-what-to-rely-on) for the use `qualify-doctest-act`, committed with an owner's signature before the CI run. Its `name` is `cargo` and its `version` is the line `cargo --version` prints on the runner.

Follow these steps:

1. Name the trusted workflow.
2. Observe the run.
3. Sign the observation.
4. Use it in the matrix.

## Name the trusted workflow

The trusted workflow is named in `.engineering-assurance/workflow-identities.json` with the role `execution_observer`. A release older than 0.12.1 refuses the whole file when it contains the role, including the identities your release and receipt workflows use.

The entry names your repository, the workflow `.github/workflows/evidence-observation.yml` and the tag form: the event `push` and the ref prefix `refs/tags/v`:

```json
{"role": "execution_observer", "issuer": "https://token.actions.githubusercontent.com", "repository": "example/sensor", "workflow_path": ".github/workflows/evidence-observation.yml", "event": "push", "source_ref_prefix": "refs/tags/v"}
```

The workflow runs on a `v*` tag push only. The person who pushed the tag must be an active organization owner.

## Observe the run

In the job, `quoin observe` runs the command and adds what it saw to a journal:

```sh
mkdir -p build
quoin observe doctest --journal build/journal.json -- cargo test --doc
```

An observed doctest counts only when the command is `cargo test --doc` (a `+toolchain` selector is allowed) with no flags other than these:

- `--all-features`, `--no-default-features`, `--features`, `-F`
- `--workspace`, `--package`, `-p`, `--exclude`
- `--manifest-path`, `--target-dir`, `--profile`, `--release`
- `--jobs`, `-j`, `--no-fail-fast`
- `--locked`, `--offline`, `--frozen`

`--target`, `--lib`, any other flag and anything after `--` refuse the act. So does any of these in the environment:

- A compiler or rustdoc replacement: `RUSTC`, `RUSTC_WRAPPER` (including `sccache`), `RUSTC_WORKSPACE_WRAPPER`, `CARGO_BUILD_RUSTC`, `CARGO_BUILD_RUSTC_WRAPPER`, `CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER`, `RUSTDOC` or `CARGO_BUILD_RUSTDOC`.
- `RUSTDOCFLAGS` (or another variable ending in it) set to anything but `-D warnings`.
- A target runner, `CARGO_TARGET_<triple>_RUNNER`.
- `RUST_TEST_NOCAPTURE` set to anything but `0`.

To record another step of the job, use `observe exec`:

```sh
quoin observe exec --journal build/journal.json \
  --id format --procedure format-check -- cargo fmt --check
```

Both exit nonzero when the command fails. A program that Quoin cannot identify is recorded as an error.

Record the run in the evidence store. `build/results.json` lists each example with the criteria it covers. `symbol` must be exactly the name libtest prints, without a trailing ` - compile fail`, ` - compile` or ` - should panic`:

```json
{"entries": [{"symbol": "src/lib.rs - alarm (line 5)", "outcome": "pass", "traceIds": ["FR-001-AC-1"]}]}
```

```sh
quoin evidence record --suite SUITE-001 --kind Unit \
  --tool "cargo $(cargo --version | cut -d' ' -f2)" \
  --results build/results.json
```

`quoin observe results` writes the results from the journal. An example names the criteria it covers in a hidden line inside its code block, which rustdoc compiles as a comment:

```rust
/// ```
/// # // trace: FR-001-AC-1, FR-001-AC-2
/// assert!(true);
/// ```
```

```sh
quoin observe results --journal build/journal.json --root . --out build/results.json
```

Then write the observation and the checksums of the files it covers. `seal` resolves the criteria in `build/results.json` against the repository's selected targets; an id that no row states, or that several rows state, refuses the seal, and so do results that name no criterion. `--subject` is relative to `spec/evidence`:

```sh
quoin observe seal --journal build/journal.json --job evidence \
  --results build/results.json --repo . \
  --subject "runs/SUITE-001/<run file>.json" \
  --out build/observation.json \
  --checksums build/subjects.sha256
```

`--job` must be the name of the CI job.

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

Inspections and waivers are verified against `.engineering-assurance/allowed_signers` as the protected default branch holds it. Pass `--allowed-signers-from-base-branch` (not `--allowed-signers`): Quoin asks GitHub for the protected default branch's commit, which must be present in the checkout, and reads the file from that commit. The checkout, a pull request branch and the observed commit cannot add a key.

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
  --allowed-signers-from-base-branch \
  --github-repository example/sensor \
  --json |
  jq '.requirements[].criteria[] | {id, evidence: .analysis_evidence}'
```

## Result

A criterion whose example ran and passed reads `qualified-record`. A criterion that is not counted has a `cause` and a `detail`. An empty list means the observation was not admitted: check the verifier command, the `gh` sign-in and the workflow identity.

The observation itself proves nothing until it is signed and verified.
