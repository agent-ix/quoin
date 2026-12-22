---
type: how-to
description: Inspect a suite's tests for mocks, and act on tests that Quoin could not inspect.
---

# Inspect tests for mocks

A test that replaces the behavior it should verify with a mock is weak evidence.
`quoin evidence inspect-mocks` searches a suite's test source for explicit
stand-ins, such as `MockClock::new()`. `quoin evidence audit` then compares them
with the criteria the tests are bound to.

## Inspect a suite

Record the run first. The inspection compares the test source with the tests of
the suite's newest run.

```sh
quoin evidence record --repo . --suite SUITE-001 \
  --tool "sample-runner 1.0.0" --adapter junit --results test-results.xml
quoin evidence inspect-mocks --repo . --suite SUITE-001
quoin evidence audit --repo .
```

The inspection reads tests written in Rust, Python, JavaScript and TypeScript. It
states how many tests it inspected and names each test it did not:

```text
  injections: 0
  tests inspected: 1 of 2
  NOT INSPECTED: 1 test(s). The audit reports their mocked-confirmation check as not evaluated.
  - press_test::test_press_stops: tests/press_test.c holds this name and is in a language that is not inspected
```

The text output lists at most 20 of these tests. `--json` lists all of them under
`tests.notInspected`. The command still exits 0; `quoin evidence audit --strict`
is the check that fails.

## Act on a test that was not inspected

"Not inspected" says nothing about the test itself. Quoin did not find or could
not read its source, so it cannot say whether the test uses a mock. The audit
lists the criterion under the checks that were not evaluated, does not count it as
healthy, and exits nonzero with `--strict`. Other criteria of the suite are not
affected.

| Message | What to do |
| --- | --- |
| The file is in a language that is not inspected | Quoin has no inspection for C, C++ and other languages. Have a person review the tests for mocks. The check stays not evaluated. |
| The file is in a language that is not inspected, but the test is in a file that Quoin reads | Another file holds the same name. Have the test runner report each test's file: Quoin reads the `file` attribute of a JUnit test case and the `path` member of an entries file. |
| No test function of this name was found | Check that the run's test names come from this source tree. Quoin does not read the folders `spec`, `vendor`, `dist`, `node_modules`, `target` and `site-packages`, and does not find tests that a macro generates. |
| The inspection record does not say which tests it read | An earlier version of Quoin wrote the record. Run `quoin evidence inspect-mocks` again. |
| The newest run reports it and the inspection does not name it | The suite ran again with new tests. Run `quoin evidence inspect-mocks` again. |

When you run the command again with `--timestamp`, use a new time. Quoin keeps
each record and refuses a different one at the same time.

Results that do not come from test functions, such as an FSL monitor run, an
evaluation or a mutation score, are never listed as not inspected.
