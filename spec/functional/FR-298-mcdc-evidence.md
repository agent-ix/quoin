---
id: FR-298
title: "MC/DC evidence read from llvm-cov"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-034"
    type: extends
  - target: "ix://agent-ix/quoin/FR-296"
    type: requires
---
# FR-298: MC/DC evidence read from llvm-cov

## Description

Quoin SHALL read the modified condition/decision coverage (MC/DC) that `llvm-cov export` writes for a program
built with `clang -fcoverage-mcdc`, store it as a finding-shaped scan (FR-034) that states the test run and the
source it belongs to, and report for each decision which conditions are covered and which are missing. Quoin
measures nothing and builds no coverage tool: it transcribes what llvm-cov says.

Coverage of a decision that Quoin cannot state is shown as missing data. It is never shown as covered.

## Inputs

| Input | Meaning |
| --- | --- |
| `quoin evidence record --adapter llvm-cov-mcdc --results <file>` | The full JSON export (`llvm-cov export --format=text`), export format 2 or 3. |
| `--test-run <SUITE>@<timestamp>` | The recorded run (FR-030, FR-296) of the tests that produced the profile. Required by this adapter and refused by every other. |
| `--discharges <ids>` | The obligations that this measurement is made for (FR-034). |
| `spec/evidence/mcdc-exceptions.yaml` | Justified exceptions. Optional. |

The exception file is a closed mapping with `protocol: quoin.mcdc-exceptions/v1` and `exceptions`, a list of
entries with `path`, `function`, `line`, `column` (where the decision starts, as the report prints them),
`condition` (counted from 1), `object` (the Git object id of the file when it was justified), `name` (who
justifies it), `reason` and `date` (`YYYY-MM-DD`).

## Behavior

### What is refused

Each of these SHALL refuse the recording, and nothing is written:

- an input that is not an llvm-cov JSON export of a known format version;
- an export without one MC/DC record, such as one of a program built without `-fcoverage-mcdc`;
- a partial export: a file or the totals count more MC/DC conditions than the records hold, such as an export
  made with `--summary-only`;
- a compound condition (`&&` or `||`) that the export counts as separate branches and holds no MC/DC record for,
  such as a file of the same program that was built without `-fcoverage-mcdc`;
- a file of a decision or branch that is outside `--repo`;
- results without a time of writing (standard input);
- a source file of the export that Quoin cannot state (FR-296), such as one changed after the export was written;
- a `--test-run` that names no recorded run, a run whose source is not known, a run one of whose stated objects
  differs from the file or folder now, or a run whose stated objects do not cover each source file of the export;
- an exception file that is not of the form above, or an exception without a `name`, a `reason` or a valid `date`.

### What is stored

The scan record SHALL hold, in `structuralCoverage`: the test run, the Git object of each source file of the
export, each compiled function with its file and lines, and each decision with its file, function, position and
conditions. Each condition is `covered`, `uncovered` or `excepted`; an excepted one holds the name, reason and
date.

Each condition that is not covered SHALL be a finding with the rule id `mcdc-uncovered-condition`, at the file and
line of its decision. A finding of an excepted condition is `closed` with `excepted`. An open finding keeps a
criterion that the scan discharges from being healthy (FR-032-AC-59), and the clean scan of a fully covered
program is no evidence by itself (FR-034-AC-9).

An exception applies to a condition that is uncovered and whose decision and file object it names. An exception
that applies to nothing SHALL be named in the notes of the record.

A test run with a failed or errored result is recorded with a note that says so.

### The report

`quoin evidence mcdc --suite <SUITE>` reads the newest MC/DC scan of the suite and the marks of the code
(`implements`, FR-115) as they are now.

- When the store holds no such scan, or a source file of the scan differs from the file now, the report SHALL say
  so and SHALL show no condition as covered; each requirement with marked code is `missing-data`.
- Otherwise it lists each decision with each condition, its state, and the requirements of the marked code that
  holds the function of the decision.
- For each requirement or criterion that marks code, it states `missing-data` when a marked file is not in the
  export, when a marked range holds no compiled function, or when no decision was reported for its marked code;
  else `uncovered` when a condition is uncovered; else `covered-with-exceptions` when a condition is excepted;
  else `covered`.

The command exits 0 only when the scan is current, each listed requirement is `covered` or
`covered-with-exceptions`, and no decision has an uncovered condition. Otherwise it exits 1.
`--requirement <id>` limits the list of requirements and the decisions to one id.

## Limits

- An llvm-cov export states no hash of its source and no identity of its run. Quoin ties it to the source by the
  files as they are when it is recorded, and to the run by the statement of the recorder, checked against the
  source of that run. An export copied from another checkout without later edits is not told apart (FR-296).
- A decision that the compiler leaves out, and that is no `&&` or `||` between two branches of one file, is not
  seen; so is a compound condition whose operator a macro or a comment hides. Clang states a warning for a decision
  it cannot measure.
- A requirement covers only the code that carries its mark. Code without a mark is listed with its decisions and
  no requirement.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-298-AC-1 | A real `llvm-cov export` with MC/DC is read into one decision per record with the covered flag of each condition, and recorded as a scan with the test run and the Git object of each source file. | Test |
| FR-298-AC-2 | An export without MC/DC records, a `--summary-only` export, an export of a program of which one file was built without `-fcoverage-mcdc`, and an input that is no llvm-cov export are refused, and nothing is written. | Test |
| FR-298-AC-3 | A recording is refused without `--test-run`, with a run that does not exist, with a run of another version of a source file, and after a source file changed since the export was written. | Test |
| FR-298-AC-4 | Each uncovered condition is an open finding, and an excepted one a closed finding. An exception without a name, a reason or a date is refused. One for another object of the file, or for a covered condition, does not apply and is named in the notes. | Test |
| FR-298-AC-5 | The report shows each decision with its covered, uncovered and excepted conditions and links it to the requirement that marks its function; an excepted condition shows name, reason and date. | Test |
| FR-298-AC-6 | The report states `missing-data` for a marked file that is not in the export and for marked code without a reported decision, and after a source file changed it shows no condition as covered. It exits 1 in each of these cases. | Test |

## Dependencies

- **Upstream**: [FR-034](./FR-034-finding-shaped-evidence.md) (scan records and discharge),
  [FR-296](./FR-296-state-the-source-of-a-recorded-run.md) (the source of a run),
  [FR-115](./FR-115-evidence-backed-test-matrix.md) (marks of production code).
