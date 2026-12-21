---
title: Record a checked Lean proof
type: how-to
description: Trace a Lean theorem, sign its proof check in CI, and review the retained evidence.
---

# Record a checked Lean proof

Record which Lean theorem formalizes a criterion and whether its proof passed. Quoin checks the theorem and exports its compiler bindings. Quire resolves the link. A signed observation from a trusted CI workflow lets Quoin retain the proof as evidence.

## Before you start

Copy the [Lake example](examples/lean-proofs/) into a dedicated Git repository root and commit its files. Run the commands from that clean checkout. Set `GITHUB_REPOSITORY` to the GitHub `owner/name` for that repository.

The working release set uses Quoin 0.43.0, Quire CLI 0.57.0 (engine 0.69.0), `leanprover/lean4:v4.36.0` and Engineering Assurance `v0.14.1` or later. The example's Lake manifest pins `ix-trace-lean` v0.1.0 by commit.

Set `ISO_MODULE` and `PROCESS_MODULE` to the unpacked `@agent-ix/spec-artifacts-iso` 0.30.0 and `@agent-ix/spec-artifacts-process` 0.42.0 directories. Set `LEAN_DIR` to the extracted Lean distribution. Set `PROOF_ARTIFACTS` to an existing absolute directory outside the checkout.

Process 0.42.0 supports native Lean bindings. A module with the retired Lean comment marker, such as Process 0.40.0, triggers a dropped declaration that blocks proof intake.

## Check and trace the theorem

Add the native attribute to the Lean theorem with the authored criterion ID.

```lean
import IxTraceLean

namespace Demo
@[formalizes "FR-001-AC-1"]
theorem reverse_empty : List.reverse ([] : List Nat) = [] := rfl
end Demo
```

The committed `proof-modules.json` selects the Lake module `Proof`. Check the proof and pass the compiler manifest from Quoin's report to Quire.

```bash
quoin observe lean-proofs --repo . --modules proof-modules.json \
  --toolchain-dir "$LEAN_DIR" > "$PROOF_ARTIFACTS/lean-proof-observation.json"

jq '.manifest' "$PROOF_ARTIFACTS/lean-proof-observation.json" \
  > "$PROOF_ARTIFACTS/lean-bindings.json"

quire trace --repo "$GITHUB_REPOSITORY=$PWD" \
  --module "$ISO_MODULE" --module "$PROCESS_MODULE" \
  --lean-traces "$PROOF_ARTIFACTS/lean-bindings.json" --id FR-001-AC-1 --json
```

A successful check reports `checked` for `Demo.reverse_empty`, and the trace resolves `FR-001-AC-1` to that theorem in `Proof.lean`. These local results are unsigned.

A complete report with a rejected or unavailable result exits with status 1. You can retain that report and its diagnostics. A failure to build and export the selected modules produces an error and leaves no admissible report to sign.

## Sign the proof in CI

Use an enabled GitHub Actions workflow enrolled as an `execution_observer` on this repository's protected base branch. The run must match the workflow, event and ref in that enrollment. Set the signing job's `id-token` and `attestations` permissions to `write`.

Run the same `quoin observe lean-proofs` command in that job on the committed example, writing the report to `$RUNNER_TEMP`. Sign the report that the job produced with the following inputs to `actions/attest`.

```bash
cd "$RUNNER_TEMP"
sha256sum lean-proof-observation.json > lean-proof-subjects.sha256
```

- `subject-checksums` points to the generated checksum file.
- `predicate-type` is `application/vnd.agent-ix.execution-observation.v1+json`.
- `predicate` is `{"version":1,"kind":"quoin.lean-proof-observation/v2"}`.

Save the action's bundle as `observation.sigstore.json` and keep it with the report as CI artifacts. [Enroll an execution observer](how-to-record-ci-observations.md#name-the-trusted-workflow)

## Retain and view the result

Check out the same commit and fetch the protected base branch so Engineering Assurance can read its enrolled identities. Sign in with `gh` using an account that can read the run and protected branch in the signing repository. Put the CI report and its matching bundle in `PROOF_ARTIFACTS`. Set `EA` to the absolute path of the Engineering Assurance executable.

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

After signed intake succeeds, the view lists `Demo.reverse_empty` as `checked` for `FR-001-AC-1`. It presents rejected and unavailable checks with their reasons.
