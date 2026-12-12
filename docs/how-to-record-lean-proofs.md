---
title: Record a checked Lean proof
type: how-to
description: Trace a Lean theorem, sign its proof check in CI, and review the retained evidence.
---

# Record a checked Lean proof

Record which Lean theorem formalizes a criterion and whether its proof passed. Quire resolves the link. Quoin checks the selected theorem in CI and verifies the signed observation before retaining it.

## Trace the theorem

Copy the [Lake example](examples/lean-proofs/) into a new repository root and commit its files. Run the commands from that root.

Use Lean 4.36.0 and Engineering Assurance 0.14.1 or later. Install Quire 0.55.0 or later and a Quoin release that exposes `observe lean-proofs`.

Set `ISO_MODULE` and `PROCESS_MODULE` to the installed ISO and process module directories. Use the process module release whose manifest declares the Lean `formalizes` marker.

```bash
quire --version
quoin --version
quire trace --scope . --module "$ISO_MODULE" --module "$PROCESS_MODULE" \
  --id FR-001-AC-1 --format json
```

The `formalizes` result names `Demo.reverse_empty` in `Proof.lean`. The committed `proof-selection.json` pairs its symbol ID `lean:Proof.lean::Demo.reverse_empty` with the criterion's source, document, and ID.

## Check and sign the proof in CI

In the consumer CI checkout, set `LEAN_DIR` to the extracted Lean 4.36.0 distribution. Write the report to the runner's temporary directory.

```bash
quoin observe lean-proofs --repo . --selection proof-selection.json \
  --toolchain-dir "$LEAN_DIR" > "$RUNNER_TEMP/lean-proof-observation.json"
```

A report with a rejected or unavailable result still contains complete JSON and exits with status 1. Preserve that JSON if you want to retain the diagnostic.

Use a GitHub Actions workflow enrolled as an `execution_observer` on the protected base branch. Set the signing job's `id-token` and `attestations` permissions to `write`. Sign the report with the following inputs to `actions/attest`.

- Subject name `lean-proof-observation.json` with the SHA-256 of the exact report file.
- Predicate type `application/vnd.agent-ix.execution-observation.v1+json`.
- Predicate value `{"version":1,"kind":"quoin.lean-proof-observation/v1"}`.

Keep the report and the action's bundle together as CI artifacts. [Enroll an execution observer](how-to-record-ci-observations.md#name-the-trusted-workflow)

## Retain and view the result

Check out the same commit. Set `PROOF_ARTIFACTS` to the directory outside the checkout that contains the report and its bundle. Set `EA` to the absolute path of the Engineering Assurance executable.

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

For the example, the view lists `Demo.reverse_empty` as `checked` for `FR-001-AC-1`. It also presents rejected and unavailable checks with their reasons. Proof observations do not change matrix coverage.
