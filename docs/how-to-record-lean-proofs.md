---
title: Record a checked Lean proof
type: how-to
description: Trace a Lean theorem, sign its proof check in CI, and review the retained evidence.
---

# Record a checked Lean proof

Record which Lean theorem formalizes a criterion and whether its proof passed. Quire resolves the link. Quoin checks the selected theorem in CI and verifies the signed observation before retaining it.

## Before you start

Copy the [Lake example](examples/lean-proofs/) into a new repository root and commit its files. Run the commands from that root.

Use `leanprover/lean4:v4.36.0`, Engineering Assurance `v0.14.1` or later, and Quire `v0.55.0` with engine `v0.66.1` or later. Install a Quoin release that exposes `observe lean-proofs`.

Set `ISO_MODULE` and `PROCESS_MODULE` to the installed ISO and process module directories. Use the process module `v0.40.0` or later, which declares the Lean `formalizes` marker.

## Trace the theorem

1. Resolve the criterion's theorem link with Quire.

```bash
quire --version
quoin --version
quire trace --scope . --module "$ISO_MODULE" --module "$PROCESS_MODULE" \
  --id FR-001-AC-1 --format json
```

The `formalizes` result names `Demo.reverse_empty` in `Proof.lean`. The committed `proof-selection.json` pairs its symbol ID `lean:Proof.lean::Demo.reverse_empty` with the criterion's source, document, and ID.

## Check and sign the proof in CI

2. Set `LEAN_DIR` to the extracted Lean distribution in CI. Write the report to the runner's temporary directory.

```bash
quoin observe lean-proofs --repo . --selection proof-selection.json \
  --toolchain-dir "$LEAN_DIR" > "$RUNNER_TEMP/lean-proof-observation.json"
```

A report with a rejected or unavailable result still contains complete JSON and exits with status 1. Preserve that JSON if you want to retain the diagnostic.

Use a GitHub Actions workflow enrolled as an `execution_observer` on the protected base branch. Set the signing job's `id-token` and `attestations` permissions to `write`. Sign the report with the following inputs to `actions/attest`.

```bash
cd "$RUNNER_TEMP"
sha256sum lean-proof-observation.json > lean-proof-subjects.sha256
```

- `subject-checksums` points to the generated checksum file.
- `predicate-type` is `application/vnd.agent-ix.execution-observation.v1+json`.
- `predicate` is `{"version":1,"kind":"quoin.lean-proof-observation/v1"}`.

Save the action's bundle as `observation.sigstore.json` and keep it with the report as CI artifacts. [Enroll an execution observer](how-to-record-ci-observations.md#name-the-trusted-workflow)

## Retain and view the result

3. Check out the same commit. Set `PROOF_ARTIFACTS` to the directory outside the checkout that contains the report and its bundle. Set `EA` to the absolute path of the Engineering Assurance executable.

Set `GITHUB_REPOSITORY` to the signing repository's `owner/name`.

```bash
quoin evidence record-lean-proofs --repo . --module "$ISO_MODULE" --module "$PROCESS_MODULE" \
  --github-repository "$GITHUB_REPOSITORY" --base-branch main \
  --engineering-assurance "$EA" \
  --input "$PROOF_ARTIFACTS/lean-proof-observation.json" \
  --bundle "$PROOF_ARTIFACTS/observation.sigstore.json"

quoin evidence lean-proofs --repo . --module "$ISO_MODULE" --module "$PROCESS_MODULE" \
  --github-repository "$GITHUB_REPOSITORY" --base-branch main \
  --engineering-assurance "$EA" --json
```

## Result

For the example, the view lists `Demo.reverse_empty` as `checked` for `FR-001-AC-1`. It presents rejected and unavailable checks with their reasons.
