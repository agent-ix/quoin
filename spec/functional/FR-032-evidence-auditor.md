---
id: FR-032
title: "Freshness and vacuous-evidence auditor"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/FR-053"
    type: "traces_to"
---

# FR-032: Freshness and vacuous-evidence auditor

## Description

`quoin` SHALL audit the evidence store against the obligations of the day and
report the ways evidence has rotted, without running anything.

A trace link is currently a string match that never expires. Evidence rots in
two ways, none of them detected before this:

1. **Stale evidence** — bound to a missing run or a failed run.
2. **Vacuous evidence** — a tagged symbol that was skipped or never reported.
   quire-rs#72's 1,014 dead tags are the extreme case; this owns the family.

### The auditor runs nothing

It reads the store and reports (ADR-0011 invariant 1); the consumer's CI
refreshes. That separation is what makes the report trustworthy — an auditor
that could re-run a suite could also make a finding disappear by re-running it.

### Severity says what kind of wrong

- **High** is evidence that *claims to exist and does not hold*: a binding naming a run that is not in the store, a binding every one of whose
  symbols was skipped, a binding whose newest recorded run failed or errored
  the bound symbol.
- **Medium** is ordinary work in progress: an obligation with no evidence yet, a
  method mismatch, insufficient multiplicity.

An unwritten test and a lie about a written one are different problems, and
grading them the same teaches readers to skim both.

### Independent means a different suite

Criticality can demand two independent methods. Two symbols in **one** suite
share a harness, a fixture set and a failure mode, so counting them as two would
let one broken assumption look like corroboration. Independence is measured in
suites, and only a suite in whose newest run a bound test passed is a method that says
something. A suite whose bound tests were skipped is none, and neither is a scan, which
exercises nothing. The independence checks of a profile (FR-094) and of a class (FR-160)
compare the same suites.

### Method conformance is asked through the catalog

Only the catalog knows which class a method belongs to, so conformance is
checked against it rather than by name matching. **Without a catalog the check
is skipped**: an absent catalog means the question cannot be asked, which is
different from the answer being yes.

### A run that failed is not evidence, and is not silence

Only a passing symbol binds (FR-030, FR-041, FR-115), so a criterion whose
recorded runs all failed has no binding, exactly like one that never ran. The
audit tells the two apart without changing what counts as evidence:

- A criterion with no binding and a standing failure keeps the `undischarged`
  finding. Its summary says that the criterion ran and failed and names each
  standing failure. "no evidence is bound" is kept for a criterion with none,
  except one with a suite of monitoring sessions that is not in a good state:
  its summary names those sessions (AC-53).
- Every standing failure in the runs the audit was given is also listed in the
  report's `recordedFailures`, beside whatever the criterion's findings say. A
  passing clause or suite does not hide the failure of another one.
- While a test that names a criterion has failed last, the criterion is not
  healthy and `--strict` does not pass: the finding is `stale-evidence` with the
  cause `failed-run`, also when another test of the criterion passes. A release
  gate reads the exit status, not a list below the findings (AC-24).

A failure **stands** until a later run of the same suite passes the same symbol.
Two tests with one name in two files are two tests: when both entries carry a
path, only a pass at the same path counts. While the history names several files for
the name, a pass or a failure without a path matches no other entry, because nobody
knows whose it is. The rule reads outcomes, suites,
symbols, paths and run times only, so it is the same for every adapter. A failing
entry speaks to a criterion through the join that
recording uses for a passing one: a trace id naming the criterion or a test case
its row names, or the coverage matrix's symbol for that criterion. A failure that
names a criterion keeps naming it when the test loses the criterion's tag, gets
another name or leaves the source.

A test that was renamed or deleted never passes again. Its failure has no effect
once the source that was read no longer holds it, and is listed with "no longer
in the source" (AC-61). Only a test that the source held when the failure was
recorded can be seen to be gone: a result such as a monitored clause or an
evaluation case names no test of the source, and a later pass is its only end.

The rule needs only the latest failure and the latest pass of each test that has
failed, so that is all of the run history the audit reads. Its size follows the
tests that have failed, not the number of runs.

### A stored test that the source no longer backs

The audit reads the counted bindings of FR-030, "Which recorded tests still
count", and the list of the tests that the source no longer backs. The list says
for each one its criterion, suite, symbol, reason and whether it failed in the
newest run of its suite.

- A criterion that has a counted test is judged by its counted tests only. It can
  be healthy, and the output still names the tests that do not count.
- A criterion whose stored tests are all withdrawn is `undischarged`, and the
  summary names each withdrawn test with its reason.
- A criterion without a counted test that has a test the rule cannot decide is
  **not evaluated**: the check `test-origin` in `unevaluated` names the suite, the
  test and the reason. The audit does not say that no evidence is bound.
- A test that failed stays in the binding, so its failure stays `stale-evidence`.

A test that is not counted takes no part in any other check. Otherwise it could
stand in as a second suite, a class method or an independent line. A counted test
goes through every other check. So a result whose name leads to no test function in
the source can count, and its criterion is still not healthy: the mock inspection
does not answer for it (FR-032-AC-39).

### A scan alone gives no verdict

A scan record (FR-034) says that a tool looked, and what it found. It holds no test and
no pass or fail, and the severity words are the tool's own, so the auditor cannot say
from it that a criterion holds. A clean scan is evidence that the scan ran. A scan with
findings is no reason to call the criterion healthy. When scans are all the evidence that
counts for a criterion and no earlier check reported it, the criterion is **not
evaluated**: the check `scan-result` in `unevaluated` names each scan and how many
findings it reported, with the tool's severity words. So `--strict` does not pass, with
or without findings. A recorded test run for the criterion gives the auditor something
to decide.

A passing test does not answer what a scan found. While the newest scan of a suite that
is bound to the criterion has an **open** finding, the check `scan-result` stays beside
whatever the tests say, names the scan and the number of its open findings, and
`--strict` does not pass. Every finding is open, whatever its severity word, except one
that the report itself closes: a finding of a penetration test whose retest closed it,
and a SARIF result that is no problem or was accepted (FR-034-AC-44). A clean scan, or one with closed findings
only, beside a passing test leaves the verdict to the test.

A scan exercises nothing, so it is no real suite beside a mocked one, and neither is a
suite whose bound tests did not pass (AC-15).

Every obligation is therefore named by the report: it is in `healthy`, or it has at
least one finding or not evaluated check. It is never in both and never in neither.

### A monitoring violation stands until a person closes it

A test that passes after a fix shows that the fix works. A later clean monitoring
period shows no such thing about an earlier violation: that access happened. So a
violation that a monitoring session recorded
([FR-280](./FR-280-run-and-record-a-monitoring-session.md)) is not superseded by a later pass. It is open until a signed
record closes it, and while it is open its criterion is not healthy. After that it
still needs a session over a later period that passes.

Another suite does not speak for the monitored period either. So a criterion
with monitoring sessions is healthy only when **every** suite that recorded a
session for it is in the good state that FR-280 defines, whatever other suites
say and whether or not the session suite ever bound it. This is the one exception
to the rule that a single passing suite is evidence, and it holds for sessions
only.

What the store cannot tell, the audit cannot either:

- **A fix and a later part of a split log look the same** when both are recorded
  in one suite: the same symbol fails, then passes. The later pass supersedes the
  failure, so each part of a split log needs its own suite
  ([FR-277](./FR-277-fsl-monitor-run-evidence.md)).
- **A test that was renamed or removed cannot be seen to be gone** when the
  run of its failure does not say that the source held it: a run that a version
  before 0.54.0 recorded, or one recorded without a walk of the source. Its
  failure stands until somebody removes that run file.
- **A suite holding a run record that cannot be read is served without its
  runs** (FR-030-AC-29), so none of its failures is named. The audit then calls
  no obligation healthy and names the record (FR-032-AC-62). `quoin matrix` stops
  on such a record. A monitoring session is not left out: FR-280 says when it makes
  its criterion unhealthy and when it stops the audit.
- **An entry that names no criterion names none here.** `cargo-mutants`,
  `stryker`, `mutmut` and `gremlins` write
  no criterion id and report source functions or files, not tests: their `fail` is a
  surviving mutant, not a failed criterion. `sbom` records only passes. A failing
  `junit`, `entries` or `contract-conformance` entry without a trace id is joined
  only through the coverage matrix, and by nothing when no source test carries
  the criterion.
- **A `pending` monitor clause leaves no entry** (FR-277-AC-3). A criterion whose
  only result is pending still reads as having no evidence bound. The same holds
  for a policy-analysis question answered `unrecognized_output` (FR-276-AC-3).

### A mock inspection says which tests it read

The mock inspection reads test functions in Rust, Python, JavaScript and
TypeScript. A suite written in another language, C and C++ among them, has
nothing it can read, and "found no stand-in" is then no answer. The inspection
therefore compares the tests of the suite's newest run with the test functions
that it found, and the record names both sides: the tests it inspected and the
tests it did not, each with a reason.

A test counts as inspected only on **positive proof**: the inspector found the
one test function that the result names, and read it to its end. Anything less
gives "not inspected", never "clean" and never a stand-in reported for another
test. The proof has six parts:

1. **The run's tool decides the languages.** A cargo result can only be a Rust
   test and a CTest result is never one the inspector reads, whatever names the
   repository holds. Only for a tool that the inspector does not know do names
   alone decide, and then a name that a file in an unread language could define
   is no proof.
2. **A file that the result names is binding.** The path is the repository path,
   or a path below a folder that a test runner starts in. It is never matched by
   its ending: two packages may hold a `src/lib.rs`.
3. **Every module, class and `describe` title in the result must match.** A
   result may leave them out, and then more tests fit it.
4. **Of several tests that fit, none may hold a stand-in.** Then it does not
   matter which one ran. Otherwise the inspector cannot tell whether the test
   that ran is the one with the stand-in, and says so.
5. **The test must have a known end.** A stand-in after an end that the
   inspector guessed would be missed. A JavaScript test whose body is a function
   defined elsewhere has no end that the inspector read.
6. **No stand-in is lost.** A stand-in that the search finds in a file belongs to
   every test function around it. When there is none, the inspector may have
   passed over the test that holds it, or the tests may share it as set-up code.
   So no test of that file is clean. This needs no knowledge of why the matching
   failed. It costs an answer where production code beside inline tests calls a
   name that reads like a stand-in, such as `CallToolResult::success(…)`.

The proof holds for the run that the record names. A newer run can report a test
whose source changed since, so the inspection must follow each recorded run.

Runners name one test function in several ways. The inspector accepts a
parameter id or a case name after the function's name, and a title with
placeholders. A documentation example has no function; its result names the file
and the line, and the inspector reads the example there.

The folders a path can start in are known from files, not from a runner's
settings: a package manifest or a Playwright config marks one. Playwright's
`testDir` is the only setting that is read, because Playwright always reports
paths from there, and only when it is a plain string. Jest's `rootDir`, Vitest's
`root` and pytest's `rootdir` are not read. A result with a path from such a
folder is not inspected, and the message says how to record the path.

Some results are not results of test functions: a monitor clause, a policy
question, an SBOM component, an agent-eval scenario, a mutation score, a compile
or static-analysis check, a proof harness, a person's inspection. They have no
test source, so no test source is missing for them. The run's declared kind or
tool says so, as it is written, and can be written by mistake. So a kind exempts
a result only when the result leads to no test function and no file in an unread
language could define its name. A test runner that the inspector knows is never
exempt by a kind: a C test run recorded as `Static` by mistake is still reported.

### What healthy does not establish

The evidence store says nothing about what was removed from it or which project its
records came from. Every report of `quoin evidence audit` SHALL therefore end with this
text, and `--json` SHALL carry it as `healthyLimits`:

> Healthy describes evidence present in this project's current store. Removed suites and their violations may be absent. Verify the expected suite list, source project, revision and collection history independently. Review deletions and check coverage end times before relying on this result.

## Inputs

- Obligations from a validated `quire coverage --json` payload
- The binding graph and the newest run per suite from the store
- Optionally, the run history of the tests that have failed. Without it, the newest runs are the history
- The merged verification-method catalog
- The monitoring sessions of the store, each with its document or the reason it is not accepted, and the signed records that close a violation. `quoin evidence audit` takes `--engineering-assurance` and `--allowed-signers`, as `quoin matrix` does, to check those signatures

## Outputs

- Findings, each with a kind, an obligation, a severity and a summary naming
  what to do; `stale-evidence` findings additionally carry an optional `cause`
  (`missing-run` or `failed-run`), omitted when not determined
- The set of obligations whose evidence is healthy
- `recordedFailures`: every standing failure in the runs the audit was given, as `{obligation, suite, symbol, outcome, timestamp}`, omitted when there is none
- `unbackedTests`: every stored test that the source no longer backs, as `{obligation, suite, symbol, reason, failed, skipped, unread}`, omitted when there is none; `skipped` is present only when it is true: the newest run of the suite reports the test, and only as skipped; `unread` is present only for `source-unreadable` and names the unread files that may hold the criterion's tag, or in which the test was last found, at most ten and then the number left
- `recordedFailuresOmitted`: the reason code when the run history did not fit the audit request, omitted otherwise
- `monitoringSessions`: of each suite the newest session by covered period and by timestamp, every session that recorded a violation and every one that is not accepted, with the members that FR-280 states, omitted when the store holds none
- `monitoringSeries`: for each obligation and suite of sessions, what followed what, what was lost, which versions of the rule judged it and what may be claimed for the whole series, also for a healthy obligation, with the members that FR-280 states, omitted when the store holds no session
- Under `--strict`, a non-zero exit when any reported finding remains; and, when a class policy sets `gate: true` ([FR-160](./FR-160-per-class-evidence-floors.md)), a non-zero exit when a finding that policy caused remains

## Behavior

- The auditor SHALL check each obligation in id order, emitting findings ordered
  by obligation then kind, so the same input yields the same report.
- The auditor SHALL stop at the first disqualifying finding per obligation.
  Reporting four consequences of one cause is how a report becomes unreadable.
- Vacuity SHALL fire only when **every** bound symbol was skipped or absent. One
  passing symbol is evidence, even beside a skipped sibling. A suite of
  monitoring sessions is the exception, below.
- The auditor SHALL treat a symbol the run never reported as vacuous in the
  strongest sense: the binding names evidence the suite did not produce.
- When one suite of a criterion has no run and another one only skipped its tests, the
  auditor SHALL report the first finding of its order, which is `stale-evidence`.
  `quoin matrix` can list both, because it shows what each check found (FR-115).
- The auditor SHALL read the outcome of a bound test from the results that FR-030,
  "Which result belongs to a bound test", gives it, in every check: stale and vacuous
  evidence, reached configurations, class methods and mocked confirmation. The order
  of the results SHALL NOT change the report.
- The auditor SHALL set a typed `cause` on every `stale-evidence` finding it
  emits, from the closed set `missing-run` (the bound suite has no recorded run
  in the store's `latest_runs`) and `failed-run` (the suite's newest recorded
  run reports `fail` or `error` for a bound symbol, or an open monitoring
  violation). `missing-run` also stands for a monitoring session that is not
  accepted, because its evidence cannot be used, and for a binding to a suite of
  monitoring sessions of which none names the obligation. The auditor SHALL omit `cause`
  from every finding of any other kind.
- The auditor SHALL emit at most one `stale-evidence` finding per obligation:
  the first stale suite in bytewise suite-name order, and within it the first
  failing symbol in bytewise order, determines the finding and its `cause`. The
  monitoring sessions of the obligation determine them before any stale suite
  does.
- WHILE a suite of monitoring sessions of a bound obligation is not in a good
  state (FR-280), the auditor SHALL emit one finding at high severity, before it
  makes any other check of the bound evidence. It is the first of these that
  applies over all such suites:
  - `stale-evidence` with `cause` `failed-run` for an open violation. It says
    that no person has closed it;
  - `stale-evidence` with `cause` `missing-run` for a session that is not
    accepted. It says what is wrong with it;
  - `stale-evidence` with `cause` `missing-run` for a binding to a suite of
    sessions of which none names the obligation, or that a session made to a suite
    that holds none any more (FR-280-AC-29);
  - `stale-evidence` with `cause` `missing-run` for sessions of two subjects in one
    suite;
  - `vacuous-evidence` for a change of the rule that no session states, for a newest
    session, by covered period or by timestamp, that does not support the obligation, is
    ahead of its record or is behind a hole, and for a closed violation without a later
    `pass`.
- For an obligation the sessions of the suite count that name it, and those of which no
  document confirms the criterion, as FR-280 states.
- That finding SHALL name the suite, timestamp, outcome and reasons of each
  session that keeps a suite from a good state. An obligation without a binding
  keeps its `undischarged` finding, which SHALL name the same sessions.
- For a suite of monitoring sessions the auditor SHALL use the newest session,
  never the newest run.
- The auditor SHALL treat a `fail` or `error` entry as standing until a run of
  the same suite with a strictly later timestamp passes the same symbol, at the
  same path when both entries carry one or the history names several files for the
  symbol. A pass in the same run, at the same
  instant or in another suite does not supersede it.
- The auditor SHALL list each standing failure once per obligation, suite and
  symbol in `recordedFailures`, with the timestamp and outcome of its latest
  standing failure, ordered by obligation, suite and symbol. At one instant `error`
  is listed rather than `fail`.
- WHEN an obligation has no binding and has a standing failure, the summary of
  its `undischarged` finding SHALL say that it ran and failed and name each
  standing failure's suite, symbol and run.
- WHILE a standing failure of a test that is still in the source names an
  obligation, the obligation SHALL NOT be `healthy`.
- WHEN the run history is left out of an audit, the audit SHALL call no
  obligation `healthy`.
- The audit's assembly SHALL decide per obligation and entry, after joining them,
  whether FR-030-AC-46 withdraws a failing entry.
- IF the run history would take the auditor's request over its size limit, THEN
  the audit's assembly SHALL leave the history out and say so in a diagnostic.
  Monitoring sessions are not part of the run history and SHALL NOT be left out.
- WHEN a mock inspection runs, the inspector SHALL state for each test of the
  suite's newest recorded run whether it inspected that test, and a reason when
  it did not.
- IF a stand-in in a read file lies in no test function that some result of the
  newest recorded run leads to alone, THEN the inspector SHALL state each test of
  that file as not inspected, with the file and the line of the first such
  stand-in, also a test that holds one itself.
- IF the suite's newest recorded run is not the run that the newest inspection
  names, THEN the auditor SHALL report the suite's tests as not inspected.
- IF a test bound to an obligation was not inspected by the newest inspection of
  its suite, THEN the auditor SHALL report the obligation's `mocked-confirmation`
  check as not evaluated.
- WHEN every binding of an obligation is to a suite with a scan and without a run, and
  no other check stopped the audit of the obligation, the auditor SHALL report the check
  `scan-result` as not evaluated. The reason SHALL name each suite, its tool, the number
  of findings and the severity words of the findings.
- The auditor SHALL name every obligation either in `healthy` or in at least one finding
  or not evaluated check, and never in both.
- The auditor SHALL NOT execute any suite, spawn any test runner, or modify the
  store.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-032-CON-1 | The auditor SHALL run nothing and write nothing. It reads and reports; the consumer's CI refreshes (ADR-0011 invariant 1). | Architecture | Inspection |
| FR-032-CON-2 | Every check SHALL be a pure function of its inputs — no clock, no filesystem walk, no subprocess inside the audit itself. The caller assembles the inputs, which is what makes the whole thing testable without a repository. | Architecture | Test |
| FR-032-CON-3 | The auditor SHALL skip a check it cannot perform rather than guessing at it. An absent catalog removes a question rather than answering it. | Architecture | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-032-AC-1 | An obligation whose suite has a recorded run and whose symbols passed produces no finding and is reported healthy, except with a suite of monitoring sessions that is not in a good state (AC-53). | Test |
| FR-032-AC-2 | Withdrawn (CR note, 2026-10-29): required a high-severity suspect-link finding naming the stamped and current statement hashes. Bindings carry no hash, so the finding is removed. | Withdrawn |
| FR-032-AC-3 | A binding naming a suite with no recorded run is high severity. Withdrawn: the medium finding for a run behind HEAD; no record carries a commit to compare. | Test |
| FR-032-AC-4 | Vacuity fires when every bound symbol was skipped or absent from the run, and does not fire when at least one passed, except for a suite of monitoring sessions that is not in a good state (AC-53). The outcome is that of the bound test's own results (AC-54). | Test |
| FR-032-AC-5 | An obligation with no binding is reported undischarged at medium severity. | Test |
| FR-032-AC-6 | A non-test-class method discharged by a test run is flagged; a test-class one is not; and with no catalog the question is not asked. | Test |
| FR-032-AC-7 | A criticality demanding two independent methods is satisfied by two suites and not by two symbols in one, and does not apply below the threshold. | Test |
| FR-032-AC-8 | Every check folds over **all** of an obligation's bindings: evidence is vacuous only when every symbol in every suite was skipped or absent, except for a suite of monitoring sessions that is not in a good state (AC-53), and multiplicity counts the distinct suites in whose newest run a bound test passed. A second suite in which every bound test was skipped, and a scan, are no second method: the finding is `insufficient-multiplicity`. | Test |
| FR-032-AC-9 | Method conformance compares the run's declared `evidenceKind` against the kinds the catalog gives the declared method. A run declaring no kind is not judged: an undeclared kind means the question cannot be asked, which is different from the answer being yes. | Test |
| FR-032-AC-10 | A declared method matching neither a catalog method id nor a catalog class is reported as `unknown-method`, never skipped in silence. | Test |
| FR-032-AC-12 | The auditor reads the verification catalog from the **same ordered module set** the obligations were derived from. Repeatable `--module` arguments are forwarded individually, in supplied order, to native Quire coverage and the identical array supplies catalog loading; ambient installed modules and module-path settings cannot extend an explicit set. Omitted and single-module selection retain their existing behavior. | Inspection, Test |
| FR-032-AC-14 | `unknown-method` is evaluated **before** the binding guard — it is a pure statement-vs-catalog comparison needing no evidence — so it fires whatever the evidence state. Precedence: it neither suppresses nor is suppressed by evidence findings; an unbound obligation with an uncatalogued method is reported as **both** `undischarged` and `unknown-method`, while the evidence ladder itself stays one-finding-per-obligation. | Test |
| FR-032-AC-15 | A `mocked-confirmation` finding reports an obligation discharged **only** by bound test symbols injecting a stand-in whose identifier overlaps the obligation's own statement subject. The join is exact or terminally module-qualified; suite identity alone is insufficient. Reported at `medium`, with source path, line, test symbol and injected identifier, and only when no other suite has a passing bound test without such a stand-in — one real suite alongside a mocked one is ordinary test design. A scan, and a suite whose bound tests were skipped, is no such suite. | Test |
| FR-032-AC-16 | `quoin evidence inspect-mocks` recognizes narrow explicit stand-in forms in Rust, Python and TypeScript test source and records the completed inspection without running a suite or assigning a verdict. `audit` and `assurance` consume the newest inspection record of each suite. A missing inspection is reported as `not-evaluated`, excluded from the healthy count, and prevents `--strict` from passing; it is never converted into a clean result. Tier 1 executes this store-backed command path for `audit.findings`, binds the symbols observed by the production inspector rather than a suite-wide placeholder, and preserves the finding's locus. | Test |
| FR-032-AC-17 | A binding whose suite's newest recorded run — the same run the store's `latest_runs` selects (FR-030, newest by timestamp) — reports `fail` or `error` for a bound symbol is `stale-evidence` at high severity, naming the failing suite and symbol. A run that failed the tagged test is stale evidence in its own right, not merely old evidence. | Test |
| FR-032-AC-18 | A binding whose suite has no recorded run in `latest_runs` yields a `stale-evidence` finding with `cause` `missing-run`. | Test |
| FR-032-AC-19 | A binding whose suite's newest recorded run reports `fail` or `error` for a bound symbol yields a `stale-evidence` finding with `cause` `failed-run`. | Test |
| FR-032-AC-20 | An obligation bound to one suite with no run and another whose newest run failed yields exactly one `stale-evidence` finding, whose suite, symbol and `cause` are those of the first stale suite in bytewise suite-name order. | Test |
| FR-032-AC-21 | A finding of any kind other than `stale-evidence` serializes with no `cause` key, and `cause` changes no `summary` text, severity, finding order or healthy set. | Test |
| FR-032-AC-22 | An obligation with no binding and no standing failure keeps the `undischarged` summary `no evidence is bound to <id>`, and a report without a standing failure has no `recordedFailures` key, except with a suite of monitoring sessions that is not in a good state (AC-53). | Test |
| FR-032-AC-23 | An obligation whose recorded runs all failed yields one `undischarged` finding at medium severity whose summary says it ran and failed and names each standing failure's suite, symbol and run timestamp; it is not healthy, and `--strict` still exits non-zero. | Test |
| FR-032-AC-24 | A standing failure of a test that the obligation is not bound to, beside a passing test that it is bound to, in the same run, in an earlier run of the same suite or in another suite, gives a `stale-evidence` finding with the cause `failed-run` that names the test, takes the obligation out of the healthy set and fails `--strict`; `quoin matrix` does not show the criterion as healthy. The failure is listed in `recordedFailures` with its obligation, suite, symbol, outcome and run timestamp. | Test |
| FR-032-AC-25 | A failure is no longer listed once a strictly later run of its suite passes its symbol, and is listed again when a run after that fails it. A pass at the same instant, in the same run, of another symbol, in another suite or, when both entries carry a path, at another path leaves it listed. When either entry carries no path, the symbol decides while the passes and failures of the history name at most one file for it; with several files the failure stays listed. An unclear path (a module whose folder the report does not tell, or an absolute path that resolves to no file) can stand for files of several folders: a pass at the same unclear path ends a failure only while the history names no other file for that test, and `gc` keeps such a failure for a later run that names one. The one exception is two files that never had a result in one run, where the file that lost its test is kept: the pass without a path then ends the failure for the criterion, which can read healthy, and the failure stays listed, because the records are the same as for a test that moved from one file to the other. | Test |
| FR-032-AC-26 | A symbol with several standing failures is listed once per obligation and suite, with the latest of them; `error` is listed rather than `fail` at one instant; and the list is in obligation, suite and symbol order whatever order the runs are supplied in. | Test |
| FR-032-AC-27 | `quoin evidence audit` prints standing failures in their own section, headed `Recorded failures:`, and `--json` carries them as `recordedFailures`; both omit it when there is none. A failure whose test is gone from the source ends with `(no longer in the source)`, and in the JSON has `no_longer_in_source`. | Test |
| FR-032-AC-28 | `evidence.audit_inputs` serves, for each suite and each symbol that has failed in it, the latest failure per path and trace-id set and the latest pass per path, and for each path that stood beside another path of the symbol in one run the results of the latest such run, so the history does not grow with the number of runs; for suites whose runs can all be read, it gives the same `recordedFailures` as every run would. A suite holding an unreadable run serves none, as it serves no newest run (FR-030-AC-29). An audit given no run history applies the rule to the newest runs. | Test |
| FR-032-AC-29 | A failing entry is joined to an obligation by the rule that binds a passing one: trace id, named test case, or coverage-matrix symbol. A failing entry that carries the criterion id, or a test case its row names, or whose test carried the criterion's tag when the failure was recorded (`foundInSource`, FR-030-AC-68) and has not passed since, stays named when its test no longer carries the tag or is gone, so that removing the tag or deleting the test does not end a failure without a word; one that has none of these is named only while the source tag joins it. Supplying the run history changes only `recordedFailures`, the summary of an `undischarged` finding and the criteria of AC-24. | Test |
| FR-032-AC-30 | For each registered run adapter, a failing result that carries or is given the criterion id is named by the audit; `cargo-mutants`, `stryker`, `mutmut`, `gremlins` and `sbom` name none, nor does a failing result whose producer wrote no id and whose symbol no source test carries. | Test |
| FR-032-AC-31 | When the run history would take the auditor's request over its size limit, `quoin evidence audit` and `quoin matrix` audit without it instead of refusing: they name no recorded failure but the open monitoring violations, which are not part of the history (AC-52), call no obligation healthy, report each obligation that would be healthy as the check `recorded-failures` under `unevaluated`, so that `--strict` does not pass, and write a `run-history-left-out` diagnostic. The reason code is also in the JSON, as `recordedFailuresOmitted` of the audit and `recorded_failures_omitted` of the matrix, and the text of both commands says that recorded failures are not listed. Both members and both notes are absent when the request fits, so their absence does not say that every suite was read. | Test |
| FR-032-AC-32 | `quoin evidence audit --json` carries `unbackedTests`, with one entry per test that is withdrawn, not evaluated or kept only because it failed, in obligation, suite and symbol order; the text output has one line for each. Both omit it when there is none. A line names a remedy only where it works: to run the suite again and record it; for a test that the newest run only skipped, a run in which it passes; for `source-unreadable`, to make the named files readable, or to exclude one that holds neither the test nor the tag; or, for a test with the origin `lost` or `lost-tagged`, to record a run without it or to give it the tag and a name that is in the source. | Test |
| FR-032-AC-33 | A criterion with no counted test and at least one that is not evaluated has one `test-origin` entry in `unevaluated` that names suite, test and reason, no `undischarged` finding unless its monitoring sessions do not support it (AC-51, AC-53), is not healthy, and fails `--strict`. A criterion whose stored tests are all withdrawn has an `undischarged` finding that names each of them. A criterion with one counted test beside such tests is judged as without them. | Test |
| FR-032-AC-34 | A test that failed in the newest run of its suite stays a `stale-evidence` finding when its tag is removed, it is renamed or it is deleted, also when another suite passes for the same criterion, until the suite is recorded again. | Test |
| FR-032-AC-35 | An inspection record carries `tests` with `run`, the timestamp of the suite's newest recorded run, `inspected`, the tests of that run that were inspected, and `notInspected`, every other test of that run, each with its symbol, a `reason` and, when one file decides it, a `path`: that file's repository path, or the path as the result recorded it when it matches no file. The reason is `language-not-read`, `file-not-read`, `path-outside-repository`, `no-test-found`, `several-tests`, `end-not-found` or `unplaced-stand-in`, the last with the `line` of the stand-in. A result that is exempt by AC-41 is in neither list. Both lists are sorted. A suite with no recorded run gives no `run` and two empty lists. | Test |
| FR-032-AC-36 | A Rust, Python, JavaScript or TypeScript test is inspected under each of these names: a Rust test under its module path, with any test attribute (`#[test]`, `#[tokio::test]`, `#[rstest]`, `#[test_case]`), and with a case name after the function; a pytest or unittest function or method, alone or under its module and classes, with a parameter id; a JavaScript or TypeScript title alone or after its file and `describe` titles, whatever quotes it holds, with `each` placeholders or template values, and registered through `skipIf(…).each(…)` or a function that `extend(…)` returned. A title that the source does not show at all is inspected only when the result names its file. | Test |
| FR-032-AC-37 | The run's tool decides which languages a result can be in: cargo test and nextest Rust; pytest and unittest Python; Jest, Vitest, Mocha, Playwright and Node's own test runner (`node`) JavaScript and TypeScript; CTest, GoogleTest, Unity and CppUTest none, so that their tests are `language-not-read`. One table holds these tools; a name in it is recognized without regard to case, a folder before it, a launcher such as `npx` or `python -m`, or a version after it. For any other tool a test function in each of the four languages can match, except that a result which names no file is `language-not-read` when a file in an unread language could define a test of its name: as a function name, a macro argument or a quoted title. A comment, a text file and a shell script define none. For such a tool a title with parts that only a run knows is no proof unless the result names its file. The class `test` that Node's report gives every test is no title. A result that no test function matches is `no-test-found`. | Test |
| FR-032-AC-38 | `quoin evidence inspect-mocks` prints how many tests of the suite's newest run it inspected and, when some were not, `NOT INSPECTED` with each test (at most 20 in the text) and its reason; `--json` carries the whole of `tests`. With no recorded run it says so and to record the run first. The exit code stays 0: the audit is the gate. | Test |
| FR-032-AC-39 | An obligation with a bound test that was not inspected is reported under `unevaluated` as `mocked-confirmation`, with a reason that names the suite, the tests and why; it is not in `healthy`, and `--strict` does not pass. This holds when another bound test of the same obligation was inspected. An obligation of the same suite whose bound tests were all inspected keeps its healthy state. An image result needs no inspection where FR-300-AC-3 says so. | Test |
| FR-032-AC-40 | A record without `tests`, written before this member existed, can still be read. Its suite's tests are not evaluated. An inspection speaks only for the run that its `tests.run` names: when the suite's newest run is another one, no test of the suite is evaluated, whether the inspection names it or not. Neither is a test of that same run that the inspection should name and does not. The reason tells the user to run `quoin evidence inspect-mocks` again. | Test |
| FR-032-AC-41 | A result that is not the result of a test function needs no such statement: one of a run whose tool is exactly a tool that a run adapter for such results claims, and one that carries the `mutation-score` metric. A run whose evidence kind is `Analysis`, `Compile`, `Eval`, `Inspection`, `Manual` or `Static`, or whose tool is a proof tool, such as Kani, exempts a result only when it leads to no test function and, for a kind, no file in an unread language could define its name by the rule of AC-37; any other result is inspected as in every run, and its stand-in is recorded. A kind does not exempt a run whose tool is a test runner in the table of AC-37; `cargo` alone is none, because `cargo clippy` is recorded under it as well. An inspection record of the suite is still required. | Test |
| FR-032-AC-42 | `evidence.audit_inputs` serves the tests not inspected as `uninspected_tests`, and leaves a suite out of `mock_inspection_suites` when one of its bound or trace-tagged tests was not inspected, so a caller that reads only the older member reports the suite as not evaluated. | Test |
| FR-032-AC-43 | A stand-in is recorded under the name that the newest run gave each test it is in, whatever form that name has, a nested test function and the one around it included, so a mocked class method, parameterized case or nested title is not reported as clean. One that is in no inspected test is recorded under the name of its test function in the source, followed by its file and line when a result of the run joins that name by the rule of AC-15, so that it accuses no result. And an injection recorded under the name of one result of the newest run is joined to no other result. | Test |
| FR-032-AC-44 | A file that a result names, in its `path` or as the file in front of a JavaScript or TypeScript title, is matched exactly, case and extension included: it is the repository path, or the path below a folder that holds a package manifest (`Cargo.toml`, `package.json`, `pyproject.toml`, `setup.py`, `setup.cfg`, `pytest.ini`, `tox.ini`), or the path below the `testDir` of a `playwright.config` file, resolved against the folder of that file. That folder itself counts when the config states no `testDir`; a `testDir` that is not one plain string gives no folder. An absolute path below the repository root counts as the path below that root; any other absolute path is `path-outside-repository`. The result can only be a test of the files so found. When none of them was read, it is `language-not-read` for an unread language and `file-not-read` otherwise. The messages of `file-not-read` and `path-outside-repository` give the path as recorded and say to record the results with paths relative to the repository or to the package folder. When one of the files was read and a folder that is not read, such as `spec` or `vendor`, holds the same path below a package folder, the result is `several-tests`. Looking for that path enters neither `node_modules` nor build output. | Test |
| FR-032-AC-45 | Every module, class and `describe` title that a result names is one that encloses the test function, in the same order and next to it; for a Rust test the package name counts as well, a target name counts as the name of an integration target only while `tests/` of the package holds no target file of that name, and a file has the modules of its own path and those that a `mod` declaration, a `#[path]` attribute or an `include!` of a repository file gives it. A result that names fewer of them still fits. | Test |
| FR-032-AC-46 | When several test functions fit a result, it is inspected when none of them holds a stand-in, and `several-tests` when one does; no stand-in is recorded under its name. A title that the source shows in full is preferred to one with parts that only a run knows. | Test |
| FR-032-AC-47 | A test function whose end cannot be determined is `end-not-found`, and so is a JavaScript or TypeScript test whose title is a string and whose call passes no function literal. The body of a Rust test starts after its parameter list, and a Python test starts at its first decorator. Brackets and quotes in comments, in JavaScript regular expressions, template strings and JSX text, and in every form of Python and Rust string do not end a test. | Test |
| FR-032-AC-48 | A Rust documentation example recorded as `<path> - <item> (line <n>)`, with or without ` - compile`, ` - compile fail` or ` - should panic` after it, is inspected in the example that opens on that line, with the path matched as in AC-44. It is `no-test-found` when no example opens there. | Test |
| FR-032-AC-49 | The work to match a run grows with the number of its results plus the number of test functions, not with their product: a result is compared only with test functions that share its name or a word of its title, and with those of the file it names whose title the source does not show. | Test |
| FR-032-AC-50 | No stand-in is lost. Every stand-in that the search finds in a file that is read is recorded for the test functions around it, as in AC-43. It is placed only when at least one of those functions is the only one that some result of the run leads to, whatever the outcome of that result. A result that several test functions fit, or that is `language-not-read` because a file in an unread language can hold its test, does not say which test ran and places nothing; several results of one test function, such as its parameter cases, place what it holds. A function that looks like a test and has no result, such as a pytest fixture `test_press`, a test that a filter left out or the test around a `t.test(…)` that Node reports alone, places nothing. When a stand-in is not placed, each result of the run that leads to a test or documentation example of that file and would otherwise be inspected is `unplaced-stand-in`, with the file and the line of the first such stand-in. A stand-in of its own is recorded for it as well, but does not answer for the other one. The definition of a stand-in type or function alone is no use of it, and neither is its name in a comment or a string outside the test functions that place one. | Test |
| FR-032-AC-51 | A bound obligation with an open monitoring violation yields exactly one `stale-evidence` finding, at high severity with `cause` `failed-run`, that names each open session, and is not healthy, also when the newest session of that suite and every other bound suite passed. Without a binding it yields the `undischarged` finding that names the session. A closed violation yields no `stale-evidence`. Until a session of that suite over a later period passes, it yields `vacuous-evidence` that says so; after that, the findings are those of a store without it. | Test |
| FR-032-AC-52 | `recordedFailures` lists an open monitoring violation, one item for each session, and no closed one, also when the run history was left out. The text report shows it under `Monitoring sessions` and not under the heading of AC-27, which says that its entries have no effect. | Test |
| FR-032-AC-53 | With a newest session, by covered period or by timestamp, that observed nothing, is incomplete, had nothing that the rule had to check or is behind a hole, a bound obligation yields `vacuous-evidence` whose summary names that session, its outcome and its reasons, and is not healthy. This holds when another suite passes its test, and when no session of that suite ever passed. Without a binding it yields `undischarged` with the same facts. With two suites of sessions, one good state does not make up for the other. A session about another obligation in the suite changes nothing for this one when its document confirms that. A session that is not accepted yields `stale-evidence` with `cause` `missing-run`. A store without a monitoring session, and without a binding that one made, gives the same report as before, byte for byte. | Test |
| FR-032-AC-54 | For two tests of one name in different files of which one carries the criterion, `quoin evidence audit` and `quoin matrix` give the same answer for both orders of the results. The tagged one skipped or absent and the other one passed is `vacuous-evidence`, and `--strict` fails; the tagged one failed is `stale-evidence`; the tagged one passed and the other one skipped, failed or replaced by a stand-in is healthy. | Test |
| FR-032-AC-55 | When the results do not say which of several tests of a name is the bound one (results without a path, two tests of the name in one file), a pass of one of them does not make the criterion healthy. With a failure among them the finding is `stale-evidence`; when all were skipped it is `vacuous-evidence`; otherwise the check `test-origin` is not evaluated and `--strict` fails. `unbackedTests` lists the test with the reason `several-tests` and `candidates`, the files that hold the name, at most ten and then the number left. The line says to record the run again with the file of each result, or to give each test the criterion's tag or a name of its own. A result that states the criterion decides by itself. The audit says the same of a passing result that no recording bound. | Test |
| FR-032-AC-56 | A class method (FR-160) is met only by a passing result of the bound test: a skipped bound test beside a passing test of the same name in another file gives `class-method-missing` in both orders of the results. | Test |
| FR-032-AC-57 | The auditor compares a stand-in with a criterion by the words of both. A name is split at separators, between a small and a capital letter, before the last capital of an acronym that a word follows, and between letters and digits: `HTTPClientMock` is `http`, `client`, `mock`. `MockBrake::new`, `FakePress::new`, `MockEmergencyBrake::new`, `mockBrake`, `BrakeMock` and `mock_brake` each give a `mocked-confirmation` finding for "The emergency brake stops the press.", and `MockClock::new` gives none. A type that names itself a stand-in is also compared without its method, so `MockBrake::default` gives the finding. The words `mock`, `fake`, `stub` and `spy` say nothing of the subject, so a name is also compared without them: `MockBrakeController` and `FakePressDriver` give the finding, and `MockClockController` gives none. A name that matched before without this split still matches. Words are compared as they are written: a plural is another word. | Test |
| FR-032-AC-58 | Whatever the bindings, runs, scans and inspections of a store, every obligation is either in `healthy` or named by at least one finding or not evaluated check, and never both. | Test |
| FR-032-AC-59 | A criterion whose only evidence is a scan has one `scan-result` entry in `unevaluated` that names the suite, the tool, the number of findings and their severity words, is not healthy, and fails `quoin evidence audit --strict`. This holds for a scan with an error-level finding, for a clean scan and for a penetration test with an open finding. Beside a passing test in another suite, a clean scan, a penetration test whose findings were all closed by retest and a SARIF scan whose results all passed or are suppressed leave the criterion healthy; a scan with an open finding of any severity keeps the check, which names the scan, and `--strict` fails. | Test |
| FR-032-AC-60 | After the failing test of AC-24 passes in a later run of its suite, the criterion is healthy again and the failure is not listed. | Test |
| FR-032-AC-61 | A failing result whose test the source held when it was recorded, and that no file holds after the test was renamed or deleted, is listed as no longer in the source and changes no finding, healthy entry or exit code. While a source file cannot be read, the failure counts. When the test left the file that the result names and another file holds a test of the name, a later pass of the name ends the failure, however many files hold the name. A result whose test was not in the source when it was recorded is never taken for gone. | Test |
| FR-032-AC-62 | While a run record cannot be read, `quoin evidence audit` calls no obligation healthy: each obligation that would be healthy is reported as the check `recorded-failures` under `unevaluated` with a reason that names the record, so that `--strict` does not pass, and a `run-record-unreadable` diagnostic names it. | Test |
| FR-032-AC-63 | The text of `quoin evidence audit` ends with the text of What healthy does not establish, also when it reports findings, and the JSON carries the same text as `healthyLimits`. | Test |
| FR-032-AC-64 | `quoin evidence inspect-mocks` records these Python stand-ins of a test, in its body or its decorators: `Mock`, `MagicMock`, `AsyncMock`, `PropertyMock`, `NonCallableMock`, `NonCallableMagicMock` and `create_autospec`, called bare or through `mock`, `unittest.mock` or `mocker`; `patch`, `patch.object`, `patch.dict` and `patch.multiple`, bare when the file imports `patch` from `mock` or `unittest.mock`, or through `mock`, `unittest.mock` or a `mocker` fixture; `mocker.stub`; and `setattr`, `setitem`, `delattr` and `delitem` of `monkeypatch`, or of a name that `monkeypatch.context()` gives. It names what is replaced when the source writes it as a literal or a name, such as `press.stop`, and the class of a `spec` otherwise, such as `MagicMock.Press`. A comment, a string, a call such as `client.patch(url)` and a file without these forms give no stand-in. | Test |
| FR-032-AC-65 | `evidence audit` and `matrix` accept `--external-source SUITE=CHECKOUT` to evaluate declared external evidence. A passing retained result whose test and mock inspection are supported by the pinned file can discharge the criterion. Worktree edits and the consumer's mock inspection cannot replace those bytes. | Test |
| FR-032-AC-66 | A missing checkout, an origin or commit that cannot be verified, an unavailable test, or a historical result with no retained command is unevaluated and does not make the criterion healthy. A newer run than the source declaration makes that external evidence stale until the declaration names the new run. | Test |
| FR-032-AC-67 | `evidence inspect-mocks` on a declared external suite reports its tests as externally uninspected. It does not inspect a consumer file of the same name. | Test |
| FR-032-AC-68 | `quoin evidence audit --help` says what each group of findings means, that a run's revision is not compared with the present state, and that evidence stays healthy until its suite is recorded again. | Test |
| FR-032-AC-69 | (PLAT-3550) When every counted result of a criterion comes from a test that the source holds without the tag of the criterion, and no newest run has a result of a test that carries it, the audit names the criterion and both tests: in the text, which then does not say that there is nothing to report, in the JSON member `resultsOfOtherTests`, and on stderr, also of `quoin matrix`. The criterion stays healthy, because a result may name its criterion itself (FR-030, row 7), and `--strict` does not fail for it. With a result of the tagged test other than a skip nothing is named, and a test that the source does not hold is not judged. | Test |
| FR-032-AC-70 | (PLAT-3550) A tagged test that was only skipped in the newest runs has no result in this sense: the criterion that another test's result backs is named as in FR-032-AC-69, with the words that the tagged test was skipped. | Test |
| FR-032-AC-71 | (PLAT-3589) When one test with the tag of a criterion has a result and another one with the tag was only skipped in the newest runs, the audit names the criterion and both: in the text, which then does not say that there is nothing to report, in the JSON member `taggedTestsSkipped`, and on stderr, also of `quoin matrix`. The verdict stays, and `--strict` does not fail for it. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) (the store it reads), [FR-031](./FR-031-catalog-driven-advisor.md) (the catalog method conformance is checked against), quire-rs [FR-053](ix://agent-ix/quire-rs/FR-053) (the obligations it compares)
- **Downstream**: [FR-115](./FR-115-evidence-backed-test-matrix.md) (consumes `cause` verbatim) and [FR-167](ix://agent-ix/dossier/FR-167) (via FR-115); the consuming workflow decides whether a finding blocks; this command reports and, under `--strict` or a class policy's `gate: true`, exits non-zero

> **CR note (PLAT-2543, 2026-12-23):** A criterion read healthy while another test of
> it had failed last: the failure was only listed. AC-24, AC-27 and AC-31 are rewritten,
> and AC-60 and AC-61 are new. A project with a known failing second test fails
> `--strict` from this release on.

> **CR note (PLAT-2599, 2026-12-22):** The audit ended without a word for a criterion
> that only a scan spoke for, so `--strict` passed although the scan had an error-level
> finding. AC-58 and AC-59 are new.
>
> **CR note (PLAT-2544, 2026-12-22):** The checks read the first result of a name and
> ignored its file, so a criterion was healthy although its test was skipped and only
> a test of the same name in another file had passed. AC-54 to AC-56 are new, AC-4
> says whose outcome counts, and AC-25 keeps a failure that a pass without a path does
> not surely end.
>
> **CR note (PLAT-3220, 2026-12-25):** AC-25: a pass at an unclear path ended a failure at
> the same text although the two can be files of two folders.
>
> **CR note (PLAT-2586, 2026-12-22):** AC-15 compared `MockBrake` as one word
> with the words of the criterion, so a test whose only object was
> `MockBrake::new()` was healthy for a criterion about the brake. AC-57 says how
> a name is split. The inspection record holds the name as the source has it, so
> an existing record needs no new inspection.
>
> **CR note (PLAT-1555, 2026-12-22):** A violation that a monitoring session
> recorded is not superseded by a later pass and keeps its criterion out of the
> healthy set until a signed record closes it and a later period passes. Every
> suite of sessions of a criterion has to be in a good state, which is the
> exception AC-1, AC-4, AC-8, AC-22, AC-24 and AC-31 name. AC-51..53 are new. Nothing changes
> for any other run.
>
> **CR note (PLAT-2532, 2026-12-22):** AC-50 let a result that several test
> functions fit place the stand-ins of each of them. A mock in a pytest fixture
> then counted as placed when a test elsewhere had the fixture's name, and the
> test that used the fixture was healthy. Now only a result that leads to one
> function places a stand-in.
>
> **CR note (PLAT-2526, 2026-12-22):** `inspect-mocks` read every Rust, Python and
> TypeScript file of the repository and never checked that it had read the tests
> of the named suite. A C suite gave `injections: 0`, and its rows were healthy.
> AC-35..50 make the record say which tests were inspected. "A file in an unread
> language holds the test" is not enough: a CTest name stands only in the build
> file. "The inspector found a test function of this name" is not enough either:
> a C test is then healthy when a Python binding or a web test has the same name,
> and a test without a mock is reported for the mock of its namesake in another
> class. So the tool decides the languages, a named file binds, every class and
> title in the name must match, a tie is no answer, and a stand-in that is in no
> test of the run leaves its whole file without an answer: the source alone
> cannot say that a function named like a test is one. Existing inspection
> records carry no statement, so their suites are not evaluated until
> `quoin evidence inspect-mocks` runs again. C and C++ inspection is not built.
>
> **CR note (PLAT-2512, 2026-12-22):** The audit said "no evidence is bound" both
> for a criterion that never ran and for one that ran and failed, and said
> nothing of a failure beside a pass. AC-22..31 add the standing-failure rule,
> the summary that names the failures and the optional `recordedFailures`
> member. No status, severity, healthy set or exit code changes.
>
> **CR note (PLAT-1760, 2026-11-15):** `stale-evidence` folded a missing run and a
> failed run into one kind, distinguishable only by parsing `summary`. AC-18..21
> add the typed `cause` the auditor now sets. It is a new optional key on the
> `Finding` JSON, so the canonical bytes of a `stale-evidence` finding change;
> no other kind's bytes do.
>
> **CR note (PLAT-2543, 2026-12-23):** An unreadable run record dropped the
> failures of its suite without a word, and a test that lost its tag or was
> deleted took its failure with it. FR-032-AC-29 and FR-032-AC-61 are restated,
> and FR-032-AC-62 is new.
>
> **CR note (PLAT-2525, 2026-12-22):** The audit counts stored tests by the shared
> rule of FR-030-AC-46 and names those that the source no longer backs.
> FR-032-AC-29 no longer withdraws a failure. FR-032-AC-32 to FR-032-AC-34 are new.
>
> **CR note (2026-10-29, PLAT-1213):** The suspect-link check is removed with the
> binding hash it compared (FR-030 CR note). FR-032-AC-2 and TC-138 are withdrawn;
> FR-032-AC-1 and FR-032-AC-8 lose their hash clauses, and the `suspect-link`
> finding kind, its `evidence_suspect` receipt reason (FR-065) and the
> `suspect-link` evidence-reference state of the authored argument view ([FR-047](ix://agent-ix/dossier/FR-047))
> go with it. The `suspect` evidence status of FR-115 remains for the
> mocked-confirmation, insufficient-independence and vacuous-evidence kinds. The
> ids are not reused.
>
> **CR note (2026-09-30, agent-ix/quoin#658):** The ratchet is removed: `quoin evidence audit
> --ratchet`, `quoin evidence baseline` and the `baseline.json` they read and
> wrote. Nothing in this repository used it. FR-032-AC-11 and FR-032-AC-13 are
> withdrawn, and so is the `ratchet`/`delta` row that shared the id
> FR-032-AC-8; the other FR-032-AC-8 row (every check folds over all
> bindings) stands. TC-144, TC-147 and TC-258..TC-260 are withdrawn with them.
> The Ratchet section, the baseline input, the absent-baseline clause of CON-3
> and AC-15's ratchet-key sentence are removed, and so are the baseline
> clauses of AC-16 and AC-17. The ids are not reused.
>
> **CR note (PLAT-1086, 2026-09-27):** AC-17 is new. Line 28 already named a
> failed run as one of the three ways evidence rots, but no AC was precise
> enough to test it: AC-3 covers a missing run, and
> AC-4's vacuity fires only when a bound symbol is skipped or absent, never
> when it ran and failed. `rust/crates/quoin-auditor/src/audit/ladder.rs`'s
> only outcome-aware check was the vacuity rung, which asks
> `entry.outcome == Skip` and nothing else — a suite that ran the tagged test
> and reported `fail` at HEAD read as healthy on a red build. An upcoming
> computed matrix reads `healthy` as "bound by a passing run", which made the
> gap load-bearing rather than cosmetic.
>
> **CR note (#204, 2026-08-22):** AC-15 is new — the third class of finding
> only manual review caught in battletest pass 2. Epic `agent-ix/quoin#197`.
>
> **The measured case.** `FR-017-AC-7`'s trusted-UI confirmation had **no
> implementation**, and its test passed by injecting `Confirmation::allow()` —
> mocking exactly the behaviour the criterion verifies. Green test, green
> acceptance criterion, absent behaviour. Nothing in any tool surface said so.
>
> **Extended, not rebuilt**, as #204 asked: a new `Finding` kind on the existing
> auditor, ratcheting through the existing `<kind>:<obligation>` key. A second
> system would need its own baseline, its own gate and its own reasons to be
> ignored.
>
> **The auditor reads the store, not source.** `quoin evidence inspect-mocks`
> is the CI-facing producer: it records a completed source inspection,
> including an empty result. `audit`, `baseline` and
> `assurance` read the newest record of each suite. Absent means *"nobody
> looked"*, never *"nothing was mocked"*: the report names the check and suites
> as `not-evaluated`, excludes those obligations from `healthy`, and a strict
> gate fails rather than publishing a clean bill it did not earn.
>
> **Only when every binding is mocked.** One suite standing in a dependency
> while another exercises the real path is ordinary test design, and flagging it
> would fire across most of the corpus for a reason unrelated to this defect.
>
> **`medium`, not `high`.** This is a heuristic over identifiers: a legitimate
> mock can share a noun with the statement it appears under. The floor requires
> half the injected identifier's words to be the statement's own — which is what
> `Confirmation::allow` against a *trusted-UI confirmation* criterion looks
> like, and what `FakeClock` does not.

> **CR note (PLAT-3550, 2026-12-30):** FR-032-AC-68 is new: the help states the limit that AC-3 has had since
> its finding for a run behind HEAD was withdrawn. The captured help page that still named the finding is removed.
