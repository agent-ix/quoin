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
  - press_test::test_press_stops: its test can be in tests/press_test.c, which is in a language that is not inspected
```

The text output lists at most 20 of these tests. `--json` lists all of them under
`tests.notInspected`. The command still exits 0; `quoin evidence audit --strict`
is the check that fails.

## Record results that can be inspected

Quoin inspects a test only when the recorded result leads to one test function.

- **Give `--tool` the name of the test runner**, such as `cargo-nextest 0.9.100`,
  `pytest 8.3.2` or `vitest 3.2.4`. Quoin then looks only at tests in the runner's
  language. Results of CTest, GoogleTest, Unity and CppUTest are never inspected.
  With any other name, Quoin looks at all four languages, and a test whose name
  a C file could also define is not inspected.
- **Keep the classes, modules and `describe` titles** in the test names. All of
  them must match the source.
- **Record each file with its path relative to the repository or to the package
  folder.** A package folder holds a `Cargo.toml`, `package.json`,
  `pyproject.toml`, `setup.py`, `setup.cfg`, `pytest.ini` or `tox.ini`. For
  Playwright, a path relative to the `testDir` of its config also works when
  `testDir` is a plain string. Quoin does not read a computed `testDir`, Jest's
  `rootDir`, Vitest's `root` or pytest's `rootdir`. An absolute path works only
  inside the repository.

The JUnit adapter reads a test's file from the `file` attribute of its test case.
An entries file has a `path` member for it. Vitest and Playwright put the file in
the class name, which works as well.

## Act on a test that was not inspected

"Not inspected" says nothing about the test itself. Quoin did not find or could
not read its source, so it cannot say whether the test uses a mock. The audit
lists the criterion under the checks that were not evaluated, does not count it as
healthy, and exits nonzero with `--strict`. Other criteria of the suite are not
affected.

| Message | What to do |
| --- | --- |
| Its test is in a language that is not inspected | Quoin has no inspection for C, C++ and other languages. Have a person review the tests for mocks. The check stays not evaluated. |
| Its test can be in a file whose language is not inspected, but the test is in a file that Quoin reads | Both files hold the name. Record the test runner's name with `--tool`, or the test's file. |
| The file was not read | Record the path relative to the repository or to the package folder. Quoin does not read the folders `spec`, `vendor`, `dist`, `node_modules`, `target` and `site-packages`. |
| The path is outside this repository | The results come from another folder or machine. Record them with relative paths. |
| No test function of this name was found | Check that the run's test names come from this source tree. Quoin does not find tests that a macro generates or that a Python class inherits. For a title that the source does not show, such as `it.each(rows)('%s')` or `it(NAME, ...)`, record the test's file: only the file can lead to such a test. |
| Several tests have this name | At least one of them uses a stand-in, and Quoin cannot tell which test ran. Record the test's file or its classes, or give the tests different names. |
| Where its test ends could not be determined | Quoin lost track of a quote or a bracket in that file. Have a person review the test. |
| The inspection record does not say which tests it read | An earlier version of Quoin wrote the record. Run `quoin evidence inspect-mocks` again. |
| The newest run reports it and the inspection does not name it | The suite ran again with new tests. Run `quoin evidence inspect-mocks` again. |

When you run the command again with `--timestamp`, use a new time. Quoin keeps
each record and refuses a different one at the same time.

## Results that need no test source

Some results do not come from test functions, and are never listed as not
inspected:

- results of a run recorded with `--kind` `Analysis`, `Compile`, `Eval`,
  `Inspection`, `Manual` or `Static`
- results of a proof tool, such as `--tool "cargo-kani 0.55.0"`
- results of an FSL monitor, a policy analysis or an SBOM tool, and mutation scores

Quoin takes the kind and the tool as you record them. If you record tests with
`--kind Static` and a tool name that Quoin does not know, such as `make 4.4.1`,
their mocks are not checked and the audit does not report it. Only the command
shows it: `tests inspected: none; the newest run holds no result of a test function`.
Under the name of a test runner that Quoin knows, the kind makes no difference: the
tests are checked. The name `cargo` alone covers both `cargo test` and
`cargo clippy`, so there the kind decides.

The suite still needs an inspection. Run `quoin evidence inspect-mocks` for it once.

## Update every user of a shared store

Versions of Quoin up to 0.53.0 cannot read the inspection records that later
versions write. Update everyone who uses the same evidence store, and its CI jobs,
at the same time. With a newer record in the store, an older version audits the
suite as if nobody had inspected it:

```text
[not-evaluated] mocked-confirmation: FR-001-AC-1: no current mock inspection exists for press. Run quoin evidence inspect-mocks for each suite.
```

When you then run that command with the older version, it fails and writes nothing:

```text
Error: native runtime evidence.inspect_mocks failed: CORE_REFUSED: unreadable existing evidence record at mock-inspections/press/2026-12-22T00~3A00~3A02Z.json; no bytes were changed
```

A newer version reads the records of older ones. It reports their tests as not
evaluated until `quoin evidence inspect-mocks` runs again.
