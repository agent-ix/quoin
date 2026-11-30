---
type: how-to
description: Combine retained tool test results into a validation report for review.
---

# Generate a tool validation report

From a project root, combine retained test results into Markdown and JSON files for review.

## Before you start

Install Quoin. Collect the JSON run records produced by the normal test suites for the tools in scope. Keep each record's tool version, environment, test results, validation inputs, and anomaly set.

For Quoin's release suite, run `make evidence` at the release revision. It retains `rust/target/nextest/evidence/normal-suite-record.json` with the evidence-store run and the computed Quoin matrix. Use the selected target directory when `CARGO_TARGET_DIR` is set.

The target requires cargo-nextest, jq, and Quire. It returns the suite's exit status after retaining the evidence. Pass the normal-suite record to `--results` for a release report. Self-test records provide supplemental evidence; a report containing only those records is labeled `self-test subset`.

To retain an existing run immediately after its suite finishes, using the same built Quoin command, set `RUN_RECORD` to the retained run path:

```sh
quoin matrix --repo "$PWD" --json > matrix.json
quoin validation retain-suite \
  --run "$RUN_RECORD" \
  --matrix matrix.json --out normal-suite-record.json
```

Keep that record with the release artifacts. Retention observes the command version and host environment at retention time; it cannot recover those facts for a historical run made elsewhere.

The examples use two sample records in `docs/examples/validation-report/`. Replace those paths with your retained run records.

To verify sign-off, also install Engineering Assurance and Git, and configure SSH commit signing. Set `gpg.format` to `ssh`, set `user.signingkey` to the private key used for the report commit, and configure `gpg.ssh.allowedSignersFile` to a file that maps the signer's principal to its public key. The allowed-signers principal must match the report's `ratedBy` value. Quoin invokes Engineering Assurance from `PATH`; use `--engineering-assurance` if it is installed at another path.

## Steps

1. **Generate the report.** Pass each run record with its own `--results` option. Choose an output directory inside your project so Git can record the report later.

   ```sh
   quoin validation report \
     --results docs/examples/validation-report/quoin-run.json \
     --results docs/examples/validation-report/quire-cli-run.json \
     --out "$PWD/build/validation-report"
   ```

   The command writes `validation-report.md` and `validation-report.json`. A complete report exits with code 0. An incomplete report still writes both files and exits with code 1.

2. **Review the result.** Read the report status, tool versions, test results, coverage rows, and known anomalies. The JSON file contains the same report data for automated review.

   `complete` means the required run evidence and expected test results are present. Failed tests and uncovered requirements remain visible. Ratings do not determine evidence completeness. A person decides whether the evidence supports the intended use.

3. **Record a person's sign-off.** Commit the report with an SSH signature and the required meaning trailer:

   ```sh
   git add build/validation-report/validation-report.md build/validation-report/validation-report.json
   git commit -S \
     -m "Validation report" \
     -m "Signed-off-meaning: tool-validation-accepted"
   ```

   Verify the recorded signature against your allowed signers file:

   ```sh
   quoin validation report \
     --verify-signoff \
     --repo "$PWD" \
     --out "$PWD/build/validation-report" \
     --allowed-signers /path/to/allowed_signers
   ```

   The verification result reports signature validity, signer mapping, principal match, trailer presence, and report status. A refusal or incomplete report exits with code 1. Signature facts remain visible when the report is incomplete. A person decides whether to accept the report.

## Expected output

The sample report command prints:

```text
validation report written to build/validation-report
```
