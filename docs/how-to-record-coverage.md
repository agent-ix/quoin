# How to record line and branch coverage

`quoin` reads lcov tracefiles and Cobertura XML and keeps the counts of each file as a coverage
record. A coverage record discharges nothing, meets no evidence floor, changes no audit result and
is compared with no threshold.

## Record a report and read it back

```
quoin evidence record --suite SUITE-3 --tool "coverage.py 7.18.0" --results coverage.xml
quoin evidence record --suite SUITE-4 --tool "vitest 5.1.2" --adapter lcov --results coverage/lcov.info
quoin evidence coverage [--suite SUITE-3] [--json]
```

A `--tool` that contains `lcov` or `llvm-cov` selects the `lcov` adapter, and one that contains
`cobertura` or `coverage.py` selects `cobertura`. A test runner such as `vitest` selects the adapter
for its test results, so name the coverage adapter with `--adapter`.

`not measured` means that the report does not show that the tool looked for branches. It is not
zero. For branch figures, run coverage.py with `--branch` and llvm-cov with `--branch`.

lcov from one package of a monorepo names files from that package unless the reporter is given the
repository root. Quoin stores what the report says.

A coverage.py project with more than one source directory cannot be recorded from `coverage xml`,
because a filename could belong to any of the sources. Record the output of `coverage lcov`.

## Go

```
go test -coverprofile=cover.out ./...
gcov2lcov -infile=cover.out -outfile=cover.info
quoin evidence record --suite SUITE-5 --tool "go 1.25.0" --adapter lcov --results cover.info
```

`gocover-cobertura` works too. Neither converter measures branches. One profile over a `go.work`
workspace gives a Cobertura report with several `source` values, which is refused: convert it with
`gcov2lcov`, or record one report for each module.

## What Quoin cannot notice

Quoin refuses a report whose stated totals disagree with its records. Two losses leave no sign:

- An lcov tracefile that was cut between two files is accepted as complete, because the format
  states no number of files.
- Lost line records of llvm-cov cannot be noticed. llvm-cov counts a line once for each function
  that holds it, so its line totals differ from the listed lines in a complete report too, and Quoin
  keeps both.
