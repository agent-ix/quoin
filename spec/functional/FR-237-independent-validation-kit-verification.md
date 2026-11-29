---
id: FR-237
title: "Independently verify each released tool validation kit"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-235"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-236"
    type: "depends_on"
---

# FR-237: Independently verify each released tool validation kit

## Description

For each released tool validation kit, the release process SHALL record an
independent verification by a named reviewer who did not author the self-test
cases being verified, so the evidence shows whether the packaged kit detects
known faults as well as recognizing the released tools.

## Inputs

- The released validation kit and the exact tool binaries it validates
- The release identity and the source revisions that identify the kit and cases
- The supported clean verification environment and required external tools
- Controlled fault variants for the kit's declared comparison outputs

## Outputs

- An independent verification record identifying the kit release, each tool
  source revision and binary version, operating system and architecture,
  reviewer, case authors, and overall outcome (`passed`, `incomplete`, or
  `failed`)
- The outcome and retained run-record reference for each executed case
- A finding for each failed, errored, or not-executed case and each seeded fault
  the kit does not detect

## Behavior

- When `quoin selftest --verify --out <path>` is requested, Quoin SHALL write
  the verification record to `<path>`, taking the reviewer from `--reviewer`,
  the case authors from the `--case-authors` JSON object of test id to author
  names, the source revision from `--source-revision` and external tools from
  `--external-tool <name>=<version>`.
- The kit SHALL declare for each case the comparison channels it uses among
  `exit`, `stdout`, `stderr` and `files`.
- When a case passes unmodified, the verifier SHALL run it once per declared
  channel against a wrapper of the same binary that changes that one channel.
- If a case does not pass unmodified, the verifier SHALL record its seeded
  mismatches as not executed.
- The verifier SHALL retain the unmodified results and the results of each
  seeded channel as separate FR-236 run records beside the verification record.
- The verifier SHALL name each seeded run record's suite
  `SELFTEST-SEEDED-<CHANNEL>`.
- The verifier SHALL count a seeded mismatch as detected only when the case,
  which passed unmodified, fails on an assertion after the channel was changed,
  and SHALL record that assertion.
- When a test marks a command call as setup, the verifier SHALL run that call
  unchanged.
- When the `files` fault has changed a file, the verifier SHALL restore it before
  the next command call of the case.
- If a seeded mismatch cannot be put in place, the verifier SHALL record it as an
  error with the reason.
- If a case or an executed seeded mismatch does not do what it must, the
  verifier SHALL report `failed`.
- A binary SHALL count as released only when it was built from a clean tree
  exactly at a release tag, which the build records in the binary with that
  revision; when the build cannot tell, the binary does not count as released.
- If the binary does not count as released, or the stated source revision is
  missing or differs from the revision the binary records, the verifier SHALL
  NOT report `passed`.
- If any case of the kit is not selected, the verifier SHALL report incomplete
  independence and SHALL NOT report `passed`.
- If a stated name is blank or a placeholder, the verifier SHALL treat that
  identity as unidentified.
- The verifier SHALL compare names ignoring case, spacing, punctuation and
  invisible characters.
- The verifier SHALL record the programs it runs itself, with their versions
  where they report one.
- The verification SHALL run the released kit and tool binaries on a clean
  machine without using a developer checkout as the binary under test.
- The verification SHALL identify the release and source revision for each
  tested binary and the versions of external tools used by the run.
- The independent verification record SHALL carry the source revisions
  separately from the FR-236 run record.
- The verification SHALL list the exact self-test cases selected and retain the
  per-case outcomes using [FR-236](./FR-236-selftest-run-record.md).
- The verifier SHALL record their identity separately from the authors of the
  cases under review.
- If the verifier or case authors cannot be identified, the verifier SHALL mark
  the verification incomplete.
- The verification SHALL apply a controlled mismatch to every output-comparison
  channel the kit declares, including exit status, standard output, and expected
  files where those channels are used.
- When the verifier applies a seeded mismatch, the verifier SHALL record whether
  the kit detects it and returns a failing result for the affected case.
- When a tool is missing, the environment is unsupported, a case is skipped, or
  a seeded mismatch is not detected, the verifier SHALL record the verification
  as incomplete or failed.
- When the verifier and all tested case authors are identified, the verifier is
  independent of those authors, every case of the released kit is selected and
  completes with its expected result, and every seeded mismatch in a declared
  comparison channel is detected, the verification SHALL report `passed`.
- The verification record SHALL contain test outcomes and findings only.
- Where the verifier prepares a verification record, the verifier SHALL NOT
  assign a process-risk rating, compliance result, or customer acceptance
  decision.

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-237-CON-1 | The reviewer SHALL NOT be an author of any self-test case included in the verification. | Process | Inspection |
| FR-237-CON-2 | The verifier SHALL identify each tool binary by its released version. | Configuration | Inspection |
| FR-237-CON-3 | A local development build SHALL NOT substitute for a released tool binary. | Configuration | Inspection |
| FR-237-CON-4 | A skipped, unavailable, or failed case SHALL NOT count as successful independent verification. | Safety | Test |
| FR-237-CON-5 | The verification SHALL NOT imply that a person has accepted the tool for a regulated use. | Compliance | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-237-AC-1 | Given a released kit run on a clean machine, the record identifies the kit and tool release versions, source revisions, operating system, architecture, external-tool versions, reviewer, and tested case authors. | Test |
| FR-237-AC-2 | Given an independent verification run, every selected case has a retained outcome; a missing, skipped, errored, or not-executed case is visible and does not count as passed. | Test |
| FR-237-AC-3 | Given controlled mismatches for each output-comparison channel used by the kit, each affected case returns a failing result that identifies the case and mismatch; the unmodified released case retains its expected result. | Test |
| FR-237-AC-4 | Given a reviewer who authored a tested case, or missing reviewer or case-author identity, the record reports incomplete independence and does not report verification as passed. | Test |
| FR-237-AC-5 | Given any verification result, the record states outcomes and findings without assigning a process-risk rating, compliance result, or customer acceptance decision. | Inspection |
| FR-237-AC-6 | Given an independent reviewer with identified tested case authors, a clean supported environment, every released case selected and completing with its expected result, and every seeded output mismatch detected, the record reports `passed`; if any case is unselected, skipped, unavailable, or errored, or any seeded mismatch is not detected, it does not report `passed`. | Test |

## Dependencies

- **Upstream**: [FR-235](./FR-235-quoin-selftest.md) defines the packaged self-test cases; [FR-236](./FR-236-selftest-run-record.md) defines retained run records.
- **Downstream**: [FR-217](./FR-217-validation-report.md) may present the resulting run evidence.
- [PLAT-1849](https://linear.app/agent-ix/issue/PLAT-1849/independent-verification-of-the-validation-kit) owns the independent verifier and its retained record. `quoin selftest --verify` implements the verifier. The people running it state the reviewer's and authors' identities, ensure the reviewer's independence and provide the clean machine; the command does not establish these. FR-237-AC-5 remains an inspection criterion for the record's output boundary.
