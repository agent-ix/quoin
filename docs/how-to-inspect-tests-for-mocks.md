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

Record the run, then inspect, then audit. The inspection compares the test source
with the suite's newest run, and speaks for that run only. Inspect again after
every recorded run: until then, the audit does not evaluate the suite's tests.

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

### Python stand-ins

In a Python test, its decorators included, the search knows:

- `Mock`, `MagicMock`, `AsyncMock`, `PropertyMock`, `NonCallableMock`,
  `NonCallableMagicMock` and `create_autospec`;
- `patch`, `patch.object`, `patch.dict` and `patch.multiple`, imported from
  `unittest.mock` or `mock`, or called on `mock` or a `mocker` fixture;
- `mocker.stub`;
- `monkeypatch.setattr`, `setitem`, `delattr` and `delitem`, also on a name from
  `monkeypatch.context()`.

`monkeypatch.setenv`, `delenv`, `chdir` and `syspath_prepend` set up the test and
are not stand-ins.

## Record results that can be inspected

Quoin inspects a test only when the recorded result leads to one test function.

- **Record a run of whole test files.** A stand-in in a test that the run does not
  report, because of a filter for example, leaves the other tests of its file not
  inspected. So does one in a test whose result fits several tests by name.
- **Give `--tool` the name of the test runner**, such as `cargo-nextest 0.9.100`,
  `pytest 8.3.2`, `vitest 3.2.4` or `node 22.22.1`. Quoin then looks only at tests in the runner's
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
| Its test can be in a file whose language is not inspected, but the test is in a file that Quoin reads | Both files hold the name, so the test in C, for example, can be the one that ran. If the test that Quoin reads uses a stand-in, the other tests of its file are not inspected either. Record the test runner's name with `--tool`, or the test's file. |
| The file was not read | Record the path relative to the repository or to the package folder. Quoin does not read the folders `spec`, `vendor`, `dist`, `node_modules`, `target` and `site-packages`. |
| The path is outside this repository | The results come from another folder or machine. Record them with relative paths. |
| No test function of this name was found | Check that the run's test names come from this source tree. Quoin does not find tests that a macro generates or that a Python class inherits. For a title that the source does not show, such as `it.each(rows)('%s')` or `it(NAME, ...)`, record the test's file: only the file can lead to such a test. |
| Several tests have this name | At least one of them uses a stand-in, and Quoin cannot tell which test ran. The other tests in the file of that stand-in are not inspected either. Record the test's file, module or class, or give the tests different names. |
| Where its test ends could not be determined | The body of the test is a function defined elsewhere, or Quoin lost track of a quote or a bracket in that file. Write the body in the call of the test, or have a person review it. |
| A file uses a stand-in that is in no test known to have run | The tests of this file may confirm the stand-in and not the real thing. See [Act on a stand-in outside the tests](#act-on-a-stand-in-outside-the-tests). |
| The inspection record does not say which tests it read | An earlier version of Quoin wrote the record. Run `quoin evidence inspect-mocks` again. |
| The inspection does not cover the suite's newest run | The suite ran again after the inspection. Run `quoin evidence inspect-mocks` again. |

When you run the command again with `--timestamp`, use a new time. Quoin keeps
each record and refuses a different one at the same time.

## Act on a stand-in outside the tests

```text
- press::stops: src/press.rs:12 uses a stand-in that is in no test known to have run, so this test may confirm the stand-in and not the real thing
```

No result of the recorded run shows that a test around that line ran. Any test of
the file can depend on the stand-in, so none of them counts as healthy. Look at the
line first. It is one of these:

- **Set-up code or a helper.** A function named like a test is one of them when it
  has no result of its own, such as a pytest fixture `test_press`, or a test around
  `t.test(...)` that Node's report leaves out.
- **A test that the run did not report**, because a filter left it out, it belongs
  to another suite, or it is switched off and the runner says nothing of it. Record
  a run of the whole file, then inspect again. A test that the run reports as
  skipped is enough.
- **A test that shares its name with another one**, such as `test_press` in two
  files or in a C file, while the result gives only that name. Record the test's
  file, module or class. If a C file holds the name, record the test's file or the
  test runner's name with `--tool`.
- **A test that Quoin did not recognize**, such as one registered through a wrapper
  of `it`, or one with a title that the source does not show. For such a title,
  record the test's file.

In every other case, have a person look at the tests that use the stand-in, then
choose:

- **The stand-in replaces what the criterion is about.** Give the criterion a test
  that runs the real thing, in a file without such a stand-in.
- **The stand-in is harmless for the criterion**, such as a fake clock in a test of
  a parser. Create it inside each test function that needs it. Quoin then records
  it for that test, and the audit compares its name with the words of the
  criterion. It reports the test when they match.

From v0.54.0, the audit also compares the words inside a name. `MockBrake::new()`
and `mock_brake` both match a criterion about the brake, and so does
`MockBrakeController::new()`. A plural is another word:
`MockBrakes::new()` does not match "brake".

Do not move the stand-in to a helper in another file. The message goes away, but
the tests still depend on the stand-in, and Quoin no longer sees it.

There is no way to accept such a stand-in in the audit. A
[waiver](how-to-record-inspections-and-waivers.md) covers only criteria with the
verification method `Inspection`, and does not change this check.

## Results that need no test source

Some results do not come from test functions, and are never listed as not
inspected:

- results of an FSL monitor, a policy analysis or an SBOM tool, and mutation scores
- results of a proof tool, such as `--tool "cargo-kani 0.55.0"`, that lead to no
  test function
- results of a run recorded with `--kind` `Analysis`, `Compile`, `Eval`,
  `Inspection`, `Manual` or `Static`, that lead to no test function

A kind given by mistake hides no test that Quoin finds. If you record a test run
with `--kind Static`, Quoin still inspects each result that leads to a test
function, and still lists a result whose name a C file could define. Under the
name of a test runner that Quoin knows, the kind makes no difference at all.

The suite still needs an inspection. Run `quoin evidence inspect-mocks` for it
after each recorded run.

## What an inspected test can still hide

"Inspected" means that the search found no stand-in it knows. A person still has
to look for these:

- **Other forms of a mock.** The search knows a call on a type whose name starts
  with `Mock`, `Fake`, `Stub` or `Spy`, such as `MockClock::new()`, a call such as
  `Policy.allow()` or `Check::success()`, and in Python the forms listed under
  [Python stand-ins](#python-stand-ins). It does not know `BrakeMock::new()`,
  whose type name does not start with one of these words, nor `MockPress(1)`,
  `jest.fn()`, `jest.mock("./press")` or `vi.mock("./press")`. In Python it does
  not know `mocker.async_stub`, a name from `pytest.MonkeyPatch.context()`, or a
  name that an import renames, such as `from unittest.mock import patch as fake`.
- **Code in other files.** Set-up code, fixtures and helpers that a test uses from
  another file, such as `conftest.py` or `tests/common/mod.rs`, are not followed.
  A stand-in that moves from the test's file to such a file takes the message away
  and leaves the problem.
- **A fixture or helper with the name of a test that Quoin does not find.** When a
  Python class inherits `test_press`, for example, and a fixture `test_press` is the
  only function of that name, Quoin takes the fixture for the test that ran. Record
  the test's file or its class.
- **Namesakes under a tool that Quoin does not know.** If a shell script reports a
  test with the name of a Rust function, Quoin inspects the Rust function. Record
  the test runner's name with `--tool`, or the test's file.
- **Tests that lead to no source under an exempt kind or a proof tool**, such as
  tests that a macro generates. Record them under their test runner's name.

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
