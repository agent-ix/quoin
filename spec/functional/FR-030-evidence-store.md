---
id: FR-030
title: "The evidence store as the artifact of record"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/FR-053"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-029"
    type: "requires"
---

# FR-030: The evidence store as the artifact of record

## Description

`quoin` SHALL persist what was verified, against which statement, by which run —
in a file store under `spec/evidence/` — and SHALL expose verbs to transcribe a
run and collect unreferenced records.

Every quoin verification surface recomputes its view from scratch and emits a
report; nothing persisted what was checked. That is the "green matrix over dead
links" failure mode, already observed at ecosystem scale: **1,014 trace tags
binding to nothing while matrices read as covered**
([quire-rs#72](ix://agent-ix/quire-rs/FR-050)).

### Governing principle: store only what cannot be recomputed

Run outcomes are facts
about the past — nothing can re-derive them tomorrow. **Obligations are not.**
They are re-derived live from quire ([FR-053](ix://agent-ix/quire-rs/FR-053))
on every read, so they cannot drift out of agreement with the spec. A stored
copy would be one more thing to keep in sync, and the thing it would most likely
disagree with is the requirement itself.

### Authored → markdown; machine-transcribed → JSON

`suites.md` and `inspections.md` are validated corpus documents
(`spec-artifacts-process` FR-006). `bindings.json`, `runs/**` and analysis
companion documents are machine-written, typeless and corpus-invisible; their
shapes are the protocol owners'. A differential report is retained as an
allowlisted projection, and an authorization-policy result as its original
closed result document, each in a separate companion file rather than as a
`RunRecord` field. Companion paths are derived from the paired run's suite and
timestamp.

No SQLite anywhere. quoin writes files; parsing, loading and indexing for an
application belongs to the consuming application, and a derived index inside the store
would be a second source of truth for facts the files already hold.

### The store lives under `spec/`

quire-rs CR-045 bounds the document walk to `<scope>/spec`, so the authored half
is only a validated corpus document if it lives there. **[RAN]** the alternative:
a typed, well-formed registry at the repository root minted nothing and was
reported nowhere, while the identical file under `spec/` was walked, validated
and minted its ids. agent-ix/quoin#79's original layout rested on the premise
that quire "validates them wherever they live", which measurement contradicts.

### The suite is the atomic unit

One file per (suite, timestamp); aggregation is a view. A differential report
and its run record form one logical retained pair at the same suite and
timestamp. A partial run must never be able to masquerade as a full one — the
`make ci` / `make ci-python` split already caused exactly that rot (quire-rs
TC-715), where a green "CI" meant one of two suites. A re-run at the same
timestamp must be the identical record, and a different record is refused; a
retained differential-report pair is immutable at its key. Flake history is analytics, not the record of
record.

### Auto-bind

First discharge binds without asking. Requiring a signature on something the
evidence already proves puts a gate in front of the common case and teaches
people to click through it.

## Inputs

- Normalized run entries keyed on FR-051 stable symbol identities; for the
  differential-report adapter, the accepted source report bytes that produced
  those entries
- A validated `quire coverage --json` payload, for the obligations of the day, the
  source tests and the source files that could not be read

## Outputs

- `spec/evidence/runs/<SUITE-N>/<timestamp>.json` — one run of one suite
- `spec/evidence/analysis-reports/<SUITE-N>/<timestamp>.json` — the canonical
  `quoin.analysis-report-projection/v1` allowlisted projection paired with a
  differential-report run, or the canonical
  `authorization-policy-analysis-result/v1` source result paired with a
  Cedar-analysis run, or the canonical `monitoring-session-result` document
  paired with a monitoring-session run ([FR-280](./FR-280-run-and-record-a-monitoring-session.md)), at the same suite
  and timestamp
- `spec/evidence/bindings.json` — obligation → evidence, with the origin of each test
- `spec/evidence/customer-artifacts/<artifact-id>.json` — one customer-supplied
  record or document, retained as a description and a locator, never as content

## Behavior

- Every write SHALL be canonical: key-sorted, stable ordering, two-space JSON
  with a trailing newline, so a PR diff of the store **is** the per-PR delta.
- The store SHALL bind an obligation only on a **passing** symbol. A failing or
  skipped result is evidence the suite ran, which the run record already holds;
  binding on it would make the store agree with a red build.
- The store SHALL join a run entry to a declared symbol by the entry's `path` and `qualified_name` (FR-051 identity). For an entry with no `path`, the qualified name joins only when the source holds one test of that name, tagged or not, or holds all of them in one file and each carries the criterion, and no unread file may hold the name. Otherwise the store SHALL report the join ambiguous, name the files that hold the name, and join the entry to none of them. The same holds for an entry whose file holds several tests of the name of which not each carries the criterion; the trace ids on the entry still bind the criteria they name, because the mark is what binds.
- The store SHALL write a run record whatever its outcome. A suite that stopped
  passing is exactly what a freshness check needs to see.
- When the differential-report adapter accepts a report, then `quoin evidence
  record` SHALL retain its allowlisted `quoin.analysis-report-projection/v1`
  at
  `analysis-reports/<SUITE-N>/<timestamp>.json` and write its run at
  `runs/<SUITE-N>/<timestamp>.json`.
- When the Cedar-analysis adapter accepts a policy-analysis result, then
  `quoin evidence record` SHALL retain the complete canonical
  `authorization-policy-analysis-result/v1` document at
  `analysis-reports/<SUITE-N>/<timestamp>.json` beside its run. The complete
  source result preserves all six exact question verdicts and child-step
  results, including `unrecognized_output`, which has no `RunEntry` outcome.
  Reopening the paired key SHALL read and validate this document, not depend on
  the immediate adapter response or reconstruct the verdict from `RunRecord`.
- The store SHALL pair the two files only by this exact canonical key; neither
  file may identify a different suite or timestamp.
- A retained analysis-companion/run pair SHALL be immutable while retained.
  Repeating a record operation for the same key and byte-identical companion
  and run is idempotent. A reader SHALL refuse analysis qualification if exactly one
  member exists, the companion is invalid, or it does not match the stored
  run's suite, timestamp and question/entry cardinality and mapped outcomes.
- When an interrupted publish leaves one byte-identical Cedar-analysis pair
  member and its exact peer is absent, the store SHALL write only the missing
  member when replaying the identical request. When an existing member differs
  from the replay, the store SHALL refuse without changing either file.
  Existing runs without companions remain readable by legacy audit views but
  cannot qualify as analysis results.
- For a differential-report pair, the projection's optional `selection`
  member (FR-151) is part of the projection bytes. The reader also checks its
  disposition and mapped outcome, including zero entries for disagreement; its
  projection has no entry identity and cannot select among run entries.
- For an authorization-policy pair, each question in the retained result is
  matched by `cedar:<question id>` to the corresponding run entry, with the
  `unrecognized_output` question intentionally having no entry. Readers reopen
  the canonical result document to preserve all six exact verdicts; they do
  not infer `analysis_failed`, `unavailable` or `timed_out` from the shared
  `Error` outcome. For every represented question, the result's authored
  `traces` SHALL equal the matched entry's `traceIds`, and the result's
  `cedar_version` SHALL equal the immutable Cedar version in the run's tool
  identity. A mismatch invalidates the pair.
- For a monitoring-session pair, the run's one entry carries the SHA-256 digest
  of the document's stored bytes in `config.session_digest`, because the entry
  alone does not repeat what the document says. The document names the criterion too,
  and a reader accepts no pair of which the two differ. The document is published
  before the run. FR-280 states when a reader accepts the pair.
- The `schemaVersion` of a monitoring-session run SHALL be 2, that of a run that
  states its source 3 ([FR-296](./FR-296-state-the-source-of-a-recorded-run.md)), and
  that of every other run 1, so that a Quoin that does not know a form refuses the
  record instead of misreading it (FR-280-AC-28, FR-296-AC-11).
- A suite SHALL hold either monitoring sessions or other runs and scans. The
  store SHALL refuse the other kind before it writes anything (FR-280-AC-27).
- `gc` SHALL remove no file of a suite of monitoring sessions, because the sessions
  themselves show whether one follows another (FR-030-AC-51).
- When `gc` removes an analysis companion, the store SHALL remove its exact
  paired run in the same operation; when it retains that run, it SHALL retain
  the companion too.
- The `record` verb SHALL report a trace id that binds no criterion rather than
  dropping it, and tell two cases apart. An id that the specification does not declare is
  **unmatched**: that is the quire-rs#72 class arriving from the other direction, a test
  claiming to verify something the spec does not state. An id that the specification
  declares, such as the id of a test case row or of a validation criterion, is
  **declared**: Quire backs the row through it, and it binds nothing here (FR-030-AC-75).
  [FR-120](./FR-120-trace-marks-in-test-result-output.md) states which ids are declared.
- The `record` verb SHALL exit 1 (Partial: the status that still prints the payload on stdout), after the run record and any bindings are published, when a trace id is unmatched (FR-030-AC-32), and, for an adapter whose entries are test cases (`entries`, `junit`, `agent-eval`, `contract-conformance`), when the run has at least one entry, no entry carries a trace id and no entry's test carries the tag of a criterion (FR-030-AC-33). A run that carries trace ids and binds nothing only because every entry failed, errored or skipped exits 0 (FR-030-AC-34), except a monitored log in which nothing was observed: that exits 1 ([FR-277](./FR-277-fsl-monitor-run-evidence.md)). Recordings whose entries bind nothing by design (`cargo-mutants`, `stryker`, `mutmut`, and `sbom` without `--discharges`, FR-041-AC-7) exit 0 when no id is unmatched (FR-030-AC-35).
- A test below the repository root in a folder that has its own `spec/` folder, with at least
  one document that declares an `id`, belongs to that nested project. It SHALL give the outer
  project's criteria no binder, and a result entry of such a test, whose name no test of the
  outer project has, SHALL bind nothing by its trace ids. A QSL declaration in a nested project SHALL not be a formal
  rule of the outer project, at the working tree or at a revision (FR-030-AC-81).
- The `record` verb SHALL refuse a `--timestamp` more than 5 minutes ahead of the current
  clock (FR-030-AC-78), and a `--suite` that the suite registry of the store does not declare
  (FR-030-AC-80).
- `quoin evidence record --measured-suite <SUITE>` SHALL state on the run record, in the member
  `measuredSuite`, the suite whose tests a mutation run measured
  ([FR-039](./FR-039-mutation-score-threshold.md)). A run record with `measuredSuite` has
  `schemaVersion` 4, so that a Quoin that does not know the member refuses the record instead of
  dropping it; it states its `source` like any other run. A record without the member does not
  write it and keeps the version it had.
- With `--measured-suite`, `quoin evidence record` SHALL refuse the recording and store nothing when an entry of the
  run is not labelled `metric: mutation-score` or carries a trace id, when `--discharges` is given,
  when the named suite is the run's own, and for a recording that is not a run of entries (a scan, a
  monitoring session, MC/DC). A named suite without a recorded run is accepted, because a CI job may
  record in any order; the audit names it.
- A run with `measuredSuite` SHALL create no binding. FR-030-AC-33 does not apply to it.
- The store SHALL serialise recorders on a writer lock held from the run write to the graph write, so concurrent recordings never drop each other's bindings (FR-030-AC-20). A recording interrupted between those writes SHALL be completed by repeating the same request, without a second run record (FR-030-AC-21).
- The store SHALL NOT replace a run, scan or mock-inspection record at an occupied `(suite, timestamp)` key with different content (FR-030-AC-22).
- `gc` SHALL record what it deletes in a retirement log before deleting it (FR-030-AC-23).
- `gc` SHALL keep and report a record it cannot read, collecting nothing from that suite's family (FR-030-AC-23).
- Taking the writer lock SHALL NOT create a file in the consumer's repository tree on Unix (FR-030-AC-25).
- The store SHALL refuse to write or remove a path outside its root (FR-030-AC-24).
- `gc` SHALL retain the **newest** run per suite — by `timestamp`, never by
  filename. Dir-per-suite keeps the policy local, so an expensive suite's
  retention or `.gitignore` decision touches one directory.
- `gc` SHALL also retain, for each standing failure, the latest run that holds
  it (FR-030-AC-53). For each failure of a retained run, standing or ended, `gc`
  retains what later runs are judged with: the latest later pass of the test at each
  path and without one, the latest run and the latest failing run of each file that its
  results name, also when they name one file only, and for each file that stood beside
  another one in a run the latest such run (FR-030-AC-53, FR-030-AC-54). [Which failures stand](#a-run-that-holds-a-standing-failure-stays)
  is the rule of FR-032.
- When `gc` deletes runs of a suite, it SHALL first write to `test-files/<suite>.json`,
  for each test, at most two of the files that those runs and the earlier file name for
  it (FR-030-AC-79). The audit and `gc` SHALL count these files among the files of the
  test. IF that file cannot be read, THEN `gc` SHALL delete no run of the suite and the
  audit SHALL treat it as an unreadable run record.
- `gc` SHALL also retain each run and scan whose path, or the path of its companion
  document, [another record of the store names](#a-record-that-another-record-names-stays)
  (FR-030-AC-55).
- `quoin evidence audit`, `quoin matrix` and `quoin advise` SHALL give the same answer
  over the store before and after `gc`
  ([what the matrix says](#what-the-matrix-says-of-an-older-run-stays), FR-030-AC-56).
- An absent store SHALL read as empty rather than as an error.
- Every newly recorded run or scan SHALL carry an immutable tool version. A
  bare name or mutable label is refused before evidence intake, and a
  finding-format payload naming a different tool is refused rather than
  silently replacing the caller's attested identity.
- When an evidence record is submitted, the store SHALL validate every required
  and optional field against the declared record contract, including field
  types, identities, collection members and content encoding, before writing
  (FR-030-AC-26, FR-030-AC-27).
- The store SHALL reject malformed evidence before publishing any file and
  leave all existing bytes unchanged (FR-030-AC-26, FR-030-AC-27).
- The store SHALL preserve submitted values without trimming, normalizing or
  repairing them (FR-030-AC-26).
- The store SHALL retain the version of each real tool and each result-
  affecting run input on the corresponding `SUITE-004` entry. An OSV-Scanner
  entry SHALL retain the exact OSV mirror date used as
  `config.osv_mirror_date`.
- The `make real-tool-test` target SHALL record an unavailable required tool's
  entry with `outcome: error` and `config.execution_state: not-executed`, and
  the target SHALL NOT record a passing outcome.
- The store SHALL accept record timestamps only in the canonical UTC form
  `YYYY-MM-DDTHH:MM:SS[.mmm]Z`, where the year is 0001 through 9999, the date
  and time are valid Gregorian values, and `.mmm` is either absent or exactly
  three ASCII millisecond digits. Seconds are 00 through 59, and `T` and `Z`
  are uppercase (FR-030-AC-28).
- The store SHALL reject offset timestamps, non-canonical spelling and invalid
  dates or times before using a timestamp in a path or ordering decision
  (FR-030-AC-28).
- The store SHALL order accepted timestamps by their parsed UTC instants, with
  the record path as the deterministic tie-break when two accepted timestamps
  denote the same instant (FR-030-AC-12, FR-030-AC-28).
- If another record in the same suite family already has the accepted instant,
  the store SHALL refuse a different timestamp spelling without publishing a
  file or changing existing bytes (FR-030-AC-31).
- The store's `list` and `latest` operations SHALL treat a stored record with
  an invalid or non-canonical timestamp as unreadable, report it and retain its
  file (FR-030-AC-29).
- The store's `latest` operation SHALL NOT use a stored record with an invalid
  or non-canonical timestamp to select a latest record (FR-030-AC-29).
- The `gc` command SHALL retain all valid records from a suite family when any
  record has an invalid or non-canonical timestamp (FR-030-AC-23, FR-030-AC-29).
- The store SHALL decode store and source content as strict UTF-8
  (FR-030-AC-29).
- The store SHALL reject unreadable or invalid-UTF-8 store records and adapter
  source files before publishing any record, without replacement-character
  decoding (FR-030-AC-29).
- The store's `list` and `latest` operations SHALL report a listed record that
  disappears or cannot be decoded (FR-030-AC-13, FR-030-AC-29).
- The store's `latest` operation SHALL return no record for a suite when any
  listed record is missing or unreadable, rather than choosing an older record
  (FR-030-AC-13, FR-030-AC-29).
- The `gc` command SHALL report and retain a suite family when any listed record
  is missing or unreadable (FR-030-AC-23, FR-030-AC-29).
- IF a stored run, scan, mock-inspection or coverage record has a timestamp more
  than 5 minutes ahead of the current clock, THEN the store SHALL select no newest
  record, qualify nothing and collect nothing by it; `quoin evidence audit` SHALL
  call no criterion healthy and name the record, `quoin evidence record` SHALL
  name it in a warning, and the release export SHALL refuse the store
  (FR-030-AC-77).
- The FR-116 evidence qualifier SHALL refuse to qualify a run with no entries
  (FR-030-AC-30).
- The FR-151 differential-report reader SHALL preserve an empty report-backed
  disagreement as a disagreement that cannot qualify positively
  (FR-030-AC-30).

### A run that holds a standing failure stays

A failure stands until a strictly later run of its suite passes the same test
(FR-032-AC-25). That pass is the only thing that ends it. `gc` ends none: a run
that holds the last word on a failing test is kept, however many newer runs of
other tests the suite has. For the same reason `gc` keeps the pass that ended a
failure when the run of that failure stays for another one. Without the pass the
ended failure would stand again.

Whether a pass ends a failure also depends on the files that the runs name for the
test: with two files, a pass or a failure without a path matches no other entry. So
`gc` keeps the latest run that names each file of a test with a failure in a kept
run, also when there is one file. Without that run a later pass in a second file
would be the only one that names a file, and would end a failure that no pass ended.

A run that is recorded after `gc` is judged on the runs that are left, also when its
instant is earlier than theirs. A pass that `gc` deleted ends no failure that is
recorded later.

The files of a test outlive the runs that named them. A test passes at one file, then
passes without a path, then `gc` runs, then it fails without a path and passes at a
second file: the last pass names a second file, so it does not end the failure, as
without `gc`. Before `gc` deletes runs, it writes to `test-files/<suite>.json`, for each
test, the files that the deleted runs named, at most two of them. Past one file a pass or
a failure without a path matches no other result, however many more there are, so two
are enough. Of more than two, `gc` keeps two relative paths that differ once `.` and `..`
are resolved, or two with different file names, when the runs name such two, because the
audit resolves no two of those to one file. Otherwise it keeps the two that share the
fewest trailing parts. The file
grows with the tests of the suite, not with its runs. It is written before any run is
deleted, so a `gc` that stops in between leaves names of runs that are still there, and a
repeated `gc` writes the same names again. A store without the file is read as before.
`gc` writes no file that it cannot read back: a test without files, with more than two,
with a file twice or named twice, a member this version does not know, another suite or
version. Such a file, written by hand or by another tool, stops `gc` for the runs of the
suite and the audit for its failures, as an unreadable run record does. A test whose runs
are all deleted by hand keeps its files there until the file is deleted too.

`gc` reads no source and no requirement. So it keeps the failure of a test that
names no criterion too: the source can still join it to one. The one exception is
an entry of a mutation score without a trace id, because a surviving mutant is no
failure of a criterion (FR-032-AC-30).

A test that was renamed or removed never passes again, so its failure and that run
stay. `gc` cannot see that the test is gone, because it reads no source.

The store does not grow with the number of runs. For one test at one path that
names one set of trace ids, at most one failing run stays for its failure. For one such
test at one path at most one passing run, the latest run, the latest failing run and the
latest run beside another path stay as well. Of every test, at most two file names stay
in `test-files/<suite>.json`.

A run that Quoin v0.53.0 or older collected is gone. Its retirement log gives the
number of failed and errored results, not the tests. Only the history of the
repository still has the run. When the file is put back, the audit names its
failures again.

### What the matrix says of an older run stays

`quoin matrix` judges a criterion by the newest run of a suite, and it also reads the
older ones (FR-153-AC-5). So `gc` keeps:

- the latest pass of a test that failed, had an error or was skipped in the newest
  run. The matrix names it as superseded, and the criterion as `stale`;
- the latest run that names a criterion which the newest run does not name. The matrix
  then says that the newest run lacks it, and not that no run ever named it;
- the newest run that holds a test of a binding, whatever its result. The matrix names
  it as the run that backs the criterion (FR-115-AC-30);
- all runs of a suite that share one instant. They contradict each other, and the
  matrix refuses the suite. With one of them deleted the other would count;
- a run whose companion document cannot be read or does not match the run. The matrix
  reports it, and `gc` names it as skipped.

Beside the last two, this keeps at most one run for each test and criterion of the newest
run, one for each criterion that the suite has named, and one for each binding.

### A record that another record names stays

An Inspection attestation lists the files that a person examined. When one of them
is gone, the attestation no longer qualifies its criterion. A release provenance
file lists the runs of a release by path and digest, and the export refuses when one
is missing. A stored discharge fact cites a run as
`evidence://runs/<suite>/<file name without .json>`, and its clause is open when the
run is gone. So `gc` keeps every run and scan that another file of the store names by its
path, with or without `.json`, whatever kind of record that file is.

`gc` checks no signature, so an unsigned attestation keeps its files too. When a file
that could name a record cannot be read, nobody can say what it names: `gc` names the
file as skipped and deletes nothing.

These references keep nothing:

- A mock inspection names its run by timestamp and speaks for that run only while it
  is the newest one (FR-032-AC-40).
- A retirement log names what is gone.
- `test-files/<suite>.json` names files of the repository, not records.
- A file outside the store, such as a run observation, is not read.

### Customer artifacts

A pack clause can expect a record or document that only the customer holds (a
complaint record, a supplier agreement). No toolchain run produces such an artifact, so a
run, scan or experiment can never stand for the artifact. A person retains the artifact as a
customer artifact, and the clause cites the customer artifact like any other retained record.

- When a person runs `quoin evidence record-customer-artifact --repo <dir>
  --artifact <path|->`, the store SHALL retain the document at
  `customer-artifacts/<artifact-id>.json`; the library operation
  `evidence.record_customer_artifact` takes the same document.
- The store SHALL accept a customer artifact document of exactly the members
  `artifactId`, `title`, `location`, `suppliedBy` and `suppliedAt`.
- The store SHALL keep the document as submitted plus `schemaVersion`, where
  `title` names the artifact, `location` is an opaque locator in the customer's
  own system (a URL, a document-system id, a repository path), `suppliedBy` names
  the person or role at the customer who supplied the artifact, and `suppliedAt`
  is a canonical UTC timestamp.
- The store SHALL NOT copy, open, fetch, hash or inspect the artifact itself
  (FR-030-CON-4, FR-030-CON-5); the record vouches that the customer supplied the
  artifact, not that the artifact's content is adequate or unchanged.
- The store SHALL accept an `artifactId` of 1 to 64 bytes of ASCII letters,
  digits and `-`, keep the `artifactId` as submitted, and lowercase only the file
  name in the path.
- If an `artifactId` is outside that bound, then the store SHALL refuse the
  document as `invalid-identifier`; if a different `artifactId` folds to an
  occupied file name, then the store SHALL refuse the document as
  `case-collision` (FR-130's identifier rules).
- The store SHALL accept every other member only as a non-blank string, with
  `title` and `suppliedBy` at most 256 bytes and `location` at most 2048 bytes.
- The store SHALL treat a customer artifact as append-only at its file name: an
  identical replay is a no-op, and a different document at an occupied name is
  refused with `RecordIntegrity` and the stored bytes unchanged. A person
  supplies a replacement under a new id.
- The `gc` command SHALL NOT collect a customer artifact.
- The store SHALL give a customer artifact the retained kind `customer-artifact`,
  the kind a pack lists in the catalog `producers` of an output the customer
  supplies (FR-211).
- The store SHALL validate a customer artifact in full before writing it.
- If a stored customer artifact file is not valid or its `artifactId`, lowercased,
  differs from its file name, then the store SHALL report an error naming the
  file and SHALL NOT read the file as an absent record.

### External test evidence

Declare the suite in `spec/evidence/suites.md`. Retain its run and use the
ordinary criterion, suite and symbol entry in `bindings.json`. The result
identifies the test file with a repository-relative `path` or a
`path::symbol` symbol. For example, `spec/evidence/external-suites.json`
can associate the run with its source and the command actually executed:

```json
{
  "import": {
    "repository": "https://github.com/example/producer",
    "revision": "1234567890abcdef1234567890abcdef12345678",
    "run": "2026-01-01T00:00:00Z",
    "command": "cargo test --test contract checks_the_contract -- --exact"
  }
}
```

`quoin evidence audit --external-source import=/path/to/producer` and
`quoin matrix --external-source import=/path/to/producer` use the declared
commit from the local checkout. They SHALL verify the checkout's origin and
read the committed file. They SHALL treat an unknown command as missing
evidence. The command is a retained statement about the run and is never
executed by the audit. The static tag status still describes the consumer
source. The evidence status accounts for the declared external test.
Recording a newer result for a declared external suite SHALL retain the run
without inferring consumer paths or changing the explicitly maintained bindings.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-030-CON-1 | quoin SHALL NOT execute a consumer's suite. It transcribes; the consumer's CI runs (ADR-0011 invariant 1). | Architecture | Inspection |
| FR-030-CON-2 | The store SHALL NOT persist an obligation's statement, document or method — only its id. Anything re-derivable is re-derived, so the store cannot disagree with the spec. | Architecture | Test |
| FR-030-CON-3 | The store SHALL NOT contain a database or a derived index. Files only. | Architecture | Inspection |
| FR-030-CON-4 | The store SHALL NOT compute or persist a content identity, digest or size of a customer artifact. | Architecture | Test |
| FR-030-CON-5 | The store SHALL NOT read the artifact a customer artifact's `location` names. | Architecture | Test |

### Which recorded tests still count

A binding says that a test passed once. The test can lose its tag, get another
name or leave the source, and the binding does not change. Evidence never becomes
better because a test, a tag or a file is gone: what failed stays visible, what is
unknown says so, and what is withdrawn is named.

When the store binds a test, it also stores the **origin**: what the source said
about that test at that moment, and the **files** in which it found the test. Later,
one shared rule compares the origin with the source of the day. It decides for each
test of a binding, and gives the counted bindings plus a list of the tests that the
source no longer backs. A test name is matched together with its file when the result
has a path and that file still holds the test; otherwise the name alone decides, so a
test that moved to another file with its name and tag still counts. A test whose own
file is unread is the exception, described below the table.

| Case | Stored origin | Test now, by its own file while that is unread | Criterion tagged on another test | An unread file matters | Newest run of the suite | Result |
|---|---|---|---|---|---|---|
| 1 | any | any | any | any | no record | counts |
| 2 | any | any | any | any | failed | stays |
| 3 | tagged | tagged | any | any | not failed | counts |
| 4 | tagged | untagged | any | any | not failed | withdrawn: tag-removed |
| 5 | tagged | gone | any | no | not failed | withdrawn: test-removed |
| 6 | tagged | gone | any | yes | not failed | not evaluated: source-unreadable |
| 7 | untagged | tagged or untagged | any | any | not failed | counts |
| 8 | untagged | gone | any | no | not failed | withdrawn: test-removed |
| 9 | untagged | gone | any | yes | not failed | not evaluated: source-unreadable |
| 10 | absent-criterion-tagged | tagged | any | any | not failed | counts |
| 11 | absent-criterion-tagged | untagged or gone | yes | any | not failed | counts |
| 12 | absent-criterion-tagged | untagged or gone | no | no | not failed | not evaluated: criterion-untagged |
| 13 | absent-criterion-tagged | untagged or gone | no | yes | not failed | not evaluated: source-unreadable |
| 14 | absent | any | any | any | not failed | counts |
| 15 | lost or lost-tagged | any | any | any | not failed | not evaluated: absent-when-recorded |
| 16 | nothing | tagged | any | any | not failed | counts |
| 17 | nothing | untagged | any | any | not failed | not evaluated: origin-not-recorded |
| 18 | nothing | gone | any | no | not failed | not evaluated: origin-not-recorded |
| 19 | nothing | gone | any | yes | not failed | not evaluated: source-unreadable |

An unread file is a source file that Quire could not read or parse. It matters in two
cases: it can hold a tag for the criterion, or the stored test was last found in it.

It can hold a tag for a criterion only when its raw bytes contain the criterion's id
or the id of a test case that the criterion's row names. A trace tag binds the exact id
that it writes out, and a range in a tag binds nothing, so a file without the id holds
no such tag, and for every other criterion only the second case is left. The id
`FR-001-AC-1` is not contained in `FR-001-AC-12`. A file whose bytes cannot be had, or
that has a NUL byte (UTF-16, for example), can hold every tag and matters for every
criterion.

A stored test with the origin `tagged` or `untagged` that is not found, and one of
whose files is unread now, may still be there. So it is not evaluated, whether or not
the file holds the id. When the file can be read again, or is deleted, the table
decides as usual. The other origins have no stored files, and neither has a store of an
earlier version until the suite is recorded while the file can be read.

The **file of a test** is the one that its result names, and without a path in the
result its stored files. While it is unread, a test of the same name in another file
(a namesake) does not take its place: the test reads as "gone" in every row, also when
the namesake carries the tag. Only when another file of the same test still holds it,
which needs a store with several files for it, does that file decide. This holds for a
recording too: a first result that names an unread file is stored as "no such test",
whatever a namesake says.

"Tagged", "untagged" and "gone" say whether the test is in the source and carries
the criterion's tag. A test carries a criterion through the criterion's own id, or
through the id of a test case that the criterion's row names. The second route uses
the same mapping that binds a run entry (FR-030-AC-15), and Quoin lists its tests per
criterion as `test_case_binders`. "Not failed" is a pass, a skip or no entry for the test;
"failed" is `fail` or `error`. "Stays" means that the binding keeps the test, so
its failure stays a `stale-evidence` finding until the suite is recorded again. If
the same case without the failure would not count, the list names the test with
that reason and marks it as failed. A suite without a run record keeps its tests,
and the audit reports the missing run. A binding that names no test, such as a
clean scan bound through `--discharges`, always counts. One test that counts is
enough for its criterion.

A monitoring session ([FR-280](./FR-280-run-and-record-a-monitoring-session.md))
is no test. The session itself is the evidence, no source test backs it, and its
binding has no origin. Every binding to a suite whose newest run is a session
SHALL count here, whatever the source says and whatever the table gives. So SHALL
one that a session made, when an ordinary run took the place of the sessions
(FR-280-AC-29). A reader SHALL judge the state of the sessions after this rule, on
the bindings that it counts, and that state decides what the sessions are worth.

A test can also be **marked as skipped** in the source: Rust `#[ignore]`, `.skip` and
its aliases in JavaScript and TypeScript, an unconditional skip decorator in Python,
`IGNORE_TEST` of CppUTest and a `DISABLED_` name of GoogleTest in C and C++.
Quire reports this mark for each test (`ignored`). A recording stores, for each test
that it binds, whether the source marked it then, in the optional member
`skipMarked` of the binding. After the table says that a test counts, and unless one
of the exceptions above applies (no run record, a session, a binding without a test),
the mark decides once more:

| Marked now | Marked when its pass was recorded | Result |
|---|---|---|
| no | any | counts |
| yes | yes | counts: the run executed it in spite of the mark, for example with `--ignored` |
| yes | no | withdrawn: test-skipped |
| yes | the store holds no origin for the test | not evaluated: skip-not-recorded |

The mark is read from the file of the test. Without a path in the result and without
stored files, it is read from the files whose test of that name carries the
criterion, and otherwise from every file that holds a test of that name. A test
counts as marked only when it is marked in each of these files. A failure stays, as
for every other reason. Until the suite is recorded again, removing the mark makes the
earlier result count again. A new recording decides as in the table below: a test that
does not count leaves the binding unless the run reports a pass or a failure of it.
Recording a stored run again changes no mark.

The origin that a recording stores:

| Found in the source at this recording | Stored before | Stored now |
|---|---|---|
| the test carries the criterion | any | tagged |
| the test does not carry it | tagged or lost-tagged | tagged |
| the test does not carry it | anything else | untagged |
| no such test | tagged or lost-tagged | lost-tagged |
| no such test | untagged or lost | lost |
| no such test | anything else | absent-criterion-tagged if another test carries the criterion, else absent |
| no such test, and an unread file matters | any | as before |

"Stored before" looks at every suite that the store binds to the same criterion for
that test, not only at the suite being recorded: old results recorded under another
suite id do not bring back what the source withdrew. When the suites differ, the
order is `lost-tagged`, `tagged`, `lost`, `untagged`, and then the suite's own
origin. The origin of another suite does not apply when it belongs to another test
of the same name. That is so only when the source still holds both tests, in
different files:

- The file of the test being recorded is the one that its result names. It is not known
  when one of its own results names no file.
- The file of the stored test is the one that its own results in the newest run of its
  suite name, by "Which result belongs to a bound test". When that run has no result of
  it, it is the stored file that still holds it. If neither names one, it is a file
  whose test of that name carries the criterion.

An unread file counts as still holding the test here. When a file is not known, or no
longer holds the test, the two count as one test.
Recording a stored run again looks at the suite's own origin only.

The files are stored in `files` beside `origins`, for each test, as paths relative to
the project root. A recording that finds the test stores the files that its own results
name and that hold the test. For a result that names no file, and when no named file
holds the test, it also stores every file in which a test of that name carries the
criterion, or every file that holds the name when none does: a namesake without the tag
is not stored beside the tagged test, because its failures would be blamed on it. A
recording that does not find it keeps the files if the origin stays `tagged` or
`untagged`, and stores none otherwise. "Stored before" is then the files of every suite
whose origin applies. Recording a stored run again changes no files.

A run that is the suite's newest, and that the store did not hold before, decides
again for every test stored for that suite, from the source at that recording:

| The stored test | After the recording |
|---|---|
| counts | stays, also when the run does not report it, so a partial run removes no evidence |
| does not count, and the run reports it as failed or errored | stays, so the failure stays visible |
| does not count, and the run connects a pass of it to the criterion | stays, with the origin of the table above |
| does not count, in every other case | leaves the binding |

If an unread file can hold a tag for the criterion, no test of it leaves, and a test
that was last found in an unread file does not leave either. Recording a stored run
again removes nothing. A criterion whose last test leaves has no evidence,
which is not better than evidence that is not evaluated: the audit reports it as
`undischarged` and `--strict` fails.

What this cannot tell:

- **Results must be recorded on the source that they ran on.** For a store without
  origins, for a test already removed from the store, and for a test whose name was
  never in the source, an old results file recorded as a new run looks like a new run.
- **A test that has left the store is forgotten.** A later recording of its old
  results is judged like a first recording, so it can count, whether or not another
  test carries the criterion.
- **Results without a path name a test by its name only.** When a test is deleted and
  another file holds a test of the same name, the deleted test is withdrawn when the
  store holds its file. Without stored files it reads as that other test.
- **A test whose reported name never matches the source** (a generated name) stays
  counted while its criterion is tagged on any test.
- **A test in an unread file without the id** that was never found before reads as a
  name that is not in the source. When the file becomes readable or is deleted, the
  stored result still counts.
- **A test that moved into another file, which is unread and does not hold the id,**
  reads as gone, because its stored file is not the unread one.
- **A skip that only the run decides** is not in the source as a mark: pytest
  `skipif` and `xfail`, Rust `#[cfg_attr(<condition>, ignore)]`, a skip called inside
  the test. Such a test counts until its suite is recorded again.
- **Quire reports no Python syntax error.** The tests of such a file look removed.
- **A failure that names no criterion and was never bound** is joined to one only
  by the source tag, so it leaves the criterion with the tag.
- **A test that carries only the id of a test case is joined by that id alone.** A result
  without a trace id does not bind such a test by its name: the criterion stays without
  evidence, and the recording says so and asks for the criterion's own tag.
- **`gc` reads no source, so it may keep two spellings of one file of a test.** It can
  only when the runs that it deletes name more than two paths for the test, and no two
  of them are different relative paths or have different file names: each pair then has
  an absolute path or is one relative path twice. When the two that it keeps are one file
  of the repository, it has forgotten another, and a later pass without a path then ends
  a failure without a path where all the runs would not.

Every reader of the stored bindings that states whether evidence counts uses this rule,
and the one of "Which result belongs to a bound test" below: `quoin matrix`, `quoin
evidence audit`, `quoin advise`, `quoin formal-rules coverage`, the analysis qualification behind them, and `quoin evidence
export-test-result` ([FR-185](./FR-185-in-toto-test-result-export.md)). These may
read the bindings directly:

- `quoin evidence record`, for runs and scans, reads them to write them.
- `quoin graph fan-out` and `quoin graph change-impact`
  ([FR-062](./FR-062-read-only-evidence-graph-analysis.md)) list the stored links,
  state no health of their own and run no Quire. An additional suite in an impact
  list is harmless.
- The `evidence.audit_inputs` operation serves the stored state to the commands
  above, which apply the rule.

### Which result belongs to a bound test

A test is its name and its file. Two tests can have one name, in two files or twice in
one file, and a run then holds several results of that name, in any order. The store
SHALL decide once, for every reader of the counted bindings, which of them are results
of the bound test. The order of the results SHALL NOT change the answer. A result of a
test in another file SHALL NOT stand in for the bound test, and SHALL NOT be blamed on
it.

One rule decides for every reader: a pass or a skip counts for the bound test only when
what the result says rules out every other test. It is applied to each result by itself.
A result that is left open SHALL NOT support the test in any reader because another
result of the test is clear: not in its outcome, not in a combination of configuration
values, and not in a count.

A result **states** the criterion when it names it by a trace id, or names a test case
of its row. The files of the bound test are those of the first line that names one:

1. the files that a result names, when the file holds a test of the name that carries
   the criterion or the result states it;
2. the stored files that a result names, when no stored file holds a test of the name
   that carries the criterion. If a test of the name in another file carries it, a
   stored file that no longer holds the name comes before one that does, because the
   test moved;
3. the files that a result names and that hold no test of the name, or are unread. A
   path that names a file of the repository which was read is not one of them while
   another file holds the name and the store holds files for the test: that file is
   another test's, for example one of a kind that Quire does not list;
4. the stored files that still hold the test: the run has no result of it;
5. every file that a result names, unless the store holds files for the test or a result
   states the criterion. The results are another test's then.

When a result that is the bound test's, and not ambiguous, names no file, the name alone
decides where the test is now, whatever file another result names.

The bound test is **gone** when the store holds files for it, all of them were read and
none holds the test any more, no test of the name carries the criterion, a file still
holds the name, and one of these holds: no result states the criterion or names a stored file, or every file that
holds the name now is named by a result that does not state the criterion, so the test
did not move there. While no file holds the name there is no other test of it, so no
result is taken from the bound test: its failure stays when the file that it named is
deleted (FR-032-AC-34). This is so whether or not the test once carried the tag. The source
withdraws a test that is gone, and a result of a namesake, with or without a path, is
not blamed on it.

A path in a result is relative to the repository. One that matches a file as written
means that file; otherwise `\` counts as `/`, and `.` and `..` are resolved first. A path
with `..` that still matches no file that holds the name is no former file of the test. An absolute path below the repository
root counts as the path below it. Any other absolute path, from another checkout or a CI
machine, counts as the one file that holds a test of the name and whose full repository
path it ends with, at a folder boundary; it is **unclear** when several
fit, or when it ends with the longer path of another file of the repository. `quoin evidence record` stores the file so found. A path that starts with `**/` is unclear too: the recording writes it for a case of a
JUnit report that does not tell the folder of the file
([FR-033](./FR-033-evidence-format-adapters.md)). A result with an unclear path is
judged as one without a path that several tests can have given.

A relative path in a JUnit report counts from the root directory of the run, which the
files of the report tell or leave unclear (FR-033). The other formats have no such rule.
Quoin takes their relative paths as ones from the repository root, so these paths SHALL
be absolute or relative to the repository root.

A result with a path that is none of these files is another test's, with one exception:
a **failure** counts against the bound test in every file that is stored with it and in
every file that holds a test of the name with the criterion's tag today, whatever other
tests of the name the file holds. A result without a path can be the bound test's.

A result that is or can be the bound test's is **ambiguous** when it does not state the
criterion and one of these holds:

- it has no path, and the source holds several tests of the name, unless all of them
  are in one file and carry the criterion;
- it has no path, the source holds the name, and an unread file may hold another test of
  it: the bytes of the file contain the name, or cannot be had;
- its file holds several tests of the name, and not each of them carries the criterion;
- its file comes from line 2, 3 or 5 and is not the only one that fits, or it can be
  the old file of more than one test, in two files or twice in one file. For line 2
  every stored file that still holds a test of the name fits, because the bound test can
  be the one in each of them. A file in which no test of the name was read, an unread file included, can be the old file of
  each test of the name that the source holds now, also when the file of that test has a
  result of its own beside it.
  When the test of line 2 or 3 moved, the one that carries the criterion now is the one
  that moved; for line 3 this holds while at most one file that holds the name has no
  result, and that file does not hold several tests of the name of which not each
  carries the criterion;
- its file comes from line 3, and the store holds files for the test, or the file is one
  of the repository that was read while another file holds the name. A name that no file
  holds, such as a generated one, stays with the file that its result names;
- its file is one of the test only because another result with this path states the
  criterion: the source holds no test of the name there, and the store does not have the
  file for the test;
- its path is unclear;
- the recording of the run stored that its results with this path, or without one, were
  ambiguous;
- the source holds no test of the name, and another result states the criterion, or the
  run both passed and skipped it, unless each of these results names a configuration of
  its own.

The first line that fits says what the bound test then is:

| The results that are or can be the bound test's | The bound test |
|---|---|
| one failed that is not ambiguous | failed: `stale-evidence` |
| an ambiguous one failed | failed: `stale-evidence`, and listed with the reason `several-tests` |
| one passed that is not ambiguous | counts |
| none passed | skipped or absent: `vacuous-evidence` |
| an ambiguous one passed | not evaluated: `several-tests`, with the files that hold or may hold the name |

The table of cases above comes first: a test that it withdraws or leaves undecided
keeps that reason. In that table, a result of another test of the name is no result of
the bound test. What was not read is never taken for absent:

- A result that names an unread file, while another stored file still holds the test,
  leaves the test not evaluated and names the unread file.
- A result that names a readable file without the test, while a stored file of the test
  is unread, leaves the test not evaluated, also when another file holds the name, stored
  or not. While a stored file is unread and no result names a file that holds the test,
  the stored files that can be read and hold it say whether it carries the criterion, and
  a test of the name in any other file does not.

A run of another suite that names no file carries the criterion for none of several
tagged tests of the name. A recording keeps a test with the reason
`several-tests` in the store, and stores as the files of a test only those of its own
results, with each file in which it failed. A later run whose results name their files
decides it. A pass that no recording bound is listed when it is ambiguous, also beside a
failure or a clear pass of the same name.

A run stays ambiguous when the source changes: that the second test of the name is
deleted later does not say which of them had passed. So the recording also stores, in
the member `files` of the test, `?` and the path of each of its passing or skipped
results that were ambiguous, or `?` alone for one without a path, also when the source
holds no test of the name. The next recording of
the suite writes this anew. A recording of an older run writes it for the newest run of
the suite, which decides, and for a test that only the older run binds it writes `?` for
each pass or skip of the newest run that does not state the criterion: that run did not
bind the test.

Recording the same results again at the same timestamp changes nothing, also when the
source has changed since then. The stored run keeps the paths that were found when it
was recorded, and the given results are compared with it by what they say: a given path
is the same file when it is the stored path, ends with it at a folder boundary, or means
it now. Such a recording also binds no new test for a result without a path that does not
state the criterion: which tests of the name the source held at the first recording is
not known any more. After an interrupted recording, such a result needs a new timestamp.

### A tool reports the id it knows

A unit test carries the criterion's own id, because the tag is written in the
test. An **agent-eval report — and any tool keyed on the Test Matrix — carries
the test case id**: `TC-EV-057`, not `FR-038-AC-8`.

Both are stated by the same criteria row (`Eval (TC-EV-057)`), and quire-rs
FR-053-AC-11 carries that join on the obligation. The store resolves it rather
than re-parsing the criteria table, which is the duplication FR-050 exists to
prevent.

Before this, `quoin evidence record --adapter agent-eval` reported `bound: 0`
and `unmatched trace ids … TC-EV-057` while the join sat in the FR's own table
(agent-ix/quoin#144). 71 matrix rows across `spec/evals.md`, FR-028 and FR-038
were unbacked for want of it.

**A direct obligation id wins.** If a criterion's cell named a sibling
criterion's id, binding through the indirect route would report a discharge
nobody stated directly, so the indirect route is not registered for an id that
is itself an obligation.

**A test case discharging several criteria binds all of them.** The row says
each is verified by that test case; binding only the first would leave the rest
undischarged with the evidence sitting right there.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-030-AC-1 | The store root is `spec/evidence/`, and a run path is `runs/<SUITE-N>/<timestamp>.json`, the timestamp reduced to ASCII letters, digits and `-`. No run record carries a commit; the object ids of the files that a run covered are in its `source` (FR-296). An analysis companion is at `analysis-reports/<SUITE-N>/<timestamp>.json` under the same key: an allowlisted differential-report projection, the canonical authorization-policy result or the canonical monitoring-session result. No companion adds a commit, derived content digest, CI association, signer principal or result/report field to `RunRecord`. The only digest is `config.session_digest` in the entry of a monitoring session, which FR-280 defines; `config` is an existing member and the record has no new field for it. | Test |
| FR-030-AC-2 | Writes are canonical and byte-identical across repeated serialization of the same record. | Test |
| FR-030-AC-3 | Two suites at one timestamp produce separate records. A re-run at the same timestamp is idempotent when the record is identical and refused, with the stored record unchanged, when it differs (see FR-030-AC-22). For an analysis companion/run pair, identical replay is idempotent and any changed companion or run at the occupied key is refused with both files unchanged. | Test |
| FR-030-AC-4 | A passing symbol binds its obligation; a failing or skipped symbol binds nothing while its run is still recorded. | Test |
| FR-030-AC-5 | Withdrawn (CR note, 2026-10-29): required a reworded statement to make a binding suspect by comparing a hash stamped at binding. The store keeps no statement hash, so nothing remains to compare. | Withdrawn |
| FR-030-AC-6 | Withdrawn (CR note, 2026-10-29): required `evidence affirm` to move the stamped hash forward and record who affirmed. With no stamped hash there is nothing to re-affirm, and the verb is removed. | Withdrawn |
| FR-030-AC-7 | A trace id that the specification does not declare is reported as unmatched rather than silently dropped. | Test |
| FR-030-AC-8 | `gc` deletes only runs and scans that are not the latest for their suite and that neither a standing failure (FR-030-AC-53, FR-030-AC-54), nor what the matrix says (FR-030-AC-56), nor another record of the store (FR-030-AC-51, FR-030-AC-55) needs, and `--dry-run` deletes nothing. The command declares no `--module` — gc never invokes quire and never loads a catalog — and its help says why. | Test |
| FR-030-AC-9 | An absent store reads as an empty binding graph, an empty run list and an empty collection. | Test |
| FR-030-AC-10 | No obligation statement, document or method appears anywhere in the written store — only the id (CON-2). | Test |
| FR-030-AC-11 | A binding is keyed on `(obligation, suite)`: a second suite discharging the same obligation **appends** a binding rather than replacing the first, and re-discharging the same suite merges into its own binding. `bindings.json` contains both suite bindings for the obligation. | Test |
| FR-030-AC-12 | The **latest** run of a suite is the newest by parsed UTC instant, never by filename or bytewise timestamp order. When two timestamps denote the same instant, the record path breaks the tie deterministically. `gc` retains the latest run, and the auditor reads it. A shared timestamp key is immutable under AC-22. | Test |
| FR-030-AC-13 | A store file that exists and is not readable JSON raises a diagnostic naming the file and cause, never a bare `SyntaxError`. An unreadable run file is reported and omitted from list output; when any listed run is unreadable or missing, the store's `latest` operation returns no run for that suite rather than an older one. The binding graph is not skipped, because reading an empty graph would report every obligation as undischarged. | Test |
| FR-030-AC-14 | Store ordering is locale-independent: written bytes are fixed by test, so a runtime's collation data cannot change the diff of a checked-in file. | Test |
| FR-030-AC-15 | A run's trace id binds through an obligation's declared test cases as well as its own id, so a tool keyed on the Test Matrix discharges the criteria that name it. A direct obligation id wins over the indirect route, and an id no obligation states by either route binds nothing and is reported as unmatched or, when the specification declares it, as declared (FR-030-AC-75). | Test |
| FR-030-AC-16 | A completed source-level mock inspection is recorded at `mock-inspections/<SUITE-N>/<timestamp>.json`, including an empty result. Readers select the newest record of each suite: a record with no stand-in answers only for the tests it names as inspected (FR-032-AC-35); no record, or a record that names none, means the check was not evaluated. Withdrawn: selection by exact full commit. | Test |
| FR-030-AC-17 | `evidence record` refuses a bare or mutable `--tool` identity and accepts an exact semantic version. Withdrawn: acceptance of a full source revision (a git commit id); tool identity is the exact semantic version, with no sha. First-party Vitest and mock-inspection records include the version they actually ran. | Test |
| FR-030-AC-18 | A run entry with no `path`, whose qualified name matches tests in more than one file, tagged or not, is reported ambiguous with those files and joined to none of them, while its trace ids still bind. An entry with a `path` joins only the symbol at that path. | Test |
| FR-030-AC-19 | Recording a differential report validates the source report before retaining only its allowlisted projection beside the matching run key; query bytes, model, solver/proof output and undeclared fields are absent, and the report's `selection` member, when present, is preserved unchanged as the projection's `selection`. A one-sided write, changed replay, wrong projection (including a `selection` that differs from the validated source report, or a `selection` retained for a report that had none) or invalid source report never yields a qualified pair, and `gc` removes both members together. | Test |
| FR-030-AC-20 | Recording is serialised on the store's writer lock, held from the run write to the graph write. Two independent recorders that read `bindings.json` before either wrote both stay bound after the store is reopened. | Test |
| FR-030-AC-21 | A recording interrupted after the run record is published and before the graph is written (or, for a differential report, before its projection is) leaves a complete run and no binding. Repeating the same request binds what was missing, except a result without a path that does not state the criterion, completes a missing projection, leaves exactly one run record for the key, and a further replay changes nothing. | Test |
| FR-030-AC-22 | A run, scan or mock-inspection record is append-only at its `(suite, timestamp)` key: an identical replay is a no-op, and a different record at an occupied key is refused with `RecordIntegrity` and the stored bytes unchanged, so a recorded failure cannot be replaced by a pass. | Test |
| FR-030-AC-23 | Before `gc` deletes a superseded record it publishes `retired/<first retired path>.json` naming each record's path, suite, timestamp, tool and outcome (or finding) counts; a name already holding a different log gets a numeric suffix rather than blocking `gc`. `--dry-run` writes nothing. A record that cannot be read is kept and named in the result as skipped, and a suite with one has nothing collected from that family, since the unreadable file may be the newest. | Test |
| FR-030-AC-24 | Writing or removing a store file refuses any path that leaves the store root. | Test |
| FR-030-AC-25 | On Unix, taking the writer lock creates no file in the store or the repository: the store directory holds exactly what it held before. | Test |
| FR-030-AC-26 | Each run, scan, mock-inspection and differential-report intake is validated in full before any file is published: required fields are present with their declared types, optional fields have their declared types when present, unknown fields and malformed collection members are refused, and a healthy complete value writes and reads back unchanged. Every refusal leaves all bytes unchanged. | Test |
| FR-030-AC-27 | Empty or malformed suite, symbol, obligation, trace, rule and evaluated-symbol identifiers are refused before publication according to their owning registry or upstream identity contract. Refusal tests cover each identity class used by the record being written; a healthy identifier control is accepted. | Test |
| FR-030-AC-28 | Run, scan, mock-inspection and differential-report record timestamps use canonical UTC `YYYY-MM-DDTHH:MM:SS[.mmm]Z` (year 0001–9999, valid Gregorian date/time, seconds 00–59, uppercase `T`/`Z`, and either no fraction or exactly three ASCII digits). Offsets and non-canonical or invalid values are refused before path creation. Accepted timestamps are ordered by parsed instant; equal instants use the record path as a stable tie-break. | Test |
| FR-030-AC-29 | Unreadable or invalid-UTF-8 store records and adapter source files are refused without replacement decoding or publication. A listed record that disappears or cannot be decoded is reported; the store's `latest` operation returns no record for that suite and `gc` retains that family rather than selecting or collecting around an older record. Stored records with non-canonical or invalid timestamps are treated the same way. | Test |
| FR-030-AC-30 | A zero-entry run cannot positively qualify any candidate; the empty report-backed disagreement form remains readable as a disagreement and never becomes a passing candidate. | Test |
| FR-030-AC-31 | Within a suite and record family, only one accepted timestamp spelling may represent an instant. A new record whose parsed instant equals an existing record's instant but whose timestamp spelling differs is refused before publication, with all existing bytes unchanged. | Test |
| FR-030-AC-32 | `quoin evidence record` exits 1 when the outcome lists any unmatched trace id, including one carried only by a failing, errored or skipped entry. It writes one stderr line `warning: unmatched trace ids: <id>[, <id>...]` in byte order, through the CLI's existing `warning` mechanism. The run record and the bindings of the matched ids are published before the exit. With `--json`, stdout carries the `unmatched` list; plain-text output does not, so the stderr line is the report there. | Test |
| FR-030-AC-33 | For the `entries`, `junit`, `agent-eval` and `contract-conformance` adapters, `quoin evidence record` exits 1 when the run has at least one entry, no entry carries a trace id and no entry's test carries the tag of a criterion in the source (a pass binds by that tag, also when the criterion is bound already), and writes the stderr line `warning: no entry carries a trace id: <n> entries recorded, none can bind`. The run record is published before the exit. AC-32 and AC-33 never both apply to one recording: an unmatched id is carried by an entry, and AC-33 requires that no entry carries one. So at most one of their two lines is written, and the exit is 1 either way. Another condition, such as FR-277-AC-10, can add its own line. | Test |
| FR-030-AC-34 | `quoin evidence record` exits 0 for a run whose entries carry trace ids that obligations state and whose entries all failed, errored or skipped: the outcome has no bound obligation and no unmatched id. One case is excepted: the `fsl-monitor` adapter skipped a clause because the log holds no access, which exits 1 (FR-277-AC-10). A run of zero entries (normalized `{"entries":[]}`) also exits 0 and writes no AC-33 line; FR-030-AC-30 separately keeps it from qualifying any candidate. | Test |
| FR-030-AC-35 | `quoin evidence record` with `--adapter cargo-mutants`, `stryker` or `mutmut`, and `--adapter sbom` without `--discharges`, record entries that carry no trace id and exit 0 when no id is unmatched, and AC-33 does not apply to them. | Test |
| FR-030-AC-36 | `quoin evidence record-customer-artifact` with a document of exactly `artifactId`, `title`, `location`, `suppliedBy` and `suppliedAt` writes `customer-artifacts/<artifact-id>.json` (file name lowercased, `artifactId` as submitted), canonical, holding those members and `schemaVersion` only, and the store reads it back unchanged. | Test |
| FR-030-AC-37 | A customer artifact document with a missing, unknown, blank or non-string member, an over-long `title`, `suppliedBy` or `location`, an `artifactId` outside 1 to 64 ASCII letters, digits and `-` (`invalid-identifier`), or a `suppliedAt` that is not canonical UTC is refused before any file is written. | Test |
| FR-030-AC-38 | Two artifact ids that differ only in letter case file under one lowercase name and the second is refused as `case-collision`; an identical replay is a no-op, and a different document at an occupied id is refused with `RecordIntegrity` and the stored bytes unchanged. | Test |
| FR-030-AC-39 | The stored customer artifact holds no digest, hash, size or content of the artifact, and recording one never reads, opens or fetches the `location`: with a `location` naming an unreadable path and an unreachable URL the record is accepted and the stored bytes equal the submitted members plus `schemaVersion`. | Test |
| FR-030-AC-40 | `quoin evidence gc` leaves every customer artifact in place, `--dry-run` or not, and its retirement log names none. | Test |
| FR-030-AC-41 | A stored customer artifact file that is not valid JSON, holds an `artifactId` that, lowercased, differs from its file name (a mixed-case `artifactId` in a lowercase file name is valid), or breaks AC-37 is an error naming the file, and is never read as an absent record. | Test |
| FR-030-AC-42 | A retained `SUITE-004` record preserves each real tool's version and result-affecting inputs on its corresponding entry; an OSV-Scanner entry carries the exact `osv_mirror_date`. An unavailable required tool is recorded with `outcome: error` and `config.execution_state: not-executed`, never `pass`. | Test |
| FR-030-AC-43 | Before a normal suite runs, `quoin evidence suite-context` captures the suite identity, the installed Quoin version, environment, observation time, embedded anomaly set with its producer version, and expected tests from the supplied nextest lists. It uses the identities under which the tests will be recorded and refuses empty or duplicate inventories. | Test |
| FR-030-AC-44 | `quoin evidence retain-suite` reads the validated store run, its matrix, and the saved suite context to produce retained validation-report input with exact test outcomes, coverage, and producer details. It preserves the identity of every expected test, including tests whose outcomes are absent, and carries the context's anomaly set with the producer version. | Test |
| FR-030-AC-45 | A Cedar-analysis write interrupted after one member of the run/companion pair is published is completed by replaying the identical request; the replay leaves both matching files and their trace bindings, exactly one run record, and a further replay changes nothing. A replay with mismatched question `traces`/entry `traceIds` or Cedar tool/result version is refused without changing either member. | Test |
| FR-030-AC-46 | Matrix and audit reads count a stored test by the table in "Which recorded tests still count", for every combination of its columns. When a suite is recorded with a run that is the suite's newest and was not stored before, the store removes from that suite's bindings only the tests that do not count, except one that failed in the new run and one that the new run connects to the criterion with a pass. Tests that count and the bindings of other suites stay, also when the new run holds only a part of the suite. No test leaves a criterion for which an unread file can hold a tag, and no test with the origin `tagged` or `untagged` leaves whose own file is unread. While the file of a test is unread, a test of the same name in another file does not take its place, whether or not it carries the tag. The binding of a monitoring session always counts and is never removed for lack of a source test: the session itself is the evidence, and a criterion checked by a monitor often has no test (FR-030-AC-52). Recording an ordinary run after the sessions of the suite were removed does not remove it either (FR-280-AC-29). | Test |
| FR-030-AC-47 | `bindings.json` holds an optional `origins` member per binding, with one entry per test whose origin is known: `tagged`, `untagged`, `absent-criterion-tagged`, `absent`, `lost` or `lost-tagged`. Each recording path that binds a test, a policy analysis included, stores it by the table of stored origins, so two tests of one binding can have different origins. The origin stored before is looked up for the same criterion and test in every suite, so a test that one suite's binding shows as once tagged does not count under another suite id after its tag or the test is gone, while a second test of that name in another file is judged by itself. The optional member `files` holds, for each test that was found, the source files in which the last recording found it, relative to the project root, so a store works in another checkout. The schema version stays 1, and a binding without one of these members reads as before. | Test |
| FR-030-AC-48 | Recording a stored run again keeps every stored origin and all stored files, stores an origin for a test that has none only when the test carries the tag now, and removes nothing. | Test |
| FR-030-AC-49 | While a source file that Quire could not read holds the id of the criterion or of a test case in its row, `quoin evidence record` stores no new origin for a test that it did not find. A test with the origin `tagged` or `untagged` that is not found while one of its stored files is unread is not evaluated, whether or not the file holds the id, and a recording in that state keeps its origin and its files. Without such a file, every test is decided as if every file had been read. A file whose bytes cannot be had or hold a NUL byte counts as holding every id. `quoin matrix`, `quoin evidence audit` and `quoin evidence record` give the unread files in a `source-unreadable` diagnostic: at most ten names, then the number left. | Test |
| FR-030-AC-50 | A test tagged with the id of a test case that a criterion's row names carries that criterion for FR-030-AC-46 and FR-030-AC-47: removing the tag, or moving it to another test, withdraws the evidence, and a store without origins counts it while the tag is in place. `quire.coverage` and `quire.design_matrix` list such tests per criterion in `test_case_binders`, an empty list when there is none, and change neither `binders` nor `status`. | Test |
| FR-030-AC-51 | `gc` keeps the run and the document of every monitoring session, whatever its outcome and age. The retirement log names none of them, and `--dry-run` lists none. | Test |
| FR-030-AC-52 | For a criterion that no source test names, a monitoring session that supports it (FR-280) binds it, and recording a further session of any outcome in that suite, with the current coverage matrix, leaves the binding in place. The binding has the symbol of the last session that supported it and no other. Matrix and audit reads count it, whatever the source says of its tests. | Test |
| FR-030-AC-53 | `gc` changes nothing in the standing failures that `quoin evidence audit` lists (FR-032-AC-25, FR-032-AC-28), for every combination of failing, passing and absent results of two tests, one of them with and without a path, over three runs and a newest run of neither test. For each symbol, path and set of trace ids with a standing failure, and for each criterion whose tag the failed test carried, it keeps the latest failing run, also when the failure carries no trace id, and with it the companion document. For each test with a failure in a kept run it also keeps the latest run of each file that the results of the test name, also when that is one file: a failure without a path that stands at `gc` still stands after a later pass in a second file, as without `gc`. A skipped result is no failure and ends none. A failing entry that carries a mutation score and no trace id keeps no run. | Test |
| FR-030-AC-54 | A failure that a later run of its suite passed keeps no run by itself, and does not stand again after `gc`: while a retained run still holds it, `gc` also keeps the run of the latest pass that ends it. When a later run names a second file for the name, such an ended failure is listed again if its run was kept for another reason, as without `gc`, also when only a run that `gc` could delete named the first file; it is not listed if its run was deleted. A run recorded after `gc` is judged on the runs that are left: a pass that `gc` deleted ends no failure recorded later. A second `gc` deletes nothing. | Test |
| FR-030-AC-55 | `gc` keeps a superseded run or scan while any other JSON record of the store, or `inspections.md`, holds its path or that of its companion document, with or without `.json` and whatever stands before the path in that text. An Inspection attestation, a release provenance file, a discharge fact and an experiment record are examples. Once nothing names it, the next `gc` deletes it. A retirement log keeps nothing. When one of those records, or `bindings.json`, cannot be read, `gc` reports it as skipped and deletes no run and no scan. A signed attestation that qualifies its criterion before `gc` qualifies it after `gc`. | Test |
| FR-030-AC-56 | `quoin evidence audit`, `quoin matrix` and `quoin advise` print the same before and after `gc`, in text and as JSON. For the matrix `gc` keeps the latest run in which a test passed for a criterion that the same test does not pass in the newest run, the latest run that names a criterion which the newest run does not name, the newest run that holds a test of a binding, every run that shares its instant with another run of the suite, and every run whose companion document cannot be read or does not match it. The last kind is reported as skipped. | Test |
| FR-030-AC-57 | Matrix and audit reads decide which results of a run belong to a bound test by "Which result belongs to a bound test", and every order of the results gives the same answer. A result of a test of the same name in another file neither supports the bound test nor is blamed on it. Where the results do not say which test ran, the test is not evaluated with the reason `several-tests` and the files that hold the name, or stays as failed when one of them failed. A passing result that is ambiguous for a criterion and that no recording bound is listed in the same way, by the audit too. A store in which no test shares its name reads as before. A recording that holds only the namesake, or that leaves the bound test undecided, removes no evidence of the bound test. With a skip that states the criterion and an unstated pass, both with the same relative path of two crates, the pass counts for no test. A pass, or a pass and a skip, that were ambiguous when they were recorded stay so after the other test of the name is deleted, until the suite is recorded again, also when an older run of the suite was recorded in between. A pass that does not state the criterion, of a file that no longer holds the test while the source holds two untagged tests of the name, in two other files or twice in one, is not evaluated, also when the named file is unread. | Test |
| FR-030-AC-58 | A stored test whose result names an unread file, while another stored file holds the test, is not evaluated and names the unread file. A stored test whose result names a readable file without the test, while its stored file is unread, is not evaluated, also when a tagged test of the name is in another file, stored or not. When the readable stored files hold it only without the tag that it once carried, it is withdrawn as `tag-removed`. | Test |
| FR-030-AC-59 | A result whose absolute path lies below the repository root, or ends at a folder boundary with the full repository path of exactly one file that holds a test of the name, is a result of that file, and a recording stores the repository path. With two such files, or with a relative path from a subfolder, the result is ambiguous when several tests have the name. A file of the repository with a longer path that the result also ends with makes it ambiguous. | Test |
| FR-030-AC-60 | A passing result without a trace id, whose test carries only the id of a test case in the criterion's row, binds nothing. `quoin evidence record` names the test and says that it needs the criterion's tag. | Test |
| FR-030-AC-61 | A failure of a test of the name in a file stored with the binding, or in a file that holds the tagged test today, gives `stale-evidence` although another test of the criterion passes: after the test moved with its tag, after its tag was removed, and beside an untagged test of the name in the same file. | Test |
| FR-030-AC-62 | A result without a path is ambiguous while an unread file contains the name of its test, or cannot be read at all, although only one test of the name was found. An unread file without the name changes nothing. | Test |
| FR-030-AC-63 | A pass of the bound test's own file counts beside an ambiguous pass or skip, and does not hide an ambiguous failure. A result without a path that states the criterion by a trace id belongs to it. For a name that the source does not hold, only results without a trace id of the criterion are ambiguous when some passed and some were skipped. A binding stored without files takes the result of the file that holds the tagged test today. | Test |
| FR-030-AC-64 | When no stored file of a test holds it any more, whether it carried the tag or was bound by a trace id, and only an untagged test of the name in another file has a result, with or without a path, the bound test is withdrawn as `test-removed`, also when the run holds its own older result beside that of the namesake: it is not healthy, and a failure of the other test is not blamed on it. The next recording of the suite removes it. When the recorded run still holds its old result, the recording stores that the test was gone, and the criterion is not healthy either. | Test |
| FR-030-AC-65 | `./tests/b.rs`, `tests\b.rs` and `tests/x/../b.rs` name `tests/b.rs`. No spelling of the path of a namesake makes its result one of the tagged test; a path with `..` that matches no file is ambiguous when several tests have the name. | Test |
| FR-030-AC-66 | A pass whose path names a file of the repository in which Quire lists no test of the name, while the stored file still holds the test, is another test's: the finding is `vacuous-evidence` and `--strict` fails. The same pass with a path that names no file of the repository is ambiguous, also after the only other test of the name was deleted together with that file. | Test |
| FR-030-AC-67 | Recording the same results again at the same timestamp is a no-op after the test moved to another file, for a path of another checkout and for a pytest report. Results that name another file are refused. A pass without a path or a trace id that bound nothing because two tests had the name binds nothing either when it is recorded again after one of them is deleted. | Test |
| FR-030-AC-68 | A result of a run that states its source is stored with `foundInSource` when the source holds a test of its name, in the file that it names when it names one: the criteria whose tag that test carries. An unclear path names no file, so such a result is stored as one without a path, and no test counts as having left that file: its failure stays listed (FR-032-AC-24, FR-032-AC-25, FR-032-AC-61). Recording a stored run again keeps what the record says. The release handoff leaves the member out of the report input. | Test |
| FR-030-AC-69 | When `bindings.json` holds no origin for a test that an earlier run of its suite passed with `foundInSource`, a recording takes the origin from that run: a test that carried the tag and lost it does not count, also after an older version rewrote the file. `gc` keeps the run that the origin is taken from. | Test |
| FR-030-AC-70 | A `bindings.json` with another `schemaVersion` than 1, or with a member, also inside `lineage`, that this version does not know, is refused by name and left as it is. The members that older versions wrote are read. | Test |
| FR-030-AC-71 | A test that counts by the table and that the source marks as skipped now counts only when the source marked it when its pass was recorded; `bindings.json` holds that in the optional member `skipMarked`, and the schema version stays 1. Otherwise it is listed with the reason `test-skipped` and withdrawn, or, when the store holds no origin for it, with `skip-not-recorded` and not evaluated. This applies to every reader of the rule, `quoin evidence export-test-result` with the marks of the signed test matrix included. A test of the same name that is not marked, in the same place, keeps the test counting. Removing the mark before the next recording makes the test count again. A run that executes the marked test and passes it, recorded while the mark is there, counts. | Test |
| FR-030-AC-72 | `quoin evidence record --measured-suite SUITE-1` stores a run with `measuredSuite: "SUITE-1"` and `schemaVersion` 4; without the option the record has no such member. A record written before the member existed is read and written back byte for byte. A record with `measuredSuite` and another version, and one with version 4 and no `measuredSuite`, is refused. | Test |
| FR-030-AC-73 | With `--measured-suite`, `quoin evidence record` refuses, and leaves the store unchanged, a run with an entry without `metric: mutation-score`, a run with an entry that carries a trace id, `--discharges`, the run's own suite as the named suite, and a finding-shaped recording. | Test |
| FR-030-AC-74 | A run recorded with `--measured-suite` that names a suite without a recorded run is stored, exits 0 without the AC-33 line, and leaves the bindings of the store unchanged, also when the entry's symbol is one that the coverage matrix joins to a criterion. | Test |
| FR-030-AC-75 | A trace id of a run entry that no obligation states, directly or as a declared test case, and that the specification declares ([FR-120](./FR-120-trace-marks-in-test-result-output.md), "Which ids a test may carry"), binds nothing and is not unmatched. The recording lists it in the `declared` member of the `--json` payload, sorted, and as a line `  declared, binds no criterion: <id>` in the plain-text answer. It writes no warning, so a run whose other ids are all matched or declared exits 0. The member is absent when it would be empty. The outcome of the entry does not matter. An id given with `--discharges` that no obligation states stays unmatched, because the recorder states there what the run discharges. | Test |
| FR-030-AC-76 | A write of a record that is cut short, by a kill or a full disk, can leave its temporary file (`.tmp-<process>-<number>-<name>`) in the folder of the record. No listing of the store takes that file for a record: a later recording of the suite succeeds, and the audit and `gc` behave as without it. | Test |
| FR-030-AC-77 | A record dated more than 5 minutes ahead of the current clock, written by any version, never makes a criterion healthy and never stands for the newest record: with such a run of a passing test stored and a real failure recorded after it, the audit lists the failure, `--strict` fails, and the audit and the recording each name the future-dated record. `gc` deletes nothing on its account. Once the record is deleted the audit judges the real runs alone. A record dated within 5 minutes ahead counts like any other. | Test |
| FR-030-AC-78 | `quoin evidence record` refuses a `--timestamp` more than 5 minutes ahead of the clock of the recording host, with a message that says it is ahead, and writes nothing. FR-030-AC-77 then applies only to a record that is already stored: one that an older version wrote, or a machine whose own clock is ahead, or a hand. A past time of any age is accepted. | Test |
| FR-030-AC-79 | A test passes at one file, then passes without a path, then `gc` runs, then it fails without a path and passes at a second file: the audit lists the failure and the criterion is not healthy, as without `gc`. Before deleting runs, `gc` writes `test-files/<suite>.json` with, for each test, at most two of the files that those runs and the earlier file named, two relative paths that differ once `.` and `..` are resolved or two with different file names when there are such two, else the two that share the fewest trailing parts; a failure of the test at one file and then a pass there end as before, and a test whose runs name one file or none does not become stale. The file does not grow with the number of runs. A second `gc` changes nothing, and a `gc` stopped after the file is written and before the runs are deleted loses nothing when repeated. A store without the file reads as before. A file with a test without files, with more than two, with one twice, a test named twice, an unknown member, or of another suite or version, is skipped by `gc`, which then deletes no run of the suite, and named by the audit as an unreadable record of the runs. | Test |
| FR-030-AC-80 | A suite is declared only when its id is in the first column of a row of the `## Suites` table of `suites.md`, the header and rule rows not counting. `quoin evidence record` with a `--suite` that is not declared, a store without `suites.md` included, is refused, exits 1 and writes no run, scan or binding. A stored run or binding of a suite that is not declared discharges nothing in `quoin evidence audit` and `quoin matrix`. A declared suite is recorded. | Test |
| FR-030-AC-81 | With a nested project below the repository root whose test carries an id that the outer spec also uses, `quoin matrix` of the outer project lists no binder from the nested folder, and recording a passing result of that test, with or without that trace id, leaves the outer criterion unbound; with the trace id the recording names the test and exits 1. With `--repo` set to the nested project, its own criterion takes the test as its binder. A QSL declaration of the nested folder is not extracted as a formal rule of the outer project, from the working tree or from a revision. | Test |
| FR-030-AC-82 | An entry in `spec/evidence/external-suites.json` names an existing suite's external origin, full commit ID, retained run timestamp and actual command when known. The consumer's binding graph names the criterion, suite and symbol. With the matching checkout supplied explicitly, the host reads the committed regular test file, without copying or re-tagging external source or using a namesake in the consumer. | Test |
| FR-030-AC-83 | One valid `quire.planner-result/v1` envelope is retained as a typed `ComposedProofEvidenceRecord` at `composed-proofs/<record-id>.json` with its producer and source identity; the complete request and unchanged result remain together in that record and the store creates no second evidence database. | Test |
| FR-030-AC-84 | Intake requires an explicitly configured trusted producer executable. Quoin invokes it with only `--verify`, sends the complete pair JSON on stdin and accepts only a zero-exit receipt exactly shaped as `{"format":"quire.planner-admission/v1","pair":<unchanged input pair>}`, with the pair equal by RFC 8785 canonical bytes. The producer admits the request and result under FSL FR-1061, FR-259 and FR-530 and FSpec FR-492; a changed result reference, missing/out-of-range/duplicate/slot-mismatched guarantee reference, absent verifier, nonzero exit, malformed receipt or receipt with a different pair publishes no record. Intake never settles the request or re-runs the composition theorem. | Test |
| FR-030-AC-85 | The retained record preserves the complete paired request and original result values, including their subjects, correspondence, premise links, assumptions, fairness, extent, trust, certification and distinct outcome facts; it adds no digest, hash, score, verdict or field to the QSL envelope. | Test |
| FR-030-AC-86 | An identical replay at one record identity is a no-op; a different pair or producer/source identity at that identity is refused and leaves the stored bytes unchanged; reopening the store reads the same pair and identity. | Test |
| FR-030-AC-87 | `gc` retains every composed-proof record, including a record it cannot read; it does not retire or delete this family. A shared QSL contract fixture and the real two-repository Producer/Consumer reference result both pass pair intake. | Test |

> **CR note (PLAT-3196, PLAT-3197, PLAT-3198, PLAT-3200, 2026-12-24):** A test of a nested
> example project bound the outer criterion of the same id, and a run of an undeclared suite
> was stored. FR-030-AC-80 and AC-81 are new.

> **CR note (PLAT-3189, 2026-12-25):** `gc` deleted the only run that named the first
> file of a test that had never failed, so a later pass in a second file ended a failure
> without a path, and the criterion read healthy where all the runs said stale.
> FR-030-AC-79 is new; "What this cannot tell" keeps only the case where no two
> of more than two names are certainly two files.

> **CR note (PLAT-2690, 2026-12-25):** A run recorded with a clock set ahead stayed the
> newest of its suite and hid a later failure. FR-030-AC-77 is new.

> **CR note (PLAT-2690, 2026-12-24):** A recording killed while it wrote its run record left
> a temporary file that every later recording of the suite refused as an unreadable
> record. FR-030-AC-76 is new.

> **CR note (PLAT-2692, 2026-12-25):** FR-030-AC-78 is new: a command stores no record that
> FR-030-AC-77 would set aside.

> **CR note (PLAT-2726, 2026-12-24):** An id that the specification declares and that
> is no criterion, such as the id of a test case row, no longer makes a recording exit 1.
> FR-030-AC-75 is new; FR-030-AC-7 and FR-030-AC-15 say `declared` apart from
> `unmatched`. FR-120 states which ids a test may carry.

> **CR note (PLAT-2850, 2026-12-22):** A test that the source marks as skipped after
> its pass was recorded no longer counts. FR-030-AC-71 is new.

> **CR note (PLAT-3220, 2026-12-24):** FR-030-AC-68 states that an unclear path names
> no file. Such a failure was stored without `foundInSource`, and its path was read as
> a file that the test had left, so a later pass hid it.

> **CR note (PLAT-3068, PLAT-3071, 2026-12-24):** FR-030-AC-58 holds also when another
> stored file holds the test, and FR-030-AC-57 names the old file of two tests for line 2.
> FR-030-AC-57 counts an unread file among the old files of several tests, and two tests
> in one file as several. FR-030-AC-53 and FR-030-AC-54 keep the files of each test with a
> failure in a kept run, and say when an ended failure is listed again.
> A run recorded after `gc` is judged on the runs that are left, and FR-030-AC-54 says
> so. Line 3 is open when a file without a result holds several tests of the name, not
> each with the tag.

> **CR note (PLAT-2539, PLAT-3031, 2026-12-23):** A recording stores the files that its
> own results name, not every file of the name. A second stored file that holds the test
> leaves a pass of line 2 ambiguous, and a test that moved is the one with the tag now. A
> result of line 3 for a name that no file holds stays with its file, and an unbound
> ambiguous pass is listed also beside a clear one.

> **CR note (PLAT-2544, 2026-12-22):** A reader took the first result of a name, so a
> passing test in another file stood in for a skipped, failed or missing bound test.
> "Which result belongs to a bound test" and FR-030-AC-57 to FR-030-AC-67 are new.
> FR-030-AC-18 counts untagged tests too: a passing result without a path was joined to
> the only tagged test of its name although another test had passed.

> **CR note (PLAT-2609, 2026-12-22):** FR-030-AC-34 excepts a monitored log in which
> nothing was observed, and FR-030-AC-33 speaks of the lines of AC-32 and AC-33 only.

> **CR note (PLAT-2543, PLAT-2568, 2026-12-23):** FR-030-AC-68 to FR-030-AC-70 are
> new. An older version that rewrote `bindings.json` made a withdrawn test count again.

> **CR note (PLAT-2920, 2026-12-22):** A new run states the Git object ids of what it
> covered in the member `source`, with `schemaVersion` 3 (FR-296). FR-030-AC-1 still
> forbids a commit in a run record.

> **CR note (PLAT-2543, 2026-12-22):** `gc` kept the newest run of a suite only.
> A run of other tests then ended a failure that no run had passed: the audit
> stopped naming it, and the retirement log kept its count without its test. That
> broke FR-032-AC-24, AC-25 and AC-28. It also deleted a run that an Inspection
> attestation or a release provenance file names. FR-030-AC-8 is restated, and
> FR-030-AC-53 to FR-030-AC-56 are new.
>
> **CR note (PLAT-2525, 2026-12-22):** The store records the origin of each bound
> test, and one rule decides for every reader which tests still count. FR-030-AC-46
> is restated: a renamed or deleted test no longer counts, a failing test stays,
> a test that was never tagged is no longer withdrawn, and a recording no longer
> removes a whole binding for one withdrawn test. FR-030-AC-47 to FR-030-AC-50 are new.

> **CR note (PLAT-1555, 2026-12-22):** A monitoring session is the third kind of
> pair (FR-280). Its entry holds the digest of the document in `config`, and its
> `schemaVersion` is 2; the fields of `RunRecord` do not change. AC-46 excepts its
> binding. AC-51 and AC-52 are new.

> **CR note (PLAT-2526, 2026-12-22):** A mock-inspection record states which tests
> of the suite's newest run it inspected and which it did not. FR-030-AC-16 no
> longer reads an empty record as an inspected suite. The member is optional on
> read, so older records stay readable.

> **CR note (PLAT-2503, 2026-12-22):** A source test's old binding no longer
> counts when the current source no longer tags that criterion; explicit runtime
> trace symbols absent from current source remain evidence. FR-030-AC-46
> records the rule. Evidence-age behavior is unchanged.

> **CR note (PLAT-1853, 2026-11-23):** The store gains the `customer-artifacts`
> family for records and documents the customer supplies, so a pack can list the
> kind `customer-artifact` in `producers` (FR-211). FR-030-AC-36 through
> FR-030-AC-41, FR-030-CON-4 and FR-030-CON-5 are new; no id is reused.

> **CR note (PLAT-1794, 2026-11-22):** Evidence records are validated in full
> before publication. Record timestamps use canonical UTC spelling, identities
> and content are validated at intake, and unreadable or invalid-UTF-8 content
> is refused. Accepted timestamps order by instant; invalid stored records are
> reported and prevent latest-record selection or collection from falling back
> to older evidence. Empty run records cannot qualify candidates; the
> intentional empty differential-report disagreement remains non-positive.
> FR-030-AC-26 through FR-030-AC-31 state the new acceptance tests.

> **CR note (PLAT-1228, 2026-10-30):** Run, scan, mock-inspection and binding
> records no longer carry a commit. Filenames derive from the record's
> timestamp, a binding no longer records the run that first discharged it, `gc`
> keeps only the newest record per suite, and the exact-commit selection of mock
> inspections and the tie-break by commit are withdrawn inside FR-030-AC-12 and
> FR-030-AC-16. The ids are not reused.
>
> **CR note (2026-10-29, PLAT-1213):** The binding hash mechanism is removed.
> A binding no longer stamps the obligation's statement hash, the store keeps no
> affirmation history, and `quoin evidence affirm` and the `suspect` list of
> `quoin evidence record` are gone. FR-030-AC-5 and FR-030-AC-6 are withdrawn,
> with TC-123 and TC-124; the other ACs lose their hash and affirmation clauses.
> The ids are not reused. quire-rs no longer emits `statement_hash` on the
> `assurance-v1` export, and quoin reads none.
>
> **CR note (2026-09-30, agent-ix/quoin#658):** `spec/evidence/baseline.json`
> is no longer a store output, and FR-030-AC-13 no longer names it. The ratchet
> that read and wrote it is removed (FR-032 CR note).

## Dependencies

- [Dossier FR-217](ix://agent-ix/dossier/FR-217) consumes retained normal-suite evidence in the per-release validation report.

- **Upstream**: [FR-029](./FR-029-consume-the-quire-json-contract.md) (the validated payload the obligations arrive on), quire-rs [FR-053](ix://agent-ix/quire-rs/FR-053) (the obligation records), `spec-artifacts-process` FR-006 (the authored registries) and FR-007-AC-8 (the declared obligation sources, without which the machinery is inert)
- **Downstream**: the freshness / vacuous-evidence auditor (agent-ix/quoin#80), which reads this store and runs nothing; the evidence adapters (agent-ix/quoin#91), which normalize tool output into the run entries this verb accepts
