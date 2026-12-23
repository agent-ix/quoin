---
id: FR-297
title: "Write a tool evidence kit for the installed release"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-235"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-236"
    type: "depends_on"
---

# FR-297: Write a tool evidence kit for the installed release

## Description

When a user runs `quoin selftest --run --kit <path>`, Quoin shall write to that
path one Markdown document for the installed release, built from the run record
of that run, so that a customer has one place to read what each claimed function
is for, what its checks showed on their machine and what is left to their
assessor.

## Inputs

- The FR-236 run record of the run
- The function list the binary ships: each claimed function's intended use, what
  a wrong result could cause, how it would be noticed, and its tests
- The statement of each acceptance criterion a shipped test traces
- The intended-use document and the anomaly set the binary embeds

## Outputs

- The kit document at `<path>`

## Behavior

- The binary SHALL name each claimed function and put every configured test of
  [FR-235](./FR-235-quoin-selftest.md) under exactly one function.
- The kit SHALL state the tool name, version, operating system, architecture,
  run time and retained run-record location of the run.
- The kit SHALL report each function as `fail` when one of its tests failed or
  errored, else `pass` when each of its tests passed, else `not run`.
- For each function the kit SHALL state its intended use, what a wrong result
  could cause and how a wrong result would be noticed.
- For each function the kit SHALL list each of its tests with that test's
  result and each acceptance criterion the test traces, with the criterion's
  statement.
- The kit SHALL carry the embedded intended-use document.
- The kit SHALL list the known-defect records the binary embeds. When the
  binary embeds none, the kit SHALL state that an empty list does not show
  that the release has no defects.
- The kit SHALL state how to repeat the run on the customer's machine and how
  to check that the tests fail against a faulted tool.
- The kit SHALL carry one place each for the tool classification under
  IEC 61508, ISO 26262 (tool confidence level) and DO-330, with the classes
  described from free public sources, each source named, and every entry and
  decision left blank for the customer's assessor.
- The kit SHALL cite no clause or table number of a standard.
- The kit SHALL state its limits.
- The kit SHALL NOT say that the tool is certified or qualified.
- The command SHALL assign no class, level, rating or approval.
- When `<path>` already exists, the command SHALL refuse before any test starts,
  so that an assessor's entries are never overwritten.
- When a test fails or errors, the command SHALL still write the kit, keeping the
  non-zero exit status that [FR-235](./FR-235-quoin-selftest.md) requires.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-297-AC-1 | Given the shipped function list and test list, every configured test is under exactly one function, and every test a function names is configured. | Test |
| FR-297-AC-2 | Given results with a failed or errored test, the kit reports that test's function as `fail`; given a function whose tests all passed, `pass`; given a function with a test that has no result, `not run`. | Test |
| FR-297-AC-3 | Given a run record, the kit states the tool version, platform, run time and record location, and for each function its use, consequence, means of notice and each test with its result, criteria and criterion statements. | Test |
| FR-297-AC-4 | Given the kit of any run, it carries the intended-use document, the known-defect records or the statement that none is embedded, the repeat instructions, the three classification places with their sources and blank entries, and the limits, and it contains neither the word `certified` nor the word `qualified`. | Test |
| FR-297-AC-5 | Given an installed tool with a seeded fault in what a shipped test reads, `quoin selftest --run --kit` exits non-zero and the kit reports that function as `fail`. | Test |
| FR-297-AC-6 | Given a tool that exits non-zero without output, or exits zero without output, every test listed for the self-test runner fails. | Test |
| FR-297-AC-7 | Given `--kit` naming an existing file, the command refuses before any test starts and leaves the file unchanged. | Test |

## Dependencies

- **Upstream**: [FR-235](./FR-235-quoin-selftest.md) defines the tests and the runner; [FR-236](./FR-236-selftest-run-record.md) defines the record the kit is built from.
- **Related**: [FR-237](./FR-237-independent-validation-kit-verification.md) defines the independent verification of a released kit, which is deferred; the kit states that it has not been done.
