# How to record mutation runs

A mutation score reaches the mutation floor (`quoin evidence audit --mutation-floor`) of a
criterion when the recorded mutation run names the suite whose tests it ran.

## Record the tests, then the mutation run

```
quoin evidence record --suite SUITE-1 --tool "junit 5.10.0" --adapter junit --results report.xml
quoin evidence record --suite SUITE-2 --tool "cargo-mutants 25.1.0" \
  --results mutants.out/outcomes.json --measured-suite SUITE-1
```

`SUITE-1` is the suite bound to the criteria. `SUITE-2` holds the mutation run alone.
A mutation run binds nothing and is never test evidence. `--measured-suite` is refused when an
entry is not a mutation score or carries a trace id, with `--discharges`, and when it names the
run's own suite.

Use one mutation suite for each test suite. When a later run of a mutation suite names another
test suite, the first one is unmeasured again.

A mutation run counts when it is not older than the newest run of the suite it measured. So run the
mutation tool after the tests, and record both. When the tests are recorded again, run the mutation tool
again after the tests, then record that run. Recording an old report again under a new timestamp
does not measure the present tests.
When nothing counts, the audit reports `unmeasured-mutation-score` and says why for each mutation
run.

## Reports

| Tool | `--results` | Unit of a score |
| --- | --- | --- |
| cargo-mutants | `mutants.out/outcomes.json` | function |
| StrykerJS | `reports/mutation/mutation.json` | file |
| mutmut 3 | output of `mutmut results --all true` | function |

A timeout counts as a survivor, so Quoin's score can be lower than the one the tool prints.

## Limits of the mutmut text

The text of `mutmut results` states no total, so a text cut at the end of a line is accepted as
complete, and a survivor lost by it raises the score. To guard against this:

1. Write the output to a file directly: `mutmut results --all true > mutmut.txt`.
2. Compare the number of lines of the file with the `total` that `mutmut export-cicd-stats` writes.
