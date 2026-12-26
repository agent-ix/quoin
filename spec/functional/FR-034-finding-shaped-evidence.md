---
id: FR-034
title: "Finding-shaped evidence: a clean scan and an unrun scan must not look alike"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-033"
    type: "requires"
---
# FR-034: Finding-shaped evidence

## Description

`RunEntry` is `{symbol, outcome, score?, traceIds?}`. Five of the eight formats quoin means to read
emit **findings, not run outcomes**: semgrep, SARIF, cargo-audit/deny and ZAP have no symbol and no
pass/fail.

Forced into `RunEntry`, **a clean semgrep run and a semgrep run that never executed are
indistinguishable** — both have zero failing entries. An evidence store whose whole purpose is
telling *verified* from *looks verified* cannot carry that ambiguity. It would be the
green-matrix-over-dead-links defect reproduced inside the store built to prevent it.

quoin SHALL carry a second record type, `FindingRecord`, alongside `RunRecord`.

### The distinction lives on the record, not in the findings

A `FindingRecord` is written **only when an adapter read a real report envelope**, so the record's
existence is the proof the scan executed:

| State | Store | Meaning |
|---|---|---|
| Scan ran, found nothing | record present, `findings: []` | **evidence** |
| Scan never ran | no record | **not evidence** |

Real tool output already works this way, which is why the design follows it rather than inventing
one: `cargo audit --json` emits `vulnerabilities.found: false` beside the advisory `database` and
`lockfile` it consulted, and a SARIF `run` with an empty `results` array is still a run. A SARIF log
whose `runs` array is **empty** is rejected — that file proves nothing executed, and recording it
would manufacture the exact evidence this record type exists to distinguish.

### Nothing is left out in silence

A scan with findings that is stored without them reads exactly like a clean one. So every scan reader SHALL use
every row of its input, or refuse the input, or name what it did not use:

- A row that can be read but not named is a finding with the rule id `unclassified`. It keeps every other fact the
  row states.
- A row that cannot be read refuses the report.
- Text that states no result, such as a notification of a run that succeeded, is named in `unrepresented` of the
  `evidence record` answer, with its state and a reason. The human answer prints it as `not transcribed`. Nothing
  that states a failure of the scanned code goes there.

- A member that is present and of another type than its format gives it refuses the report. Read as an absent
  member, a text in place of a list would be an empty list, and the scan would look clean.

A report also says things about its own run. A report that says that its run failed, that it found more than it
lists, or that its results are in another file SHALL be refused, with the statement of the tool in the message. A
refused scan writes nothing, so it discharges nothing. The refusal holds also when the failed report lists results:
a stored scan discharges its binding whatever its findings are, and nobody knows what a failed run did not reach.

### A report can leave open what it checked

An empty but well-formed report can come from a run that checked nothing. Where the report says so, it is refused: a
cargo-audit report whose `lockfile.dependency-count` is 0 read no package.

Many real tools write less than that when they find nothing. A SARIF driver can leave its rule list out, and a
cargo-audit report can lack the count or state that the run set advisories aside. Quoin SHALL keep such a report and
say what it leaves open: in `notes` of the `FindingRecord`, in `notes` of the `evidence record` answer, and as a
`note` line of the human answer. `notes` is a list of sentences, written only when there is one. A record without it
reads back without it, as every record written before it does. A note changes no verdict.

What each adapter does with an empty but well-formed result:

| Adapter | Empty result | What is recorded |
| --- | --- | --- |
| `sarif` | no run in `runs`, or no `results` | refused |
| `sarif` | `results: []` with a list of rules | a clean scan with the number of rules; 0 rules is vacuous and binds nothing |
| `sarif` | `results: []` without a list of rules | a clean scan with a note that nobody can see what was checked |
| `cargo-audit` | 0 packages read, or no list of vulnerabilities | refused |
| `cargo-audit` | packages read, no vulnerability | a clean scan; a note when the number of packages is not stated |
| `cargo-deny` | no summary, or a summary that names no check | refused |
| `cargo-deny` | a summary with zero counts | a clean scan of the checks that it names |
| `osv-scanner` | no source, or a source without a package | refused |
| `audit-script` | no line that states a result | refused |
| `licence-policy` | an SBOM without a component | a scan of 0 components, which is vacuous and binds nothing |
| `pen-test` | `findings: []`, with a scope and a tester | a clean scan without a finding; an empty scope or a blank tester is refused |
| `libfuzzer`, `cargo-fuzz`, `afl++` | 0 executions | refused |
| `sbom` | no component | a run without an entry, which binds nothing |
| `entries` | `entries: []` | a run without an entry, which binds nothing |
| `junit`, `agent-eval`, `contract-conformance` | no test case, scenario or row | refused |
| `cargo-mutants` | no mutant that could be tested | refused |

The adapters `fsl-monitor`, `fsl-monitor-session`, `differential-report` and `cedar-analysis` read one document of a
fixed form with its own rules (FR-277, FR-280, FR-151, FR-276).

### Vacuity means something different here

For a run, vacuity is *every bound symbol skipped*. For a scan there are no symbols, so that
definition is not merely wrong — it is inapplicable, and leaving `vacuous-evidence` silent on this
record type would let the store's most valuable check go quiet exactly where the new ambiguity lives.

**A finding-shaped scan is vacuous when it evaluated no rules.** It reports zero findings too, and
from the findings list alone the two are identical — but one looked and found nothing, and the other
never looked. `rulesEvaluated` carries the difference.

When the tool does not say how many rules it evaluated, the question **cannot be asked** and the
check SHALL stay silent rather than guess — the same posture method conformance takes when no
evidence kind is declared (`agent-ix/quoin#105`).

### Freshness reuses the fix, it does not rebuild it

Scan ordering is by `timestamp` — identical to `readRuns`. A filename is a sanitised timestamp, so ordering reads the record's own `timestamp`.
`agent-ix/quoin#104` fixed that once for runs; reintroducing it here would rebuild the same defect
beside its fix.

### SARIF first, decided from real output

The ticket asked for this to be decided *"by reading real output from each tool, not from the spec of
the format"*.

**SARIF is the primary adapter** — semgrep (`--sarif`), CodeQL, ESLint and ZAP (via its converter)
all converge on it, so one robust reader subsumes several bespoke ones.

**`cargo-audit` keeps a bespoke adapter for a measured reason: it emits no SARIF at all**, so the
SARIF reader cannot subsume it, and its native JSON is what a consumer's CI produces. Its warning
kinds (`unsound`, `unmaintained`, `yanked`) are kept as their own severity rather than flattened —
those are distinctions the tool drew, and quoin normalizes no scanner's severities.

**`cargo-deny` is a third bespoke adapter, for the same measured reason**: `cargo deny --format json check`
emits no SARIF, and its output is not cargo-audit's — JSON lines on stderr, one `diagnostic` per problem
(an advisory diagnostic carries `advisory.id`; a ban, licence or source diagnostic carries a `code`)
closed by one `summary` counting each check. **A summary that agrees with the diagnostics is the proof the
scan executed.** The summary alone is not: under `--log-level off` a failed run (exit 4) prints only a
summary counting its errors, and reading that as a clean scan would turn a failed run into a discharge. So
the summary's error and warning counts must be accounted for by the diagnostics read, it must name at least
one check, and it is recorded as the ruleset so the evidence says which checks ran. A run with a
conforming summary and no diagnostic is a clean scan; output with no summary, with more than one or not
last, or whose counts exceed the diagnostics read is refused. A diagnostic carrying neither advisory id nor
code is kept as `unclassified`, never dropped. cargo-deny reports no count of the rules it evaluated, so
`rulesEvaluated` stays unset and the vacuity check stays silent rather than guess. Its fixtures are captured
from `cargo deny` 0.19.8 over a
scratch crate and checked in unedited. ZAP has no adapter of its own: it reaches quoin through the SARIF
converter.

The cargo-audit adapter is verified against output captured with `cargo audit --json` and checked in
**unedited**. A fixture written to match the reader only proves the reader parses itself.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-034-AC-1 | A SARIF run with an empty `results` array is read as a scan that executed, reporting the tool and how many rules it evaluated. | Test |
| FR-034-AC-2 | A SARIF log whose `runs` array is empty is **rejected** — it proves no scan executed. | Test |
| FR-034-AC-3 | The SARIF adapter reads rule id, level, message and first location. | Test |
| FR-034-AC-4 | The rule of a SARIF result is its `ruleId`, else `rule.id`, else the rule that `ruleIndex` or `rule.index` names in the rules of the driver or, through `rule.toolComponent`, of an extension. A result whose rule stays unknown is kept as `unclassified`, with its level, message and location. A result that is no object, or whose `ruleId`, `ruleIndex` or `rule` has a wrong type, is refused with its position. | Test |
| FR-034-AC-5 | Malformed SARIF and a log with no `runs` array are rejected. | Test |
| FR-034-AC-6 | The cargo-audit adapter parses `cargo audit --json` output, reading the advisory-database size as the rule count. | Test |
| FR-034-AC-7 | Each cargo-audit warning kind is kept as its own severity rather than flattened. | Test |
| FR-034-AC-8 | Malformed input and output that is not cargo-audit's are rejected. An entry with no advisory id, such as a `yanked` warning, is kept as `unclassified` with its kind as severity and its package. An entry that is no object is refused. | Test |
| FR-034-AC-9 | A clean scan discharges its binding: the obligation is neither `undischarged` nor `vacuous-evidence`. With no other evidence it is not healthy either: the check `scan-result` is not evaluated (FR-032-AC-59). | Test |
| FR-034-AC-10 | A scan that evaluated **no rules** is reported `vacuous-evidence` at `high`. | Test |
| FR-034-AC-11 | When the tool reports no rule count the vacuity check stays silent. | Test |
| FR-034-AC-12 | Every run-shaped check pairs a binding with **its own** suite's run when a scan is also bound to the same obligation. | Test |
| FR-034-AC-13 | `quoin evidence record --adapter sarif --results <file>` writes a `FindingRecord` under `scans/` and writes **nothing** under `runs/`. | Test |
| FR-034-AC-14 | A clean scan recorded through the command keeps `findings: []` and its rule count, so zero findings is still evidence. | Test |
| FR-034-AC-15 | The command selects a finding adapter from `--tool` when none is named. | Test |
| FR-034-AC-16 | `--discharges` binds the obligations a scan was run to check. A clean scan carries no finding to bind from, so they are stated rather than inferred. | Test |
| FR-034-AC-17 | A scan that evaluated **no rules** binds nothing, whatever `--discharges` names. | Test |
| FR-034-AC-18 | A suite that recorded only scans is enumerated by `listRecordedSuites`. | Test |
| FR-034-AC-19 | `gc` collects superseded scans, keeping the newest by timestamp. | Test |
| FR-034-AC-20 | A tool reporting **zero** rules is distinguishable from a tool reporting **no** rule count. | Test |
| FR-034-AC-21 | The cargo-deny adapter reads each `cargo deny --format json check` diagnostic as a finding: the advisory id (else the check's `code`) as rule id, the tool's own severity word, the message and the first crate of the dependency graph. | Test |
| FR-034-AC-22 | A cargo-deny run that finished with a conforming summary and no diagnostic is a clean scan, reporting no rule count. | Test |
| FR-034-AC-23 | cargo-deny output with no `summary` object, and a line that is not JSON, are rejected rather than read as a clean scan. | Test |
| FR-034-AC-24 | `quoin evidence record --tool cargo-deny` selects the cargo-deny adapter and writes a `FindingRecord` under `scans/`; `--tool cargo-audit` still selects the cargo-audit adapter. | Test |
| FR-034-AC-25 | A cargo-deny summary counting more errors and warnings than the diagnostics read is refused, so a failed run printed under `--log-level off` is not a clean scan. | Test |
| FR-034-AC-26 | A cargo-deny summary must name at least one check, appear once and last, and the checks it names are recorded as the ruleset; a diagnostic with no id is kept as `unclassified`. | Test |
| FR-034-AC-27 | A `FindingRecord` written with an `evaluated` list keeps it on read and gc, and one written without it reads back without the field and with no claim of coverage. | Test |
| FR-034-AC-28 | A SARIF run is refused, and nothing is written, when an invocation states `executionSuccessful: false`, an exit signal or a start failure, with or without results; when `results` is absent or null; and when `externalPropertyFileReferences` or `inlineExternalProperties` holds results or invocations. The message quotes what the report states. An invocation without `executionSuccessful` is recorded with a note that the outcome is not stated. | Test |
| FR-034-AC-29 | A cargo-audit report is refused when `vulnerabilities` states more than its `list` holds, by `found` or by `count`, when `list` is absent, and when a `warnings` kind holds no list. | Test |
| FR-034-AC-30 | An error or warning notification of a SARIF run that succeeded is named in `unrepresented` with its level and text, in the human answer and in `--json`, and the scan is recorded. | Test |
| FR-034-AC-31 | A cargo-deny diagnostic without `fields`, a summary entry that is no object, and a summary whose error or warning count cannot be read, are refused; a line of another type is named in `unrepresented`. | Test |
| FR-034-AC-32 | An OSV-Scanner run that ended with status 1, which says that it found something, is refused when its report lists nothing. A licence violation in the report is a finding `unclassified` at its package. | Test |
| FR-034-AC-33 | `rulesEvaluated` of a SARIF run counts the rules that the extensions declare as well as those of the driver. | Test |
| FR-034-AC-34 | A cargo-audit report whose `lockfile.dependency-count` is 0 or no number is refused with the value in the message, and nothing is written. A report without the count is recorded with a note that it is unknown. A report whose `settings` ignore advisories, limit the severity or the target, or name fewer `informational_warnings` than `notice`, `unmaintained` and `unsound`, is recorded with a note that quotes the setting. | Test |
| FR-034-AC-35 | A SARIF run whose tool declares no rule list and that has no results is recorded, with a note in the record and in the answer that the report does not say what was checked. A run that declares rules, or has results, gets no such note. | Test |
| FR-034-AC-36 | With `--lockfile <Cargo.lock>`, a cargo-audit scan and a cargo-deny scan with the `advisories` check list in `evaluated`, as `name@version`, each package of the lock file that comes from crates.io, also when it has a finding; a note counts the packages from elsewhere. Without `--lockfile` the list is absent. | Test |
| FR-034-AC-37 | The list is absent, and a note says why, when the lock file holds another number of packages than the cargo-audit report counts, when the cargo-audit run was limited by its settings, when a cargo-deny run did not include `advisories`, and when the output of cargo-deny leaves out notes of `advisories` (FR-034-AC-40). A file that is no `Cargo.lock` of a known version is refused, and so is `--lockfile` with any other adapter. | Test |
| FR-034-AC-38 | A `FindingRecord` keeps its `notes` on read and gc, and one written without them reads back without the field. | Test |
| FR-034-AC-39 | A member of a SARIF, cargo-audit, cargo-deny, OSV-Scanner, agent-eval or SBOM report that is present and of another type than its format gives it, such as a text in place of the list of invocations, is refused with its name and value. An absent member and `null` are a member that is not stated. | Test |
| FR-034-AC-40 | When the summary of cargo-deny counts more notes than the output shows, the record has a note with the number for each check. When the check `advisories` has such notes, no package is listed as covered. A captured report of a run whose `deny.toml` ignores an advisory shows this. With the notes in the output, each is a finding and the list is given. | Test |
| FR-034-AC-41 | A SARIF message without a text of its own, in a result or a notification, gets the text that its `id` names: in `messageStrings` of its rule or notification, else in `globalMessageStrings`. Its `arguments` replace the placeholders. An id without a text is recorded as `message id <id>`. The answer counts the results that name more than one location, of which the record holds the first. | Test |
| FR-034-AC-42 | The severity of a SARIF result without `level` follows SARIF 2.1.0, section 3.27.10: `none` if its `kind` is not `fail`, else the level that `ruleConfigurationOverrides` of its invocation sets for the rule, else `defaultConfiguration.level` of the rule, else `warning`. The rule is the entry that the index and the component of the result name, else the one with its id, else the nearest parent of this id: with the rules `a` and `a/b`, a result `a/b` has the level of `a/b`. A result that names no invocation belongs to the only invocation of its run. A stated `level` is kept. | Test |
| FR-034-AC-43 | A scan whose messages hold line breaks, tabs or other control characters is recorded, with a space in place of each and no space at the ends. A message without any other character is not recorded. | Test |
| FR-034-AC-44 | A SARIF result whose `kind` is `pass`, `notApplicable` or `informational` states no problem, and one whose `suppressions` are not empty and all accepted (`status` is `accepted` or absent) was accepted. Such a finding is recorded with the member `closed`, which holds the kind or `suppressed`, and is not open for FR-032-AC-59. A result with a suppression that is `underReview` or `rejected`, and one of any other kind, has no `closed`. | Test |
| FR-034-AC-45 | A SARIF location that names its file only by `index` gets the path from `artifacts` of the run. The answer counts the results whose first location names no file that can be found. | Test |

### An optional list of what the scan evaluated

A `FindingRecord` MAY carry an `evaluated` list of the component symbols a scan evaluated, set by an adapter whose
tool evaluates a stated inventory (`licence-policy`, FR-150; `osv-scanner`, FR-149; `cargo-audit` and `cargo-deny` with
a given lock file). A symbol has the form that the `path` of a finding of the same scan has: a purl or `name@version`.
Each is listed once. Where it is present, a consumer may say a component
was evaluated only if it is listed; where it is absent, nothing is claimed. It adds no state to the table above.

The output of cargo-audit and cargo-deny names only packages with a finding, so the list comes from the `Cargo.lock` that
the run read, which the caller gives with `--lockfile`. RustSec advisories are about packages of crates.io; a path, Git
or other registry source is not covered and not listed.

`cargo-deny` treats an advisory that `deny.toml` ignores as a note, and its normal log level prints no note. Only the
summary counts it. When the summary counts more notes for `advisories` than the output shows, a package with a known
advisory could stand in the list as covered, so no list is given. `--log-level info` prints the notes, which are then
findings.

The output of `cargo-deny` does not state the rest of its configuration: the `[graph]` targets, exclusions and
features, and the scope of `unmaintained` and `unsound`. A list for it rests on a run without such a limit, and a note
in the record says this.

### Reachability is part of the contract

Every criterion above that describes recording SHALL be stated over
`quoin evidence record`, not over the parse function.

This is not a style preference. The first cut of this FR shipped `FindingRecord`, both adapters and
`writeScan` with **no command that could reach any of them** — a capability nothing could use, and a
Test Matrix reading ✅ over it. That is precisely the defect the P1 review found three times, and the
reason `agent-ix/quoin#115` specified its acceptance shape the way it did. Caught by the Wave C
review rather than by the tests, which is itself the finding.

A finding-shaped adapter is selected **before** anything is parsed, because it writes a different
record type: letting a scan fall through to the run path would put it in `runs/` and lose the
clean-versus-unrun distinction at the point of intake, silently and permanently for that record.

### Reachable from every side, not only the write side

A record type is not integrated when it can be written. It is integrated when everything that reads
the store knows it exists.

`SR-005` found FR-034 **inert end to end**: `writeScan` wrote a record that bound no obligation, the
audit command never passed `scans`, `listRecordedSuites` read only `runs/`, and `gc` collected only
`runs/`. The record was written and nothing else in the system could see it, so
`vacuous-evidence` — the check this FR exists to make possible — could not fire in any real run.

AC-16..20 exist because each of those paths had **no criterion at all**. The write half was stated
over the command and passed; no criterion asked whether anything ever read what it wrote.

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-034-CON-1 | A `FindingRecord` SHALL be written only for a report envelope an adapter actually read. Writing one for an absent scan destroys the single distinction this record type exists to make. | Design | Inspection |
| FR-034-CON-2 | quoin SHALL NOT normalize a scanner's severity strings. Scanners disagree about what "high" means; translating would invent a comparison the tools never made. | Design | Test |
| FR-034-CON-3 | Judging whether a reported finding is *acceptable* stays with the consumer's gate policy. | Design | Inspection |
| FR-034-CON-4 | Scan ordering SHALL be by timestamp, never by file name (`agent-ix/quoin#104`). | Design | Inspection |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md), [FR-033](./FR-033-evidence-format-adapters.md)
- **Downstream**: `agent-ix/quoin#91c` (inventories), `agent-ix/quoin#80` (`vacuous-evidence` consumers)
