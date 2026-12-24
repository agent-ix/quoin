---
id: FR-297
title: "Write a tool evidence kit for the installed release"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-235"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-236"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli-kit/FR-020"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli-kit/FR-021"
    type: "depends_on"
---

# FR-297: Write a tool evidence kit for the installed release

## Description

When a user runs `quoin selftest --run --kit <path>`, Quoin shall write to that
path one Markdown document for the installed release, built from the run record
of that run, so that a customer has one place to read what each claimed function
is for, what its checks showed on their machine and what is left to their
assessor.

Quoin renders the document with the `evidence_kit` module of `ix-cli-kit`, which
also provides the fault check. Quoin states the content that is its own: the
function list, the criterion statements, the repeat guide, the defect statement
and its limits.

## Inputs

- The FR-236 run record of the run
- The function list the binary ships: each claimed function's intended use, what
  a wrong result could cause, how it would be noticed, its tests, what each test
  checks, which part of each traced criterion that is and, for a fault check,
  what is altered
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
  errored, else `pass` when it has a test and each of its tests passed, else
  `not run`.
- For each function the kit SHALL state its intended use, what a wrong result
  could cause and how a wrong result would be noticed.
- For each function the kit SHALL list each of its tests with what the test
  checks and that test's result.
- For each acceptance criterion a listed test traces, the kit SHALL state the
  criterion, the part of it the test checks and the part it does not check.
- The kit SHALL show a test's result only beside the part of a criterion that
  the test checks, and `not checked` where the test checks no part.
- For each claimed function the binary SHALL ship a fault check: a test that
  alters the installed program through a wrapper and passes only when a named
  test of the same function passes on the real program and fails on the altered
  one, where the alteration produces a wrong result the function states.
- The kit SHALL show each fault check with what is altered and the fault as
  `noticed`, `not noticed` or `not run`.
- The kit SHALL carry the embedded intended-use document.
- The kit SHALL list the known-defect records the binary embeds.
- The kit SHALL state that the release publishes no maintained known-defect
  list, that an empty set does not mean that none are known, and that the
  customer is to ask the supplier for the defects open at the stated version.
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

### Release

For each Linux target, the release build shall run `quoin selftest --run --kit`
with the packaged binary and runners, and the release shall attach the kit and
its run record beside the runner archive. A run that does not pass stops the
release.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-297-AC-1 | Given the shipped function list and test list, every configured test is under exactly one function, every test a function names is configured, and each function has an ordinary test and a fault check. | Test |
| FR-297-AC-2 | Given results with a failed or errored test, the kit reports that test's function as `fail`; given a function whose tests all passed, `pass`; given a function with a test that has no result, or with no test, `not run`. | Test |
| FR-297-AC-3 | Given a run record, the kit states the tool version, platform, run time and record location, and for each function its use, consequence, means of notice and each test with what it checks and its result. | Test |
| FR-297-AC-4 | Given the kit of any run, it carries the intended-use document, the known-defect statement with the embedded records or the statement that none is embedded, the repeat instructions, the three classification places with their sources, and the limits. | Test |
| FR-297-AC-5 | Given a fault of a claimed function that produces a wrong result the function states, the function's fault check passes only when the named test fails against that fault; given a failing shipped test, `quoin selftest --run --kit` exits non-zero and the kit reports its function as `fail`. | Test |
| FR-297-AC-6 | Given a tool that exits non-zero without output, or exits zero without output, every test listed for the self-test runner fails. | Test |
| FR-297-AC-7 | Given `--kit` naming an existing file, the command refuses before any test starts and leaves the file unchanged. | Test |
| FR-297-AC-8 | Given the shipped tests and their trace tags, the function list states for every traced criterion the part checked or not checked, and the kit shows no result beside a criterion of which the test checks nothing. | Test |
| FR-297-AC-9 | Given the kit of any run, it contains neither the word `certified` nor the word `qualified`, cites no clause, table or annex number, and leaves every classification entry blank. | Test |
| FR-297-AC-10 | Given the results of a run, the kit shows each fault check with what is altered and the fault as `noticed` for a passed check, `not noticed` for a failed one and `not run` for one with an error or no result. A fault check passes only when the named test passes on the installed program and fails on the fault; `not noticed` means one of the two did not hold. | Test |
| FR-297-AC-11 | For each Linux target, the release build writes the kit with the packaged binary and runners, hands the kit and its run record over only when every listed test passed, and the release workflow attaches them to the release as `quoin-evidence-kit-v<version>-<target>.md` and `quoin-selftest-record-v<version>-<target>.json`. | Test |

## Dependencies

- **Upstream**: [FR-235](./FR-235-quoin-selftest.md) defines the tests and the runner; [FR-236](./FR-236-selftest-run-record.md) defines the record the kit is built from.
- **Related**: [FR-237](./FR-237-independent-validation-kit-verification.md) defines the independent verification of a released kit, which is deferred; the kit states that it has not been done.
