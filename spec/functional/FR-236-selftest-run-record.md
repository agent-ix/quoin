---
id: FR-236
title: "Retain versioned self-test run records"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
---

# FR-236: Retain versioned self-test run records

## Description

When Quoin runs its self-test suite, it shall retain one run record so a later
report can identify what ran and what each case found. The Toolchain Validation
Kit owns run records for suites that invoke external tools (PLAT-1641); Quoin's
self-test runner does not invoke external tools.

## Inputs

- Tool name and version output
- Operating system and architecture
- Run timestamp and suite name
- Per-case outcome, traced acceptance criteria, and detail
- The producing binary's embedded anomaly-record set
- The list of tests that the producing binary ships

## Outputs

- A canonical JSON run record at `<evidence-store>/runs/<suite>/<timestamp>.json`,
  where `<evidence-store>` is the nearest ancestor of the current working
  directory containing `spec/evidence/`, or at an explicit `--out` path when
  no repository evidence store is available
- A link from each run record to the tool-validation report that consumes it

## Behavior

- For each suite run, the record shall contain the tool name, the exact version
  output observed during the run, the operating system, the architecture, the
  suite name, the run timestamp, and the result for each case.
- For each case result, the record shall contain its id, `pass`, `fail`,
  `error`, or `not-executed` status, traced acceptance criteria, and a detail
  field explaining a failure, error, or non-execution.
- When a case process writes to standard error, the case result shall contain
  a `stderr` string with that captured output. Before JSON serialization, the
  recorder shall decode the captured bytes as UTF-8 and replace each invalid
  sequence with U+FFFD, making the representation deterministic and JSON-safe.
- The runner shall not compare captured standard-error output with expected
  output or use it to determine case status.
- When a suite passes, fails, errors, or is not executed because a required
  tool is unavailable, the recorder shall retain a run record.
- When no repository evidence store is available, the runner shall require
  `--out <path>` as the retained record location.
- When no repository evidence store is available and `--out` is absent, the
  runner shall reject the run before starting any case.
- The runner shall not emit a stdout-only, unretained result.
- When locating a repository evidence store, the runner shall walk from the
  current working directory to its ancestors and select the nearest directory
  containing `spec/evidence/`. It shall not invoke Git to locate the store.
  When the store or suite directory does not exist, the runner shall create
  `spec/evidence/runs/` and the suite directory.
- Each run record shall identify the retained evidence location.
- The run recorder shall not claim that an unavailable or unexecuted tool
  passed.
- The self-test recorder SHALL add an anomaly-set object to each run record
  with a provided flag,
  the producer version, and each embedded anomaly document's path and raw
  content.
- The self-test recorder SHALL set the anomaly-set producer version to the
  exact toolVersion recorded for that run.
- The self-test recorder SHALL set provided to true and documents to an empty
  array when the producing binary embeds an empty anomaly set.
- The self-test recorder SHALL set provided to false and documents to an empty
  array when the producing binary embeds no anomaly set.
- The self-test recorder SHALL write the top-level member `expectedTests`: an
  array of test ids, each written exactly as `results[].id` names that test.
- `expectedTests` SHALL be the complete list of tests that the producing binary
  ships, the list that `quoin selftest --list` prints, in the same order.
- The self-test recorder SHALL NOT derive `expectedTests` from the results, so a
  run with `--case` states the same list as a full run.
- The self-test recorder SHALL keep `schemaVersion` 1. A record without
  `expectedTests` stays readable and does not say which tests were expected.
- A serialized run record shall not store a source commit digest, a source
  revision pin, or a report-content digest.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-236-AC-1 | A successful run record contains the tool name and version output, OS, architecture, suite, timestamp, and every case result. | Test |
| FR-236-AC-2 | A failed, errored, or not-executed run is retained with the corresponding status and detail. | Test |
| FR-236-AC-4 | A serialized run record contains no source commit digest, source revision pin, or report-content digest. | Test |
| FR-236-AC-5 | Given no repository evidence store, `selftest --run --out <path>` retains the canonical run record at that path; without `--out`, the runner reports the missing retained destination and starts no case. | Test |
| FR-236-AC-6 | Given nested ancestors with `spec/evidence/`, the recorder writes under the nearest one without invoking Git and creates its `runs/<suite>/` directories; when no ancestor has `spec/evidence/`, it uses required `--out`. | Test |
| FR-236-AC-7 | Given two case runs with identical exit code, stdout, and expected files but different stderr bytes, both case statuses are identical and each run record contains its actual stderr as a JSON-safe UTF-8 string, replacing invalid byte sequences with U+FFFD. | Test |
| FR-236-AC-8 | Given a self-test run, the retained record preserves the producing binary's anomaly-set provided state, producer version, and authored anomaly documents; the producer version equals toolVersion, and provided-empty differs from absent. | Test |
| FR-236-AC-9 | Given a full run or a run with `--case`, the record has a top-level `expectedTests` array with at least one string, equal to the ids that `quoin selftest --list` prints, in that order, and `schemaVersion` 1. | Test |
| FR-236-AC-10 | Given any self-test run record, no id occurs twice in `expectedTests` and every `results[].id` is one of them. | Test |
| FR-236-AC-11 | Given results that lack a configured test, or no results at all, `expectedTests` still names every configured test. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) defines canonical retained run records; [PLAT-1641](https://linear.app/agent-ix/issue/PLAT-1641) owns the external-tools configuration index consumed by the cross-repository validation-kit follow-up.
- **Downstream**: [FR-217](ix://agent-ix/dossier/FR-217) consumes retained run records.
