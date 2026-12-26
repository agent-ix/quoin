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

Coverage of a decision that Quoin cannot state is shown as missing data. It is never shown as covered, except
where Limits state what llvm-cov itself does not show.

A **decision** is a boolean expression that holds `&&` or `||` (or `and`, `or`), and the expression that controls
an `if`, a `while`, a `for`, a `do` or a `?:`. Its **conditions** are the parts that `&&` and `||` join; a
decision without them has one condition. A condition of a compound decision is covered when llvm-cov shows its
independence pair. The condition of a one-condition decision is covered when it was both true and false. A
constant written in place (a number, `true`, `false`) cannot vary and is no decision, and neither is a
`case` or `default` of a `switch`.

## Inputs

| Input | Meaning |
| --- | --- |
| `quoin evidence record --adapter llvm-cov-mcdc --results <file>` | The full JSON export (`llvm-cov export --format=text`), export format 2 (LLVM 18 to 20) or 3 (LLVM 21). |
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
- an export without one MC/DC record. llvm-cov writes none for a decision of one condition, so a program with only
  such decisions built with `-fcoverage-mcdc` cannot be told from one built without it, and the message says so;
- a partial export: a file or the totals count more MC/DC conditions than the records hold, such as an export
  made with `--summary-only`;
- a compound condition that the export counts as separate branches and holds no MC/DC record for, such as a file
  of the same program that was built without `-fcoverage-mcdc`. The check refuses whatever it cannot tell to be
  two decisions. Branches with one span, as a macro argument or a system macro gives its operands, are so many
  conditions, refused when two or more of them have no record; one alone is the condition of the macro itself, as
  the `assert(a && b)` of a build with MC/DC has it. Only a macro use is one with what shares its span. It compares each two neighbouring conditions of one function of which one has no record:
  conditions that stand within another are compared among themselves, a condition that a macro writes stands
  where the macro is used (the expansion regions of the export), with its arguments when the macro is function-like,
  as its `#define` in the file of those conditions says; a use whose definition is not found there is refused. The
  branch of a system macro, for which the export states an empty span, stands at the macro name and its arguments. llvm-cov can count such a use as one
  branch with no MC/DC for what the macro joins inside its own header, so a system macro with no record whose
  arguments hold `&&`, `||`, `and` or `or` is refused, however the file was built. A macro of the program can
  hide such a use in its arguments, so any macro use whose arguments hold one of the four, with no MC/DC record
  anywhere in what it writes or in its arguments, is refused too. The two are separate decisions only when a gap region
  of the export starts between them, or when `;`, `{`, `}` or one of `if`, `else`, `for`, `while`, `do`, `switch`,
  `case`, `return`, `goto` stands there, or `?`, `:` or `,` outside a pair of parentheses with no `&&`, `||`, `and`
  or `or` beside it. Comments, quoted text, preprocessor lines and skipped regions count for nothing. Code that
  is measured and yet holds two conditions of which none of this stands between can be refused too;
- a file of a decision or branch that is outside `--repo`;
- results without a time of writing (standard input);
- a source file of the export that Quoin cannot state (FR-296), such as one changed after the export was written;
- a `--test-run` that names no recorded run, a run whose source is not known, a run one of whose stated objects
  differs from the file or folder now, a run with a covered path that it could not state, or a run whose stated
  objects do not cover each source file of the export;
- an exception file that is not of the form above, or an exception without a `name`, a `reason` or a valid `date`.

### What is stored

The scan record SHALL hold, in `structuralCoverage`: the test run, the Git object of each source file of the
export, the Git object of each file and folder that the test run states (`testObjects`), each compiled function
with its file and lines, and each decision with its file, function, position and conditions. Each condition is `covered`, `uncovered` or `excepted`; an excepted one holds the name, reason and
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

- When the store holds no such scan, or a source file of the scan or a file or folder that the test run states
  differs now, such as a changed header or a new file in a covered folder, the report SHALL say
  so and SHALL show no condition as covered; each requirement with marked code is `missing-data`.
- Otherwise it lists each decision with each condition, its state, and the requirements of the marked code that
  holds the function of the decision.
- For each requirement or criterion that marks code, it states `missing-data` when a marked file is not in the
  export, when a marked range holds no compiled function, or when no decision was reported for its marked code;
  else `uncovered` when a condition is uncovered; else `covered-with-exceptions` when a condition is excepted;
  else `covered`.
- A function that the export states with a count of 0, one region and no branch or MC/DC record was not measured:
  llvm-cov writes this for a function that was never run, as an unused `static` function. It is listed as not
  measured, and each requirement that marks it is `missing-data`. It is no such function when another record at
  the same file and line was measured, as a header function has that one file uses and another does not.
- A source file that cannot be read for its marks is listed as not read, since the requirements it marks are
  unknown.

The command exits 0 only when the scan is current, each listed requirement is `covered` or
`covered-with-exceptions`, no decision has an uncovered condition, and no function is listed as not measured and no
file as not read. Otherwise it exits 1.
`--requirement <id>` limits the list of requirements and the decisions to one id.

## Limits

- An llvm-cov export states no hash of its source and no identity of its run. Quoin ties it to the source by the
  files as they are when it is recorded, and to the run by the statement of the recorder, checked against the
  source of that run. An export copied from another checkout without later edits is not told apart (FR-296).
- A file outside what the test run states (FR-296) does not change the report. The footprint of the test suite
  must name each file that the program is built from.
- A requirement covers only the code that carries its mark. Code without a mark is listed with its decisions and
  no requirement.
- A compound condition that is written only inside the body of a system-header macro, as `#define BOTH(x, y)`
  `((x) && (y))` in such a header used as `BOTH(a, b)`, is one condition in the export. It is reported as one, and
  can read covered.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-298-AC-1 | A real `llvm-cov export` with MC/DC is read into one decision per record with the covered flag of each condition, and recorded as a scan with the test run and the Git object of each source file. | Test |
| FR-298-AC-2 | An export without MC/DC records, a `--summary-only` export, an export of a program of which one file was built without `-fcoverage-mcdc` (also with a comment, a function-like or object-like macro that holds or ends in the operator, macro operands, a nested `?:`, preprocessor lines or a system macro in the compound condition, two compound arguments that a system macro joins, also inside a macro of the program, `assert(a && b)`, or a compound condition given to a macro as one argument), and an input that is no llvm-cov export are refused, and nothing is written. | Test |
| FR-298-AC-3 | A recording is refused without `--test-run`, with a run that does not exist, with a run of another version of a source file, and after a source file changed since the export was written. | Test |
| FR-298-AC-4 | Each uncovered condition is an open finding, and an excepted one a closed finding. An exception without a name, a reason or a date is refused. One for another object of the file, or for a covered condition, does not apply and is named in the notes. | Test |
| FR-298-AC-5 | The report shows each decision with its covered, uncovered and excepted conditions and links it to the requirement that marks its function; an excepted condition shows name, reason and date. | Test |
| FR-298-AC-6 | The report states `missing-data` for a marked file that is not in the export and for marked code without a reported decision, and after a source file of the export or of the test run changed or was added it shows no condition as covered. It exits 1 in each of these cases. | Test |
| FR-298-AC-7 | A one-condition decision is reported beside the compound ones, uncovered unless it was true and false; a constant and a `case` are not reported. | Test |
| FR-298-AC-8 | Real exports of LLVM 18, 19 and 20 (format 2) are read as those of format 3, with a decision that a macro writes and one whose conditions macros write. | Test |
| FR-298-AC-9 | A build without MC/DC whose decisions have one condition each, written close together, is accepted, and so are an `assert(a && b)` and a macro of the program given a compound condition, built with MC/DC. | Test |
| FR-298-AC-10 | A function that was never run, marked or not, is listed as not measured and the report exits 1; a header function that one file runs and another does not use is measured. | Test |
| FR-298-AC-11 | A source file that cannot be read for its marks is listed by the report, which exits 1. | Test |
| FR-298-AC-12 | `quoin evidence gc` keeps the test run that a kept MC/DC scan names. | Test |

## Dependencies

- **Upstream**: [FR-034](./FR-034-finding-shaped-evidence.md) (scan records and discharge),
  [FR-296](./FR-296-state-the-source-of-a-recorded-run.md) (the source of a run),
  [FR-115](./FR-115-evidence-backed-test-matrix.md) (marks of production code).
