---
id: FR-290
title: "Record line and branch coverage as evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-033"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-039"
    type: "references"
---

# FR-290: Record line and branch coverage as evidence

## Description

A coverage report says which lines and branches of the production code a test run executed. Quoin
SHALL read two report formats, lcov tracefiles and Cobertura XML, and keep their figures in the
evidence store as a **coverage record**, a record family of its own beside runs and scans.

A coverage figure is a measurement, not a result. It has no outcome, so it is no run entry
([FR-033](./FR-033-evidence-format-adapters.md)), and it lists no findings, so a recorded report is no
clean scan ([FR-034](./FR-034-finding-shaped-evidence.md)). It says that code ran, not that a test
would notice a fault in it, so it is no mutation score
([FR-039](./FR-039-mutation-score-threshold.md)). The separate family keeps the three apart by type:
nothing that reads runs or scans can meet a coverage figure.

| Term | Definition |
| --- | --- |
| Count | Two whole numbers, `covered` and `valid`, with `covered` not above `valid`. `0` of `0` is a count: there was nothing to cover. |
| Not measured | The state of a file's branches when the report does not show that the tool looked for branches. It is stored as its own value and is neither a count nor a percentage. |
| Counted figure | A count that Quoin takes from the line and branch records of the report. |
| Stated total | A total that the report itself writes, such as `LF` or `lines-valid`. |

## Inputs

| Adapter | Selected by a `--tool` that contains | Read | Checked against |
| --- | --- | --- | --- |
| `lcov` | `lcov`, `llvm-cov` | A tracefile | The lcov reporter of vitest 5.1 with the v8 and istanbul providers, `coverage lcov` of coverage.py 7.18, `llvm-cov export --format=lcov` of LLVM 23.1 |
| `cobertura` | `cobertura`, `coverage.py` | A Cobertura `coverage` document | The cobertura reporter of vitest 5.1 with both providers, `coverage xml` of coverage.py 7.18, gocover-cobertura 1.6 |

Neither format carries a version that Quoin could check, so the report is accepted or refused by its
content alone. A suite whose declared tool is a test runner, such as `vitest`, names the adapter with
`--adapter`, because a runner's name selects the adapter for its test results.

## Outputs

One coverage record for each recording, under `coverage/` in the evidence store. It carries the suite,
the timestamp, the tool and the commit like a run record, and one item for each file of the report,
sorted by path:

```json
{
  "path": "src/dose.ts",
  "lines": { "covered": 6, "valid": 9 },
  "branches": { "measured": { "covered": 4, "valid": 9 } }
}
```

`branches` is always present. Its other value is `"not-measured"`. The record holds counts and no
percentage. `statedTotals` is present only when the stated totals differ from the counted figures.

## Behavior

### Figures

- The figures of a file SHALL be the counted figures: for lcov the `DA` and `BRDA` records, for
  Cobertura the `line` elements directly under the `lines` of a class. The lines that Cobertura
  repeats under `methods` SHALL NOT be counted.
- A line is covered when its hit count is above zero. A `BRDA` record is covered when its count is a
  number above zero; `-` means that the line never ran. A Cobertura line with `branch="true"` gives
  the two numbers in the parentheses of its `condition-coverage`.
- Several Cobertura classes with one `filename` SHALL be one file. Converters write a class for each
  type of a source file.

### Whether branches were measured

A rate is never proof. For a run without branch measurement coverage.py writes `branch-rate="0"`,
other writers put `1`, and llvm-cov writes `BRF:0` for every file.

- A report shows that branches were measured when it lists at least one branch: a `BRDA` record, a
  `BRF` above zero, a line with `branch="true"`, or a `branches-valid` above zero. When it lists none,
  the branches of every file SHALL be not measured, whatever its rates and zero totals say. This is a
  normal, accepted report.
- In a report that lists a branch, a file without a listed branch SHALL be `0` of `0` when its own
  record says so, which is `BRF:0` in lcov and a `branch-rate` of `1` on each of its classes in
  Cobertura. Otherwise the branches of that file SHALL be not measured.

A project without a single branch therefore reads as not measured even when the tool looked. A report
merged from tools of which only some measure branches can show `0` of `0` for a file of the others.
Record one suite for each tool to keep them apart.

### Stated totals

- A Cobertura report whose stated line totals differ from the counted figures SHALL be refused.
- For lcov totals and for Cobertura branch totals, writers count differently: llvm-cov counts a line
  once for each function that contains it, so `LF` can be above and `LH` below the listed lines, and
  istanbul's Cobertura totals include branches on lines it does not list. Such a difference SHALL be
  kept in the record as `statedTotals` and named in a warning on stderr, and SHALL NOT change the
  exit status.
- Stated totals that contradict the report SHALL be refused: `covered` above `valid`, zero stated
  for a file that lists lines or branches, a number above zero stated for a file that lists no line,
  or Cobertura branch totals below the listed branches.

### Paths

- Each path SHALL be stored relative to the repository root. A path that the report writes as absolute
  is made relative when it lies below the root. The `filename` of a Cobertura class is joined to the
  `source` of the report.
- A path outside the repository, a path with a `..` segment, and a Cobertura report with more than one
  distinct `source`, where a relative `filename` could belong to any of them, SHALL be refused.

### Refusals

Quoin SHALL refuse a report that it cannot read completely and SHALL store nothing of it. The message
names the results file, the reason, and the line where there is one. A report is refused when it:

- is missing, empty, or larger than 64 MiB;
- names no file, or lists no line in any file;
- holds the same file in two `SF` records, or the same line twice in one file;
- is an lcov tracefile with a record that is no lcov record, a file without `end_of_record`, a record
  outside a file, or a count that is not a whole number;
- is a Cobertura document that is not well-formed XML, is not UTF-8, has another root element than
  `coverage`, has a DOCTYPE with an internal subset, refers to an entity that XML does not predefine,
  or nests elements more than 64 deep. Quoin SHALL NOT fetch or read a DTD or any other external
  entity; a DOCTYPE that only names one is accepted;
- has a line without a number or a hit count, or a line with `branch="true"` and no readable
  `condition-coverage`.

An lcov tracefile that was cut exactly between two files cannot be told from a complete one.

### Reading the figures back

- `quoin evidence coverage` SHALL print the newest coverage record of each suite, or of the suite named
  with `--suite`, and SHALL run no tool and write nothing. `--json` prints the stored records. The
  human view prints for each file the line count, and the branch count or `not measured`.
- `--suite` with a suite that has no coverage record SHALL be an error that names the suite.
- `gc` SHALL treat coverage records like the runs of [FR-030](./FR-030-evidence-store.md): it keeps the
  newest of each suite and names each deleted one, with its file count, in the retirement log.

### What a coverage record does not do

- A coverage record SHALL discharge no obligation, create or refresh no binding, and meet no evidence
  method or class floor. Recording one with `--discharges` SHALL be refused.
- The audit SHALL return the same result with and without coverage records in the store.
- Quoin SHALL NOT compare a coverage figure with a threshold.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-290-AC-1 | `quoin evidence record` writes one coverage record under `coverage/` and nothing under `runs/`, `scans/` or the bindings, for each report that vitest (v8 and istanbul, lcov and Cobertura), coverage.py (lcov and Cobertura) and llvm-cov wrote; the record holds the counts of each file that the report lists. | Test |
| FR-290-AC-2 | The adapter is the one named by `--adapter`, else the one that `--tool` selects: `llvm-cov 23.1.1` selects `lcov`, `coverage.py 7.18.0` selects `cobertura`, and `vitest 5.1.2` alone still selects `junit`, which refuses a coverage report. | Test |
| FR-290-AC-3 | A file with 6 of 9 lines and 4 of 9 branches is stored with these two counts; no percentage is in the stored record. | Test |
| FR-290-AC-4 | A report that lists no branch is accepted with `"not-measured"` for each file: Cobertura with `branch-rate="0"`, Cobertura with `branch-rate="1"`, Cobertura without the attribute, lcov with `BRF:0` for each file, and lcov without `BRF`. | Test |
| FR-290-AC-5 | In a report that lists a branch, a file without one is stored as `0` of `0` for `BRF:0` or a class `branch-rate` of `1`, and as `"not-measured"` without `BRF` or with a class `branch-rate` of `0`. A file whose branches were all missed is stored as `0` of its number of branches. | Test |
| FR-290-AC-6 | Lines repeated under `methods` are not counted, and two Cobertura classes with one `filename` and different lines are one file with the lines of both. | Test |
| FR-290-AC-7 | An llvm-cov report whose `LF` is above its listed lines and one whose `LH` is below its covered lines are recorded with the counted figures, `statedTotals` and a warning on stderr, exit status 0. A report whose totals agree has no `statedTotals` and no warning. The same holds for Cobertura branch totals above the listed branches. | Test |
| FR-290-AC-8 | Refused, with the results file and the reason, and with an unchanged store: Cobertura `lines-valid` or `lines-covered` that differs from the listed lines, Cobertura branch totals below the listed branches, `LH` above `LF`, `BRH` above `BRF`, `LF:0` for a file with lines, and `LF:3` for a file without one. | Test |
| FR-290-AC-9 | Refused in the same way: a missing file, an empty file, a report with no file, a report with no line, a repeated `SF`, a repeated line in one file, and a report above 64 MiB. | Test |
| FR-290-AC-10 | Refused in the same way for lcov, with the line number: an unknown record, a file without `end_of_record` at the end of the input or before the next `SF`, a `DA` outside a file, and a count that is negative or no whole number. | Test |
| FR-290-AC-11 | Refused in the same way for Cobertura: a document cut off inside an element, another root element, a DOCTYPE with an internal subset, a reference to an entity XML does not predefine, 65 nested elements, an unreadable `condition-coverage`, and `branch="true"` without one. A DOCTYPE that names an external DTD is accepted, and nothing is opened or fetched for it. | Test |
| FR-290-AC-12 | An absolute path below the repository root is stored relative to it, and a `filename` is joined to the single `source`. An absolute path outside the root, a `..` segment and a second distinct `source` are refused. | Test |
| FR-290-AC-13 | `quoin evidence coverage --json` returns the newest record of each suite as it is stored, `--suite` returns that suite's alone, the human view prints `not measured` for branches that were not measured, and a suite without a coverage record is an error that names it. | Test |
| FR-290-AC-14 | Adding coverage records to a store, for a suite with a binding and for one without, leaves the `quoin evidence audit --json` output unchanged; a criterion under a mutation floor with nothing but full coverage recorded stays `unmeasured-mutation-score`. | Test |
| FR-290-AC-15 | `quoin evidence record --discharges <id>` with a coverage adapter is refused and stores nothing. | Test |
| FR-290-AC-16 | `gc` keeps the newest coverage record of a suite and deletes an older one after it has named it in the retirement log; `--dry-run` deletes nothing. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-290-CON-1 | A coverage adapter SHALL NOT read a file, spawn a process, or reach the network. It receives text and returns figures. | Design | Inspection |
| FR-290-CON-2 | A coverage record SHALL have no member for an outcome, a score, a metric or a trace id. | Design | Inspection |
| FR-290-CON-3 | Quoin SHALL NOT turn "not measured" into a number, in the store or in a view. | Design | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) (the store), [FR-033](./FR-033-evidence-format-adapters.md) (the adapter contract and selection)
- **Downstream**: [FR-039](./FR-039-mutation-score-threshold.md) (the floor that a coverage figure never meets)
