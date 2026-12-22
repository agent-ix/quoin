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
suites.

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
  its summary names those sessions (AC-46).
- Every standing failure in the runs the audit was given is also listed in the
  report's `recordedFailures`, beside whatever the criterion's findings say. A
  passing clause or suite does not hide the failure of another one. The list is information: it is no
  finding, it takes no criterion out of the healthy set and it moves no exit
  code. The one exception is an open monitoring violation, below.

A failure **stands** until a later run of the same suite passes the same symbol.
Two tests with one name in two files are two tests: when both entries carry a
path, only a pass at the same path counts. The rule reads outcomes, suites,
symbols, paths and run times only, so it is the same for every adapter. A failing
entry speaks to a criterion through the join that
recording uses for a passing one: a trace id naming the criterion or a test case
its row names, or the coverage matrix's symbol for that criterion. An entry whose
pass FR-030-AC-46 would not count for a criterion does not speak to it when it
fails either.

The rule needs only the latest failure and the latest pass of each test that has
failed, so that is all of the run history the audit reads. Its size follows the
tests that have failed, not the number of runs.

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
- **A failing test that was renamed or removed stands** until its run is
  collected, because its symbol never passes again.
- **`quoin evidence gc` ends the memory of an earlier run.** It keeps the newest
  run of each suite and, of the others, only outcome counts, so a failure that
  stood only in a collected run is no longer named. A monitoring session that
  decides the state of its suite is not collected (FR-030-AC-51).
- **A suite holding a run record that cannot be read is left out without a
  notice.** The store serves neither its newest run nor its history
  (FR-030-AC-29), so none of its failures is named, and nothing in the output
  says that the suite was left out. An empty or absent `recordedFailures`
  therefore does not prove that no failure stands. `quoin matrix` stops on such a
  record instead. A monitoring session is not left out: FR-280 says when it makes
  its criterion unhealthy and when it stops the audit.
- **An entry that names no criterion names none here.** `cargo-mutants` writes
  no criterion id and reports source functions, not tests: its `fail` is a
  surviving mutant, not a failed criterion. `sbom` records only passes. A failing
  `junit`, `entries` or `contract-conformance` entry without a trace id is joined
  only through the coverage matrix, and by nothing when no source test carries
  the criterion.
- **A `pending` monitor clause leaves no entry** (FR-277-AC-3). A criterion whose
  only result is pending still reads as having no evidence bound. The same holds
  for a policy-analysis question answered `unrecognized_output` (FR-276-AC-3).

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
- `recordedFailuresOmitted`: the reason code when the run history did not fit the audit request, omitted otherwise
- `monitoringSessions`: of each suite the newest session by covered period and by timestamp, every session that recorded a violation and every one that is not accepted, with the members that FR-280 states, omitted when the store holds none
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
  - `vacuous-evidence` for a newest session, by covered period or by timestamp,
    that is not a `pass`, and for a closed violation without a later `pass`.
- That finding SHALL name the suite, timestamp, outcome and reasons of each
  session that keeps a suite from a good state. An obligation without a binding
  keeps its `undischarged` finding, which SHALL name the same sessions.
- For a suite of monitoring sessions the auditor SHALL use the newest session,
  never the newest run.
- The auditor SHALL treat a `fail` or `error` entry as standing until a run of
  the same suite with a strictly later timestamp passes the same symbol, at the
  same path when both entries carry one. A pass in the same run, at the same
  instant or in another suite does not supersede it.
- The auditor SHALL list each standing failure once per obligation, suite and
  symbol in `recordedFailures`, with the timestamp and outcome of its latest
  standing failure, ordered by obligation, suite and symbol. At one instant `error`
  is listed rather than `fail`.
- WHEN an obligation has no binding and has a standing failure, the summary of
  its `undischarged` finding SHALL say that it ran and failed and name each
  standing failure's suite, symbol and run.
- `recordedFailures` and the run history SHALL change no finding's kind or
  severity, no `healthy` or `unevaluated` entry and no exit code, except for an
  open monitoring violation, whose effect comes from `monitoringSessions`.
- The audit's assembly SHALL decide per obligation and entry, after joining them,
  whether FR-030-AC-46 withdraws a failing entry.
- IF the run history would take the auditor's request over its size limit, THEN
  the audit's assembly SHALL leave the history out and say so in a diagnostic.
  Monitoring sessions are not part of the run history and SHALL NOT be left out.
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
| FR-032-AC-1 | An obligation whose suite has a recorded run and whose symbols passed produces no finding and is reported healthy, except with a suite of monitoring sessions that is not in a good state (AC-46). | Test |
| FR-032-AC-2 | Withdrawn (CR note, 2026-10-29): required a high-severity suspect-link finding naming the stamped and current statement hashes. Bindings carry no hash, so the finding is removed. | Withdrawn |
| FR-032-AC-3 | A binding naming a suite with no recorded run is high severity. Withdrawn: the medium finding for a run behind HEAD; no record carries a commit to compare. | Test |
| FR-032-AC-4 | Vacuity fires when every bound symbol was skipped or absent from the run, and does not fire when at least one passed, except for a suite of monitoring sessions that is not in a good state (AC-46). | Test |
| FR-032-AC-5 | An obligation with no binding is reported undischarged at medium severity. | Test |
| FR-032-AC-6 | A non-test-class method discharged by a test run is flagged; a test-class one is not; and with no catalog the question is not asked. | Test |
| FR-032-AC-7 | A criticality demanding two independent methods is satisfied by two suites and not by two symbols in one, and does not apply below the threshold. | Test |
| FR-032-AC-8 | Every check folds over **all** of an obligation's bindings: evidence is vacuous only when every symbol in every suite was skipped or absent, except for a suite of monitoring sessions that is not in a good state (AC-46), and multiplicity counts the distinct suites actually bound. | Test |
| FR-032-AC-9 | Method conformance compares the run's declared `evidenceKind` against the kinds the catalog gives the declared method. A run declaring no kind is not judged: an undeclared kind means the question cannot be asked, which is different from the answer being yes. | Test |
| FR-032-AC-10 | A declared method matching neither a catalog method id nor a catalog class is reported as `unknown-method`, never skipped in silence. | Test |
| FR-032-AC-12 | The auditor reads the verification catalog from the **same ordered module set** the obligations were derived from. Repeatable `--module` arguments are forwarded individually, in supplied order, to native Quire coverage and the identical array supplies catalog loading; ambient installed modules and module-path settings cannot extend an explicit set. Omitted and single-module selection retain their existing behavior. | Inspection, Test |
| FR-032-AC-14 | `unknown-method` is evaluated **before** the binding guard — it is a pure statement-vs-catalog comparison needing no evidence — so it fires whatever the evidence state. Precedence: it neither suppresses nor is suppressed by evidence findings; an unbound obligation with an uncatalogued method is reported as **both** `undischarged` and `unknown-method`, while the evidence ladder itself stays one-finding-per-obligation. | Test |
| FR-032-AC-15 | A `mocked-confirmation` finding reports an obligation discharged **only** by bound test symbols injecting a stand-in whose identifier overlaps the obligation's own statement subject. The join is exact or terminally module-qualified; suite identity alone is insufficient. Reported at `medium`, with source path, line, test symbol and injected identifier, and only when EVERY binding is mocked — one real suite alongside a mocked one is ordinary test design. | Test |
| FR-032-AC-16 | `quoin evidence inspect-mocks` recognizes narrow explicit stand-in forms in Rust, Python and TypeScript test source and records the completed inspection without running a suite or assigning a verdict. `audit` and `assurance` consume the newest inspection record of each suite. A missing inspection is reported as `not-evaluated`, excluded from the healthy count, and prevents `--strict` from passing; it is never converted into a clean result. Tier 1 executes this store-backed command path for `audit.findings`, binds the symbols observed by the production inspector rather than a suite-wide placeholder, and preserves the finding's locus. | Test |
| FR-032-AC-17 | A binding whose suite's newest recorded run — the same run the store's `latest_runs` selects (FR-030, newest by timestamp) — reports `fail` or `error` for a bound symbol is `stale-evidence` at high severity, naming the failing suite and symbol. A run that failed the tagged test is stale evidence in its own right, not merely old evidence. | Test |
| FR-032-AC-18 | A binding whose suite has no recorded run in `latest_runs` yields a `stale-evidence` finding with `cause` `missing-run`. | Test |
| FR-032-AC-19 | A binding whose suite's newest recorded run reports `fail` or `error` for a bound symbol yields a `stale-evidence` finding with `cause` `failed-run`. | Test |
| FR-032-AC-20 | An obligation bound to one suite with no run and another whose newest run failed yields exactly one `stale-evidence` finding, whose suite, symbol and `cause` are those of the first stale suite in bytewise suite-name order. | Test |
| FR-032-AC-21 | A finding of any kind other than `stale-evidence` serializes with no `cause` key, and `cause` changes no `summary` text, severity, finding order or healthy set. | Test |
| FR-032-AC-22 | An obligation with no binding and no standing failure keeps the `undischarged` summary `no evidence is bound to <id>`, and a report without a standing failure has no `recordedFailures` key, except with a suite of monitoring sessions that is not in a good state (AC-46). | Test |
| FR-032-AC-23 | An obligation whose recorded runs all failed yields one `undischarged` finding at medium severity whose summary says it ran and failed and names each standing failure's suite, symbol and run timestamp; it is not healthy, and `--strict` still exits non-zero. | Test |
| FR-032-AC-24 | A standing failure of a symbol the obligation is not bound to, beside a passing symbol it is bound to, in the same run, in an earlier run of the same suite or in another suite, is listed in `recordedFailures` with its obligation, suite, symbol, outcome and run timestamp, while the findings, the healthy set, the unevaluated checks and the `--strict` exit code are those of the same store without the failure. A failure of a bound symbol in its suite's newest run is listed too and stays the `stale-evidence` finding of AC-19. An open monitoring violation is the exception: it takes its criterion out of the healthy set (AC-44). | Test |
| FR-032-AC-25 | A failure is no longer listed once a strictly later run of its suite passes its symbol, and is listed again when a run after that fails it. A pass at the same instant, in the same run, of another symbol, in another suite or, when both entries carry a path, at another path leaves it listed. When either entry carries no path, the symbol decides. | Test |
| FR-032-AC-26 | A symbol with several standing failures is listed once per obligation and suite, with the latest of them; `error` is listed rather than `fail` at one instant; and the list is in obligation, suite and symbol order whatever order the runs are supplied in. | Test |
| FR-032-AC-27 | `quoin evidence audit` prints standing failures in their own section, headed `Recorded failures (no effect on findings or exit code):`, and `--json` carries them as `recordedFailures`; both omit it when there is none. | Test |
| FR-032-AC-28 | `evidence.audit_inputs` serves, for each suite and each symbol that has failed in it, the latest failure per path and trace-id set and the latest pass per path, so the history does not grow with the number of runs; for suites whose runs can all be read, it gives the same `recordedFailures` as every run would. A suite holding an unreadable run serves none, as it serves no newest run (FR-030-AC-29). An audit given no run history applies the rule to the newest runs. | Test |
| FR-032-AC-29 | A failing entry is joined to an obligation by the rule that binds a passing one: trace id, named test case, or coverage-matrix symbol. An obligation for which FR-030-AC-46 would not count the entry is not named, whether the entry carries the criterion id or a test case its row names. Supplying the run history changes only `recordedFailures` and the summary of an `undischarged` finding. | Test |
| FR-032-AC-30 | For each registered run adapter, a failing result that carries or is given the criterion id is named by the audit; `cargo-mutants` and `sbom` name none, nor does a failing result whose producer wrote no id and whose symbol no source test carries. | Test |
| FR-032-AC-31 | When the run history would take the auditor's request over its size limit, `quoin evidence audit` and `quoin matrix` audit without it instead of refusing: they name no recorded failure but the open monitoring violations, which are not part of the history (AC-45), give the findings of an audit without the history, and write a `run-history-left-out` diagnostic. The reason code is also in the JSON, as `recordedFailuresOmitted` of the audit and `recorded_failures_omitted` of the matrix, and the text of both commands says that recorded failures are not listed. Both members and both notes are absent when the request fits, so their absence does not say that every suite was read. | Test |
| FR-032-AC-44 | A bound obligation with an open monitoring violation yields exactly one `stale-evidence` finding, at high severity with `cause` `failed-run`, that names each open session, and is not healthy, also when the newest session of that suite and every other bound suite passed. Without a binding it yields the `undischarged` finding that names the session. A closed violation yields no `stale-evidence`. Until a session of that suite over a later period passes, it yields `vacuous-evidence` that says so; after that, the findings are those of a store without it. | Test |
| FR-032-AC-45 | `recordedFailures` lists an open monitoring violation, one item for each session, and no closed one, also when the run history was left out. The text report shows it under `Monitoring sessions` and not under the heading of AC-27, which says that its entries have no effect. | Test |
| FR-032-AC-46 | With a newest session, by covered period or by timestamp, that observed nothing or is incomplete, a bound obligation yields `vacuous-evidence` whose summary names that session, its outcome and its reasons, and is not healthy. This holds when another suite passes its test, and when no session of that suite ever passed. Without a binding it yields `undischarged` with the same facts. With two suites of sessions, one good state does not make up for the other. A session that is not accepted yields `stale-evidence` with `cause` `missing-run`. A store without a monitoring session, and without a binding that one made, gives the same report as before, byte for byte. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) (the store it reads), [FR-031](./FR-031-catalog-driven-advisor.md) (the catalog method conformance is checked against), quire-rs [FR-053](ix://agent-ix/quire-rs/FR-053) (the obligations it compares)
- **Downstream**: [FR-115](./FR-115-evidence-backed-test-matrix.md) (consumes `cause` verbatim) and [FR-167](ix://agent-ix/dossier/FR-167) (via FR-115); the consuming workflow decides whether a finding blocks; this command reports and, under `--strict` or a class policy's `gate: true`, exits non-zero

> **CR note (PLAT-1555, 2026-12-22):** A violation that a monitoring session
> recorded is not superseded by a later pass and keeps its criterion out of the
> healthy set until a signed record closes it and a later period passes. Every
> suite of sessions of a criterion has to be in a good state, which is the
> exception AC-1, AC-4, AC-8, AC-22, AC-24 and AC-31 name. AC-44..46 are new. Nothing changes
> for any other run.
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
