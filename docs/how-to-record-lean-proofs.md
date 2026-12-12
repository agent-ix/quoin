---
title: Record a checked Lean proof
type: how-to
description: Trace a Lean theorem, sign its proof check in CI, and review the retained evidence.
---

# Record a checked Lean proof

Record which Lean theorem formalizes a criterion and whether its proof passed. Quire resolves the link. Quoin checks the selected theorem in CI and verifies the signed observation before retaining it.

## Before you start

Copy the [Lake example](examples/lean-proofs/) into a new repository root and commit its files. Run the commands from that root.

Use `leanprover/lean4:v4.36.0`, Engineering Assurance `v0.14.1` or later, and a Quoin release that supports `observe lean-proofs --modules`. The example's Lake manifest pins `ix-trace-lean` v0.1.0 by commit.

Set `ISO_MODULE` and `PROCESS_MODULE` to the directories for the example's criterion model. Use `spec-artifacts-iso` v0.29.0 and `spec-artifacts-process` v0.39.0, the versions in Quoin's default catalog.

Process v0.40.0 declares a legacy Lean comment marker. Quire's native binding engine reports it as a dropped declaration, which blocks proof intake.

## Trace the theorem

Add the native attribute to the Lean theorem with the authored criterion ID.

```lean
import IxTraceLean

namespace Demo
@[formalizes "FR-001-AC-1"]
theorem reverse_empty : List.reverse ([] : List Nat) = [] := rfl
end Demo
```

The committed `proof-modules.json` selects the Lake module `Proof`. The compiler supplies the bindings from that module, and Quire resolves the authored IDs against the criterion corpus during intake.

## Check and sign the proof in CI

Set `LEAN_DIR` to the extracted Lean distribution in CI. Write the report to the runner's temporary directory.

```bash
quoin observe lean-proofs --repo . --modules proof-modules.json \
  --toolchain-dir "$LEAN_DIR" > "$RUNNER_TEMP/lean-proof-observation.json"
```

A complete report with a rejected or unavailable result exits with status 1. You can retain that report and its diagnostics. A failure to build and export the selected modules produces an error and leaves no admissible report to sign.

Use a GitHub Actions workflow enrolled as an `execution_observer` on the protected base branch. Set the signing job's `id-token` and `attestations` permissions to `write`. Sign the report with the following inputs to `actions/attest`.

```bash
cd "$RUNNER_TEMP"
sha256sum lean-proof-observation.json > lean-proof-subjects.sha256
```

- `subject-checksums` points to the generated checksum file.
- `predicate-type` is `application/vnd.agent-ix.execution-observation.v1+json`.
- `predicate` is `{"version":1,"kind":"quoin.lean-proof-observation/v2"}`.

Save the action's bundle as `observation.sigstore.json` and keep it with the report as CI artifacts. [Enroll an execution observer](how-to-record-ci-observations.md#name-the-trusted-workflow)

## Retain and view the result

Check out the same commit. Set `PROOF_ARTIFACTS` to the directory outside the checkout that contains the report and its bundle. Set `EA` to the absolute path of the Engineering Assurance executable.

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
