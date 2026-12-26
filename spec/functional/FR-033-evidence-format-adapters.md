---
id: FR-033
title: "Evidence format adapters"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
---
# FR-033: Evidence format adapters

## Description

`quoin evidence record --results` parsed exactly one hardcoded shape:
`{entries: [{symbol, outcome, traceIds}]}`. There was no dispatch, no registry, and no plugin
point, so every consumer had to transform their tool's output by hand before quoin would read it.

quoin SHALL accept an **adapter**: a pure function from raw tool output to run entries.

### The contract is narrow on purpose

| Rule | Why |
|---|---|
| **Pure over text.** No filesystem beyond the input, no subprocess, no network. | An adapter that could run the tool would make `quoin evidence record` a test runner, and a transcript nobody can trust. ADR-0011 invariant 1: quoin transcribes; the consumer's CI executes. |
| **No verdict.** An adapter reports what the tool said. | Whether a result is *acceptable* is the auditor's and the consumer gate's decision. An adapter that synthesized pass/fail from a threshold would leak verdict policy into the intake layer, where nobody would look for it. |

A JSON report or JSON line in which any object repeats a member name is refused by every adapter that reads JSON, naming the member, and nothing is stored, because a reader that keeps the last one can turn a failure into a pass.

### The registry is data, and an unknown name is an error

Adapters are registered in a list keyed by the tool identifiers they claim, matched against the
suite's declared `tool`. `--adapter` overrides. Nothing is hardcoded to `agent-ix` repositories,
and the normalized shape stays available as `entries` so a consumer whose tool no adapter reads can
still write evidence by hand — the registry is a convenience, never a gate on recording.

An **unknown** `--adapter` SHALL be an error naming the available adapters, never a silent fall back
to the default. Falling back would parse a JUnit file as normalized JSON and fail with a complaint
about JSON shape, sending the reader to look at their XML instead of at their typo.

### An adapter does not name the evidence kind

`evidenceKind` exists on the result but the shipped adapters leave it unset, and that is a decision
rather than an omission.

**A JUnit XML file is emitted by unit, integration and end-to-end suites alike.** An adapter
answering "Unit" would assert something the format does not contain. The kind is declared by the
suite registry's `Evidence Kind` column and passed with `--kind`; that is where the vocabulary lives
and where it stays. Minting a mapping here would create a **fourth** copy of a vocabulary that
already exists in the catalog, the Test Matrix `Type` column, and the suite registry — in a
different repository, where the two tests holding the first three honest cannot see it.

The field remains on the contract because an external adapter for a genuinely single-purpose tool
may legitimately know.

### Three formats, three corners of the contract

- **JUnit XML** — the common case. The real work is `classname` + `name` → the qualified name the
  symbol extractor emits (`tests::corpus::tc001`, or `Plant.PumpTests.Stops` for C#, Java and C++). A tool's own test name is **not** a symbol
  identity; an adapter that skipped this would write a store whose entries match no declared symbol,
  and every obligation would read as unmatched while looking recorded.
- **cargo-mutants** — a format with a native `score`, the proof that the contract carries more than
  pass/fail. Stryker and mutmut are read the same way; see "Mutation reports" below.
- **lcov and Cobertura** — read by adapters of their own kind, which return no run entries. See below.

### Why coverage is not a `RunEntry`

The ticket asked this to be resolved rather than assumed, and the answer is that it does not fit.

`RunEntry.symbol` is *a test symbol*: the join between what a tool reports and what the matrix
declares. **Coverage is a measurement about production code**, not an outcome of a test symbol, and
lcov has no `outcome` at all. The two ways to force it are both wrong: synthesizing pass/fail from a
threshold leaks verdict policy into the adapter, and inventing a neutral outcome asserts a result
the tool never produced.

Coverage is therefore recorded as evidence of its own kind, by the `lcov` and `cobertura` adapters of
[FR-290](./FR-290-line-and-branch-coverage-evidence.md).

`cargo-mutants` sits on the same boundary and is included anyway, with its meaning stated: its
entries name **production** functions (`src/path.rs::function`), so they record a measured fact and
bind to no obligation until a requirement→production-code relation exists
(`agent-ix/quire-rs#171`). That is the honest state, not a convenient one.

### A JUnit report is read as XML, all or nothing

The JUnit adapter parses the report with an XML parser. Element names and the structure of the
document decide what a case is and what its outcome is, never text: `<failure>` inside a CDATA
block, a comment, `system-out` or a title is text. An element is known by its local name, whatever
its namespace prefix. Every `<testcase>` element is a case, at any depth of suites.

A report that cannot be read completely is refused and none of it is stored. The refusal names the
results file, the line, the column and the reason. A report is refused when:

- it is not well-formed XML: an element that is not closed or does not match its end tag, text or a
  second element outside the root, a repeated attribute, a `<` in an attribute value, a reference to
  an entity that XML does not predefine, or a character XML does not allow. A raw control character,
  such as a terminal colour code, is named with its position, and the message says how to stop
  Node's reporter from writing colour codes;
- it is not UTF-8, or it declares another encoding and holds more than ASCII;
- it has a DOCTYPE with an internal subset, which is where entities are defined. No DTD and no
  external entity is read;
- it is larger than 64 MiB or nests elements more than 64 deep.

Outcome of a case, the first line that applies. "The word" is the `status` or the `result`
attribute of the case, compared without case and without surrounding blanks; an empty one says
nothing. Another attribute whose name is one of the words and whose value is `true` says the same
as that word: Eclipse writes `ignored="true"` and `incomplete="true"` on a case that did not run.

| The report says | Outcome |
| --- | --- |
| A word that is not in this table, and none of the elements named below inside the case | the report is refused, and the message names the word and the case |
| An `<error>` or `<rerunError>` element inside the case, or the word `error`, `errored`, `broken`, `cancelled`, `canceled`, `cleanup_error`, `hook_error`, `interrupted`, `panicked` or `stopped` | `error` |
| A `<failure>` or `<rerunFailure>` element inside the case, or the word `fail`, `failed`, `failure`, `0`, `aborted`, `bfail`, `timedout`, `timeout` or `xpass` | `fail` |
| A `<skipped>`, `<aborted>` or `<warning>` element inside the case, or the word `skip`, `skipped`, `disabled`, `ignored`, `incomplete`, `inconclusive`, `not_run`, `notexecuted`, `notrun`, `notrunnable`, `pending`, `suppressed`, `undefined`, `untested`, `warning` or `xfail` | `skip` |
| None of these, and no word or the word `run`, `completed`, `pass`, `passed`, `success`, `successful`, `ok`, `1` or `bpass` | `pass` |

The words are those that GoogleTest, Abseil, CTest, doctest, Catch2, Bazel, Ginkgo, Criterion,
Pester, behave, Behat, Qt Test, utPLSQL, Katalon, Maestro, trx2junit (`1` and `0`) and the NUnit
transform to JUnit write, the outcome names of MSTest, and common spellings of the same. `warning`,
`inconclusive` and `incomplete` are results without a verdict, so they are not a pass. A word that
is not in the table is never stored as a pass. On a case that holds one of the elements in the
table it is ignored.

PHPUnit 8 and 9 write `<warning>` for a test that gave no clean result, for example one whose data
provider is broken, so that it never ran. PHPUnit counts it under `warnings`, not under `failures`
or `errors`, and does not call the run successful, so the case is not a pass and is stored as
`skip`. Eclipse reads `<aborted>` as `<skipped>`.

`<flakyFailure>` and `<flakyError>` record failed attempts of a test that passed in the end and do
not change the outcome. Surefire writes `<rerunFailure>` and `<rerunError>` for each later attempt
that failed again, beside the `<failure>` or `<error>` of the first one, and only for a test that
never passed. A case that holds one is therefore failed or errored even without that element.

A mark that Quoin does not know does not pass in silence. A case that would be stored as `pass` is
recorded with a warning that names what was not understood when it holds:

- a child element other than those above, `<system-out>`, `<system-err>`, `<properties>` and
  `<property>`;
- an attribute whose name is a word for `error`, `fail` or `skip` and whose value is neither `true`,
  nor `false` or `no`, nor empty, nor a number;
- an attribute whose name is a word for `pass`, or `executed`, and whose value is `false` or `no`;
- any other attribute whose value is a word for `error`, `fail` or `skip`, except a number and the
  attributes that hold names: `name`, `classname`, `class`, `file`, `group`, `type_param`,
  `value_param`, `displayname`, `parameters` and `uniqueid`.

Other attributes are not reported: writers use them freely, and GoogleTest once wrote recorded
properties as attributes.

The reader cannot see what a report does not state:

- Jest, through jest-junit, writes `test.todo` as a case with no mark, so it is stored as `pass`.
  The only sign is a `tests` count that is lower than the number of cases. A test file that Jest
  could not load is missing from the cases and from the counts, unless the setting
  `reportTestSuiteErrors` of jest-junit is `"true"`.
- Node writes a test that has subtests as a suite. When the test itself fails and its subtests
  pass, no element states the failure.

An `<error>`, `<failure>` or `<skipped>` element outside every case is refused: the report states a
result that no entry would carry.

No case is left out without a message. A case whose symbol is empty, because the report names
neither `classname` nor `name` or because nothing is left of the name after the pytest mapping
below, is handled by its outcome. If it failed or errored, the report is refused, because no entry
could name the failure. Otherwise it is stored and a warning names its position on stderr. Its
symbol is then its `classname` and `name` joined by the `::` rule, or `(unnamed test case)` when it
has neither. The rule writes the dots of a `classname` as `::` also when there is no `name`:
`classname="tests.test_yaml"` alone is `tests::test_yaml`, in the entry and in every message.

A `<testsuite>` or `<testsuites>` element may declare `tests`, `failures`, `errors`, `skipped` and
`disabled`. Writers count differently. Some count the direct children of a suite, a nested suite
counting as one, and some every case below it. Some count subtests (pytest 9), a teardown error as
a further test (pytest), assertions (doctest, Catch2), every attempt of a repeated test (Gradle),
or an ignored test that they do not list (Rust's libtest). PHPUnit 8 and 9 count a case with a
`<warning>` in the attribute `warnings` and not in `skipped`. A declared count that differs from the
cases therefore does not prove that one is missing, and a file that was cut off is already refused
as not well-formed.

- A suite that declares one or more failures or errors while nothing below it shows one is refused,
  because the failed test cannot be named. A failure or an error is shown by a case whose outcome is
  `fail` or `error`, or that holds a `<failure>`, `<error>`, `<flakyFailure>`, `<flakyError>`,
  `<rerunFailure>` or `<rerunError>` element. The rule holds for each suite element by itself: a
  failure in one suite does not explain what another suite declares, and a root that declares a
  failure which no suite below it shows is refused as well.
- There is one exception. A root `<testsuites>` that declares errors and `failures="0"`, whose
  cases all stand in suites below it, is recorded with a warning when no suite below declares a
  failure or an error and no case shows one. gotestsum counts in the `errors` of its root the lines
  that `go` writes to stderr, such as a compiler warning, and they are no test result.
- Any other declared count that is higher or lower than the cases show is recorded. A warning names
  the element and both numbers on stderr, and the exit status does not change. Counts that one of
  the ways of counting above explains, direct children or everything below, give no warning. Cases
  that did not run are compared with the sum of `skipped`, `disabled` and `warnings`, so a complete
  PHPUnit report gives none. The
  warning for a `tests` count that is lower than the number of cases says that a case stored as
  `pass` may not have run.
- A `failures` or `errors` value that is not a whole number may declare a failure, so it is refused
  under the same condition and is a warning otherwise. For the other counts it is a warning.

At most ten warnings of a kind are listed, and a closing line says how many of that kind are left
out. The kinds, in the order they are written, are: a case stored as `pass` that may state another
result, a case without a usable name, and a count. Many warnings of one kind therefore never hide
another kind.

### Mutation reports

Four adapters read a mutation report: `cargo-mutants`, `stryker`, `mutmut` and `gremlins`. Each sorts
the mutants of its tool into the same three classes, and one rule makes the entries from the classes.
The table below gives the first three; the `gremlins` statuses follow it.

| Class | Meaning | cargo-mutants | Stryker | mutmut |
| --- | --- | --- | --- | --- |
| Killed | A test failed because of the mutant | `CaughtMutant` | `Killed` | `killed` |
| Survived | The mutant could run and no test failed because of it | `MissedMutant`, `Timeout` | `Survived`, `NoCoverage`, `Timeout` | `survived`, `no tests`, `timeout`, `suspicious`, `segfault` |
| Outside the ratio | The mutant says nothing about the tests | `Unviable` | `CompileError`, `RuntimeError`, `Ignored` | `skipped`, `caught by type check` |

- The score of a unit SHALL be killed / (killed + survived), labelled `metric: mutation-score`. The
  outcome is `fail` when a mutant of the unit survived and `pass` otherwise. A unit whose mutants are
  all outside the ratio has no entry.
- A mutant that no test reaches SHALL count as survived.
- A status that says that the run is not complete, which is `Pending` in Stryker and `not checked` or
  `check was interrupted by user` in mutmut, SHALL refuse the report. So SHALL a status that the table
  does not list.
- A report without one mutant in the ratio SHALL be refused.
- An entry SHALL carry no trace id and no evidence kind, like a cargo-mutants entry. The survivors of
  an entry follow the bounds of [FR-039](./FR-039-mutation-score-threshold.md).

**How a score reaches the floor.** An entry of a mutation adapter (these three and `gremlins`) binds
nothing, and `--discharges` is refused for them. The mutation run is recorded in a suite of its own with `--measured-suite`, which
names the suite whose tests it ran ([FR-030](./FR-030-evidence-store.md)); the floor then reads its
scores for the criteria bound to that suite ([FR-039](./FR-039-mutation-score-threshold.md)). Without
the option the scores are kept and reach no floor. Recording the mutation run in the suite of the
tests is no way out: it becomes the newest run of that suite, the bound tests are absent from it, and
the audit reports `vacuous-evidence`. One mutation suite measures one test suite: a later run of the
mutation suite that names another test suite leaves the first one unmeasured again.

Stryker and mutmut count a timeout as detected in their own score, and mutmut counts a mutant that
only its type check caught as not killed. Quoin's score can therefore differ from the one the tool
prints. A timeout never raises it.

**Stryker.** The adapter reads the JSON report (`reports/mutation/mutation.json`) of the
mutation-testing report schema, `schemaVersion` 1 or 2 with any minor number. The report names the file
of a mutant and no function, so the unit is the file: the entry's symbol and `path` are the path as the
report writes it, relative to the project root. A survivor keeps the start line, the mutator and the
replacement; `NoCoverage` and `Timeout` are named in its text. An absolute path, a path with a `..`
segment, a file listed twice, a mutant id repeated in one file and a mutant without a status or a start
line are refused.

**Gremlins.** The `gremlins` adapter reads the JSON report of `gremlins unleash -o`, `schema_version`
1. It sorts the mutants by the classes above:

| Status | Counts as |
| --- | --- |
| `KILLED` | killed |
| `LIVED`, `TIMED OUT`, `NOT COVERED`, `FLAKY` | survived; `NOT COVERED` is a mutant that no test reaches, as Stryker's `NoCoverage` |
| `NOT VIABLE`, `SKIPPED` | outside the ratio: the mutant did not compile or was not run |
| `ERRORED`, `RUN TIMED OUT`, `RUNNABLE`, any other word | the report is refused |

The unit is one function of one file: the `function` that the report writes (`Pump.Start` for a method,
and the name of the variable for a mutant in a package-level `var`). The entry's symbol is
`<file>::<function>` and its `path` is the file. A survivor keeps the line, the mutator type and the
status when it is not `LIVED`. A report is refused when it is empty or no JSON, has a `schema_version`
other than 1 or none, has no `go_module`, has a `baseline_verified` that is not `true`, lists no file,
has a mutant without a `function`, `id`, status or line, repeats a mutant id, has no mutant in the
ratio, or states a `mutants_*` total that differs from the mutants it lists. A failed coverage run of
Gremlins exits 1 and writes no report.

**Gremlins paths.** Gremlins writes `file_name` relative to the module or to the argument of the run, so
it is not used. The file of a mutant is the part of its `id` before the first `:`, relative to the
module. The adapter reads no source. `quoin evidence record` SHALL join that file to the folder of the
`go.mod` below the repository root whose `module` line is the report's `go_module`; `vendor`,
`testdata` and folders that start with `.` or `_` are not searched. The entry's symbol and `path` use
the joined repository path. The report is refused, with the module or the path named, when no such
`go.mod` or more than one exists, when an `id` names a path outside the module, or when a joined path
is no file in the repository.

**mutmut.** mutmut 3 writes no report file with a result for each mutant: `mutmut export-cicd-stats`
writes run totals only. The adapter reads the text of `mutmut results --all true`, one
`<mutant name>: <status>` line for each mutant. The unit is the function that the mutant name states:
`dosing.calc.x_clamp__mutmut_1` is `dosing.calc.clamp`, and `dosing.calc.xǁDoseǁtotal__mutmut_2` is
`dosing.calc.Dose.total`. The name holds a module and not a file, so the entry has no `path`, and a
survivor keeps the mutant name, which `mutmut show` accepts, with its status and no line. A text
without a final line end, a line of another form, a mutant listed twice and a function whose mutant
numbers do not run from 1 without a gap are refused. A text without one killed mutant is refused too,
because `mutmut results` without `--all true` leaves the killed ones out; the message names both
causes, the missing option and a run that killed nothing.

The text states no total, so a text that was cut at the end of any line cannot be told from a complete
one. What is lost can be a survivor: when only `f__mutmut_1: killed` is left of a function whose second
mutant survived, the function has the score 1. `quoin evidence record --help` and the how-to page SHALL
say so and SHALL tell the user to write the output of the command to a file directly and to compare its
number of lines with the `total` of `mutmut export-cicd-stats`.

### A pytest case maps to the Python extractor's symbol

The Python extractor names a test `Class.method` under a class and the bare function
name at module level; the module is never a prefix and only a class is a scope
(FR-120). The pytest mapping applies when the run is recorded with the suite's
declared `--tool`, matched the way adapter selection matches any tool claim
(FR-033-AC-1): the lower-cased tool contains `pytest`, so a versioned `pytest 8.3.2`
selects it. The JUnit parser receives the declared tool for this mapping. The mapping is never chosen by inspecting the report's attributes: pytest's default JUnit
output carries no `file` attribute. Any other tool uses the `::` rule above, except as the gotestsum and Node.js sections below state. For a
pytest case the symbol is built in this order:

1. When `classname` equals `name`, the name is taken as written, with no further
   rewriting. This is the form a FR-120 emitter writes.
2. Otherwise `name` loses a trailing `[...]`, and `classname` is split on `.`. The
   first segment beginning with `Test` and every segment after it are the enclosing
   classes, joined to the name with `.`. The segments before it are the module path
   and never appear in the symbol.
3. When no segment begins with `Test`, or `classname` is empty, the symbol is the
   name alone: a module-level function.

A project that sets non-default `python_classes`, and any class collected through
`unittest.TestCase` whatever its name, are out of scope: such classes are not
recognised, and their cases are recorded as module-level functions.

The report names the module of each case in `classname`, relative to pytest's root
directory, and its `file` attribute, when it writes one, is relative to it as well. The
adapter hands the file over as the module file of the entry: a relative `file`, or the
one of `classname` (`tests.test_bolus` is `tests/test_bolus.py`). `quoin evidence record`
finds the source file that it means. An absolute `file` is read as every other path.

One `<testsuite>` is one run of pytest, and it has one root directory. The directories
that can be the root are the repository root and each folder above a source file that
Quoin knows. When none of them holds a module file of the run, or the folder of the
repository has the name of the first part of a module file, pytest can also have run
above the repository. A root directory fits when it holds every module file of the run
that one of them holds, whether or not Quire lists a test in it.

- When exactly one root directory fits, it decides for every case of the run.
- When several fit, the path of each case is unclear (`**/` and the module file, FR-030),
  so the result is ambiguous. It does not matter in which of their files Quire lists a
  test of the symbol, because a file can hold a test that Quire does not list, for
  example an imported one.
- When none fits, the modules of the run contradict each other, and the path of each case
  is unclear.

A module file that no root directory holds stays as reported. A case whose symbol the
source does not hold gets no path from its module, and keeps its `file`.

The same rule holds for the relative `file` of a case in the JUnit report of any other
tool, for example Jest. There the whole report is one run, because such a tool writes one
`<testsuite>` for each file. An absolute `file`, and one with `..`, is read as in every
other format.

A pytest case obtains trace ids from the `trace` property that the FR-120 emitter
writes from the `trace` marker on the test. A case without the property has none.
The store therefore detects an unbound run from the entries alone: a case id
that the specification does not declare is unmatched (FR-030-AC-32), and a run in which no case has
an id and no case's test carries the tag of a criterion in the source is an error
(FR-030-AC-33).

### A gotestsum case maps to the Go test name

gotestsum writes the import path of the package as `classname` and `TestX/sub` as the `name` of a
subtest. The extractor names a Go test by its function alone. When the declared `--tool` contains
`gotestsum`, compared without case, the symbol of a case SHALL be the part of `name` before the first
`/`, and `classname` is dropped. The mapping is chosen by the tool, never by a property of the report,
as for pytest. A case with an empty `name` keeps the `::` rule. The report names no file, so the case
has no `path`, and a name that several files hold gives the ambiguity report of FR-030-AC-18. A result
file of the Go trace runner ([FR-120](./FR-120-trace-marks-in-test-result-output.md)) already holds the
symbol and the file, and is not recorded under this tool name.

gotestsum writes no trace id. The case still joins the Go test of its symbol, so the recording binds
the criteria that the source tags of that test name, and `quoin evidence record` exits 0. A run whose
tests carry no criterion's tag exits 1 with the line of FR-030-AC-33.

### A Node.js case maps to the test title

The reporter of the Node.js test runner writes `classname="test"` on every case, which names nothing
in the source. When the declared `--tool` is named `node`, compared without case, the symbol of a case
whose `classname` is `test` SHALL be its `name` alone, as the TypeScript extractor names the test.
A case with another `classname` keeps the `::` rule. The mapping is chosen by the tool, as for pytest.

### A test with several cases is one result

A test is bound by its name, so its cases together say what became of it. One passing case of a
parameterized test SHALL NOT stand for a case of it that failed or was skipped.

Cases are of one test when they have the same `file`, class and name, once the part that marks the
instance is taken off:

| The case | Instance part, which is no part of the test |
|---|---|
| has a `value_param` attribute (GoogleTest `TEST_P`): `classname="Inst/Suite"` or `Suite`, `name="Test/0"` | the instantiation `Inst/` and the parameter `/0` |
| has a `type_param` attribute (GoogleTest `TYPED_TEST`, `TYPED_TEST_P`): `classname="Suite/0"` or `Inst/Suite/0`, `name="Test"` | the instantiation `Inst/` and the type `/0` |
| is recorded under `pytest`: `name="test_stops[1]"` | `[1]` |
| is recorded under `gotestsum`: `name="TestStops/above"` | `/above` |
| any other: `name="Stops(1)"`, `Stops (1)`, `test_off (lamp=1)` or `stops(int)[1]` | from the first `(` |

In the last row the class and name are read as the dotted name of FR-033-AC-38, where the case
has both, so two cases that can bind under one name are of one test. A title that differs from
another only from a `(`, such as `stops (cold)` and `stops (warm)`, is of one test with it.

Where a case of a test did not pass, each case of that test that passed SHALL be recorded as
`skip`: it is no evidence that the test passed, and it did not fail itself. A case that did not pass
keeps its own outcome. The same holds for one case that the report lists twice. The reader names on
stderr how many passed cases it records as skipped. Cases without a name are of no test.

### A nextest report names tests, not criteria (interim)

**Interim.** [ADR-100](../adrs/ADR-100-execution-evidence-is-emitted-by-the-run.md) supersedes this annotator: ids are emitted by the run ([FR-120](./FR-120-trace-marks-in-test-result-output.md)), not derived afterward. It is removed when the PLAT-333 Rust emitter lands.

cargo-nextest writes a JUnit report that identifies each test by binary and name and says nothing
about the criteria the test exercises. The tags that say so live in source (`#[trace("FR-002-AC-1", ...)]`),
and only the traceability engine knows their grammar. `quoin-suite-trace` therefore copies the
engine's per-test relation into the report as a `trace` property, and the JUnit adapter reads that
property like any other producer's declared trace ids. A case with no tags is left unchanged, and the
ids come from the engine's relation rather than a second reading of the source. Parsing the tags a second time inside the
adapter would give the tag grammar two owners that can drift apart; an unannotated report would
record every run as bound to nothing.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-033-AC-1 | An adapter is selected by `--adapter`, else by the suite's declared `--tool`, else the normalized `entries` shape. | Test |
| FR-033-AC-2 | An unknown `--adapter` is an error naming the available adapters, never a silent fall back. | Test |
| FR-033-AC-3 | Adapters are registered as data, each carrying a name, a summary and a parse function. | Test |
| FR-033-AC-4 | JUnit `classname` + `name` map to the qualified name the symbol extractor emits, without doubling a classname that already ends with the member. | Test |
| FR-033-AC-5 | Every JUnit outcome class is read — `error` outranks `failure` outranks `skipped` — along with declared trace ids. | Test |
| FR-033-AC-6 | The JUnit adapter names **no** evidence kind, because the format does not carry one. | Test |
| FR-033-AC-7 | Input carrying no `<testcase>` is an error, not an empty run; a case with neither `classname` nor `name` is stored as `(unnamed test case)`, or refused when it failed (FR-033-AC-20). | Test |
| FR-033-AC-8 | The cargo-mutants adapter produces a per-function `score`, with unviable mutants in neither side of the ratio. | Test |
| FR-033-AC-9 | Outcome reflects the **tool's own** classification, never a threshold. | Test |
| FR-033-AC-10 | Malformed and empty mutation reports and those with a mutant that names no file are rejected; a timed-out mutant counts as survived. | Test |
| FR-033-AC-11 | `quoin evidence record --adapter junit --results <file>` records a JUnit file end to end, preserving symbols and trace ids. | Test |
| FR-033-AC-12 | `quoin evidence record --adapter cargo-mutants` records a mutation report end to end, preserving `score`. | Test |
| FR-033-AC-13 | `quoin evidence record` selects the adapter from `--tool` when none is named. | Test |
| FR-033-AC-14 | `quoin evidence record` still accepts the normalized shape with no adapter at all. | Test |
| FR-033-AC-15 | Interim, removed when the PLAT-333 Rust emitter lands (ADR-100): a cargo-nextest JUnit report annotated by `quoin-suite-trace` carries, on each tagged test case, a `trace` property naming that test's acceptance criteria, so `quoin evidence record --adapter junit` binds the run to them. | Test |
| FR-033-AC-16 | A case recorded with a `--tool` containing `pytest` (case-insensitive, for example `pytest 8.3.2`) is stored under the symbol the Python extractor emits. `classname="tests.test_bolus" name="test_basic"` is `test_basic`; `classname="tests.test_bolus.TestDose" name="test_a[1]"` is `TestDose.test_a`; `classname="tests.TestA.Inner" name="test_b"` is `TestA.Inner.test_b`; `classname="test_basic" name="test_basic"` is `test_basic`, not `test_basic.test_basic`; an empty `classname` gives the name alone. The same case recorded under another tool, other than `gotestsum` (FR-033-AC-39), is stored by the `::` rule. | Test |
| FR-033-AC-17 | A pytest case that carries no `trace` property is recorded with its outcome and no `traceIds`. The run it belongs to is an error under FR-030-AC-33 when no case carries one and no case's test carries the tag of a criterion in the source, and a case id that the specification does not declare is listed as unmatched under FR-030-AC-32. | Test |
| FR-033-AC-18 | A JUnit report is parsed as XML. A `>` in an attribute value, single quotes, character and entity references, CDATA, comments, `system-out` text, nested suites, self-closing cases, namespace prefixes, a byte order mark and CRLF line ends are read by the rules of XML: the stored entries are the cases of the report, each with its own name and outcome. | Test |
| FR-033-AC-19 | A report that cannot be read completely (not well-formed, cut off, unreadable encoding, DOCTYPE with an internal subset, over the size or depth limit) is refused with the results file, line, column and reason, and nothing of it is stored. | Test |
| FR-033-AC-20 | A case's outcome follows the table of this requirement, including a case that the report marks as not run by an attribute, a PHPUnit `<warning>`, and a `<rerunFailure>` or `<rerunError>` without a `<failure>`. A `status` or `result` word that is not in the table, on a case that no child element decides, is refused with the word and the case named. A case stored as `pass` that holds an unknown child element, or an attribute that may state another result, gives a warning that names it. These warnings come first, and warnings about names or counts never displace them. A failure that no entry would carry or name is refused; every other case is stored, one without a usable name under a substitute name and with a warning. | Test |
| FR-033-AC-21 | A suite that declares failures or errors is refused when nothing below it shows a failure, an error, a flaky or a rerun element, unless only the root declares errors, with `failures="0"` and every case in a suite below it. Those errors, and every other declared count that is higher or lower than the cases show, are recorded with a warning on stderr and an unchanged exit status. | Test |
| FR-033-AC-22 | In a pytest report without `file` attributes, two tests of one name in two modules are recorded with the file of each, below the repository root and when pytest ran in a subdirectory. A skipped tagged test beside a passing untagged one of the same name does not bind the criterion, and a passing tagged one binds it, in both orders. With `tests/test_api.py` and `svc/tests/test_api.py` that both hold the test, a report that names only `tests.test_api` binds neither and the recording names both files; one that also names a module that only `svc/` holds is a run in `svc/`, and its pass counts for the test there and never for the one at the root. Two `<testsuite>` elements are judged apart. The same holds for relative `file` attributes, as the family `xunit1` writes them. A case whose module file exists in the root directory is that of this file, also when Quire lists no such test in it: with a skip in `tests/test_api.py` and a pass in `svc/tests/test_api.py`, the tagged test at the root is skipped. When no root directory holds all modules of a run, or more than one does, no case of it counts for a test, also when Quire lists the test in only one of the files. In the report of another tool the relative `file` attributes of all suites tell the root directory in the same way: a pass of `tests/a.rs` in a run in `packages/b` is not one of the tagged test in `tests/a.rs` of the repository. | Test |
| FR-033-AC-23 | An agent-eval result without an id is refused with its position. A cargo-mutants report is refused when its baseline did not succeed, when an outcome cannot be read, or when it counts more caught, missed or timed-out mutants than its outcomes list; a mutant outside any function is an entry under the name of its file. | Test |
| FR-033-AC-24 | A cargo-mutants report that counts more unviable mutants, more mutants that were only built, or more mutants in total than its outcomes list is refused. For a report that is recorded, the answer names the number of unviable mutants, and of mutants that were only built, and says so when the report does not state that the run ended. For every adapter the answer names the number of surviving mutants beyond the 25 that an entry keeps. | Test |
| FR-033-AC-25 | An agent-eval report is refused when its `successRate` does not match its results, when it says `ok: false` and lists no failed scenario, and when a scenario ran 0 times. A `passRate` that cannot be read is named in the answer and the scenario is recorded without a score. | Test |
| FR-033-AC-26 | An agent-eval scenario is refused when its `passRate` is no share of its runs, such as `5/3`, and when it says `ok: true` and fewer runs passed than were made. | Test |
| FR-033-AC-30 | The `stryker` adapter gives one entry for each file with a mutant in the ratio. A file with 10 `Killed`, 6 `Survived` and 6 `NoCoverage` mutants has the score 10/22, `metric: mutation-score`, outcome `fail` and the file as symbol and `path`; `Timeout` counts as survived; `CompileError`, `RuntimeError` and `Ignored` change no score, and a file with only these has no entry. | Test |
| FR-033-AC-31 | The `mutmut` adapter gives one entry for each function, `<module>.<function>` or `<module>.<Class>.<method>`, without a `path`. `survived`, `no tests`, `timeout`, `suspicious` and `segfault` count as survived; `skipped` and `caught by type check` change no score. | Test |
| FR-033-AC-32 | A mutation report is refused, with the reason, when a mutant is `Pending`, `not checked` or `check was interrupted by user`, when a status is in no row of the table, and when no mutant is in the ratio. | Test |
| FR-033-AC-33 | A Stryker report is refused when it is empty, cut off or no JSON, has no `files`, has a `schemaVersion` other than 1 or 2, lists a file twice, repeats a mutant id in one file, has a mutant without a status or start line, or names an absolute path or one with a `..` segment. | Test |
| FR-033-AC-34 | A mutmut text is refused when it is empty, has no final line end, has a line of another form, lists a mutant twice, or when the mutant numbers of a function do not start at 1 or have a gap. A text without a killed mutant is refused with a message that names `--all true` and a run that killed nothing; the output of `mutmut results` without `--all true` is such a text. | Test |
| FR-033-AC-35 | `quoin evidence record` with `--tool "stryker 10.2.0"` or `--tool "mutmut 3.10.0"` selects the adapter and stores the score, the metric and the survivors of a real report; the entries carry no trace id, `--discharges` is refused, and a refused report leaves the store unchanged. | Test |
| FR-033-AC-36 | Each entry of a Stryker or mutmut report carries its score with `metric: mutation-score`, and recording the report leaves the bindings of the store unchanged. Recorded with `--measured-suite` naming the suite bound to a criterion, a report of `cargo-mutants`, `stryker`, `mutmut` or `gremlins` gives its scores to the mutation floor of that criterion (FR-039-AC-18). | Test |
| FR-033-AC-37 | `quoin evidence record --help` and the how-to page state that a mutmut text cut at the end of a line is accepted, that a survivor can be lost by it, and how to compare the number of mutants. | Test |
| FR-033-AC-38 | A `JUnit` case of a C#, Java or C++ test, whose `classname` and `name` the report writes apart, is recorded under the dotted name that the engine emits, such as `Plant.PumpTests.Stops`, `plant.LampTest.startsOff` or `PumpTest.Stops`, when the source holds that name in a C#, Java or C++ file and not the `::` one. A nested C# class written `Outer+Inner`, or a nested Java class written `Outer$Inner`, reads as `Outer.Inner`, and the arguments of one case of a parameterized test are no part of the name. A GoogleTest case with a `value_param` or a `type_param` attribute is recorded as `Suite.Test`, the form of its `TEST_P`, `TYPED_TEST` or `TYPED_TEST_P`, when a C++ file holds that name: `classname="Inst/Suite" name="Test/0"`, `classname="Suite/0" name="Test"` and `classname="Inst/Suite/0" name="Test"` are each `Suite.Test`. A `DISABLED_` prefix stays part of the name. So the case binds the criterion that its test is tagged with. | Test |
| FR-033-AC-39 | A case recorded with a `--tool` containing `gotestsum` is stored under the part of its `name` before the first `/`: `classname="example.com/p" name="TestSpeed/above"` is `TestSpeed`, and its outcome is that of FR-033-AC-44. The entry has no `path`. The same case under another tool keeps the `::` rule. | Test |
| FR-033-AC-40 | The `gremlins` adapter, selected by `--adapter gremlins` or a `--tool` containing `gremlins`, gives one entry for each file and function with a mutant in the ratio, with `metric: mutation-score`. `LIVED`, `TIMED OUT`, `NOT COVERED` and `FLAKY` count as survived; `NOT VIABLE` and `SKIPPED` change no score. A method is `Type.Method` and a mutant of a package-level `var` is under the variable's name. | Test |
| FR-033-AC-41 | A Gremlins report is refused when a status is `ERRORED`, `RUN TIMED OUT`, `RUNNABLE` or unknown, when it is empty or no JSON, has no `schema_version` or one other than 1, has `baseline_verified` not `true`, no `go_module`, no file or no mutant in the ratio, a mutant without a `function`, a repeated mutant id, or a total that differs from its list. A refused report leaves the store unchanged. | Test |
| FR-033-AC-42 | `quoin evidence record` stores each Gremlins file as the repository path that the `go.mod` with the module line `go_module` gives it, in a repository with two modules and for a run on a package argument. No such `go.mod`, two of them, an `id` that leaves the module and a joined path that is no file are refused. With `--measured-suite` the scores reach the mutation floor. | Test |
| FR-033-AC-43 | A case recorded with a `--tool` named `node` whose `classname` is `test`, which the reporter of the Node.js test runner writes on every case, is stored under its `name` alone, so a pass of a test that carries a criterion's tag in its source binds that criterion. Another `classname`, and another tool, keep the `::` rule. | Test |
| FR-033-AC-44 | Where a `JUnit` report shows a case of a test as failed, errored or skipped, no case of that test is recorded as passed, so the recording binds nothing by it. Cases are of one test as "A test with several cases is one result" says. A case of a test of the same name in another `file` or class keeps its outcome. | Test |
| FR-033-AC-45 | The root composite counts as nesting level one. Within 1,000 levels of array/object nesting, a JSON report or JSON line in which any object repeats a member name is refused by each JSON adapter in this requirement (`entries`, `cargo-mutants`, `agent-eval`, `osv-scanner`, `sbom`, `sarif`, `cargo-audit`, `cargo-deny`, `contract-conformance`, `stryker`, and `gremlins`), with the member named. A duplicate-free report within that bound is read as before. Beyond that bound, the nesting refusal takes precedence and a duplicate member need not be named. A refusal through `quoin evidence record` leaves the store unchanged. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-033-CON-1 | An adapter SHALL NOT read a file, spawn a process, or reach the network. It receives text and returns entries. | Design | Inspection |
| FR-033-CON-2 | An adapter SHALL NOT judge. No threshold, no policy, no verdict — only what the tool reported. | Design | Inspection |
| FR-033-CON-3 | The shipped adapters SHALL NOT name an evidence kind, so no fourth copy of that vocabulary is minted. | Design | Test |
| FR-033-CON-4 | The normalized `entries` shape SHALL remain available, so the registry is never a gate on recording evidence. | Design | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) (the store these entries are written to)
- **Downstream**: `agent-ix/quoin#91b` (finding-shaped tools), `agent-ix/quoin#91c` (inventories), [FR-290](./FR-290-line-and-branch-coverage-evidence.md) (coverage)
