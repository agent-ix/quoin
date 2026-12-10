---
id: FR-151
title: "Differential report v2 adapter"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-009"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-033"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-069"
    type: "extends"
  - target: "ix://agent-ix/filament-analyze/FR-005"
    type: "references"
  - target: "ix://agent-ix/filament-analyze/FR-009"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
---

# FR-151: Differential report v2 adapter

## Description

`filament-analyze` runs one analysis request on two SMT solvers (Z3 and cvc5) and publishes one
`filament.differential-report/v2` document (`ix://agent-ix/filament-analyze/FR-005`, `FR-009`). That document reaches
quoin as the input of the `differential-report` run adapter of the FR-033 registry. The adapter reads the
document directly: there is no converter, and there is no reader for any other schema.

The producer owns the report's encoding profile. Reports from the current upstream branch name
`filament.smtlib2/v2`; quoin accepts them only through the upstream validator and does not encode or translate
SMT-LIB itself.

The report contract is owned by filament-analyze and is **referenced, not copied**: the schema is
`schemas/differential-report-v2.schema.json` of `agent-ix/filament-analyze` (its `$id` is
`https://agent-ix.github.io/filament-analyze/schemas/differential-report-v2.schema.json`), and the validation entry
point it names is `validate_report_document`. The adapter adopts the owner's validation as the single definition of
a well-formed report: it calls `filament_analyze::validate_report_document` and bounds the input with
`filament_analyze::MAX_REPORT_BYTES` (64 MiB), and adds only the mapping of an accepted report to a run entry or an
`unrepresented` result. The validator decides acceptance, including the canonical compact, key-sorted JSON form.
Quoin treats the report fields as opaque input to that validator and performs no report-field derivation or
interpretation beyond the adapter mapping stated here.

In the selected `filament-analyze` 0.2.1 contract, `pgm01Envelope` is no longer emitted or declared by the v2
report validator. Quoin's accepted fixtures therefore omit it, and a document that supplies it is refused as having
an undeclared top-level member, like any other undeclared member.

### How quoin reaches the validator

quoin SHALL depend on `agent-ix/filament-analyze` as a Cargo git dependency in `rust/Cargo.toml`,
as it depends on `quire-rs` and `engineering-assurance`. The dependency SHALL follow the `main` branch and use the
`filament-analyze` Cargo package and `filament_analyze` library. It SHALL obtain the
`filament-analyze-method-contract` Cargo package from the same repository and branch. quoin SHALL NOT copy,
re-embed or re-implement the schema, its enums or the validator. A change to the schema or validator reaches quoin
through that dependency, not through a local schema edit.

Upstream enablement dependency: the `filament-analyze` library SHALL build on every quoin release target, and quoin
releases `x86_64-pc-windows-msvc`. The library's runner imports `std::os::unix` unguarded today; that is being
fixed in `filament-analyze` under VER-73. The change that implements this requirement (VER-80) checks that the
dependency builds for the Windows target before it lands. The dependency also brings in `jsonschema` 0.17.1 (filament-analyze) and 0.55.1
(its `quire-verification-contracts`) alongside quoin's own 0.56.0, and `schemars` 0.8.22 beside quoin's 1.x. These
duplicates are not accepted by default: `rust/deny.toml` carries one ruled skip group of exact versions for them,
with its removal condition (the owners converging on `jsonschema` 0.56 and `schemars` 1.x, or the validator moving
into its own small crate).

### This adapter replaces the `<domain>.differential-summary/v1` adapter

The `differential-report` adapter that FR-069 specified read `<domain>.differential-summary/v1`, a case-by-case
summary of one domain engine against an external reference. That schema has no producer: the only emitter of the
string is a report committed once into `agent-ix/tl-mltl` (`corpus/r2u2-v4.2/differential-report.json`), and no source
in `tl-mltl`, `filament-analyze` or `quire-rs` writes it. `tl-mltl`'s live differential code writes other schemas,
`tl-mltl.differential/v1` and `v2`, `tl-mltl.r2u2-past-differential/v1`, `tl-mltl.r2u2-future-differential/v1` and
`tl-mltl.campaign-run/v1`, which that adapter never read and this adapter does not read either. A reader whose input nothing produces is a
compatibility layer for a sample. The adapter name `differential-report` is therefore reassigned to the v2 reader,
and the v1 reader, its `unsupported` handling and its registry claims on the tools `tl-mltl`, `r2u2` and `c2po`
are removed. A `differential-summary/v1` document is refused like any other wrong schema (below).

### One report is one comparison, not a list of cases

A v2 report holds one analysis request judged by two engines. It has no case list. The adapter therefore
transcribes **one run entry per report**. The entry says what the two engines concluded together; it does not say
whether the analysed requirements are right, and it chooses no acceptance policy (FR-033).

### What a disposition becomes

The report's `differential.disposition` is the closed set `agreement`, `disagreement`, `unavailable` and
`inconclusive`. The producer has already folded the analysis kind into the status (`agreedStatus` is `satisfied`
when the property the kind asks about holds, `refuted` when it does not), so the adapter reads the status as
given and applies no per-kind rule.

| Disposition | `agreedStatus` | Result of the adapter |
| --- | --- | --- |
| `agreement` | `satisfied` | one entry, outcome `pass` |
| `agreement` | `refuted` | one entry, outcome `fail` |
| `inconclusive` | `null` | one entry, outcome `error` |
| `unavailable` | `null` | one entry, outcome `error` |
| `disagreement` | `null` | no entry; one `unrepresented` result with state `disagreement` |

`inconclusive` and `unavailable` are `error` and not `fail` or `skip`: in quoin `Outcome::Error` means the producer
could not run or could not conclude, and an engine that timed out, answered `unknown` or could not be started is
that. The run entry carries no field that tells the two apart (`RunEntry` has outcome, score, metric, trace ids,
config and survivors only), so the distinction stays in the report, which the producer retains.

`disagreement` is not an `error`: both engines ran and concluded opposite results, which signals a soundness defect
in a solver or in the encoding, and `Outcome::Error` would record it as a producer that did not run. It is not a
`fail` either, because it asserts no refutation of the property. No run-entry outcome carries it, so the adapter
names it instead of rounding it (FR-069). The `unrepresented` result has the symbol `<analysisKind>`,
the state `disagreement`, and a reason that lists, for each of the two engines, the engine name, its `status` and its
`outcome`, each verbatim from the report. The adapter maps no engine outcome onto a run-entry outcome of its own;
`engines[].outcome` and `engines[].status` are read only to word that reason.

What `quoin evidence record` writes for a `disagreement` report: `record_run` writes the run unconditionally, so one
`RunRecord` with the suite, tool and timestamp of the command and **zero entries** is written. It discharges and
binds nothing. An allowlisted projection of the accepted report is retained
beside the run under the same suite/timestamp key (FR-030). The `unrepresented`
result is an output of the command (printed in human and JSON output,
FR-069-AC-6) and is derived from the validated source report rather than copied
into the run record or projection. FR-069's refusal of an empty result set does not fire: it guards an input that
reported no result at all, and a v2 report always reports exactly one comparison, which here is the `unrepresented`
result.

When `quoin evidence record` retains a report-backed run, it SHALL first
validate the original report and then write only a
`quoin.analysis-report-projection/v1` companion beside the run (FR-030). The
projection is a closed allowlist of data the FR-116 qualifier consumes; it is
not the source report and is not a second reader for that report schema:

| Projection member | Content |
| --- | --- |
| `protocol` | Exact string `quoin.analysis-report-projection/v1`. |
| `disposition` | The validated differential disposition from the source report. |
| `agreed_status` | The source `agreedStatus`, or JSON `null` when the disposition is not `agreement`. |
| `producer` | Exactly `name` and `version` from the source `producer` object. |
| `engines` | Exactly two objects, ordered `z3`, then `cvc5`; each contains `engine`, `configured_executable`, optional `identity_path`, optional `identity_version`, `status` and `outcome`, copied from the validated source report. |
| `selection` | Present only when the validated source report has a `selection` member; then that member, unchanged. Absent otherwise; never `null` or an empty object. |
| `run_kind` | The host's explicit run purpose: `analysis` for an ordinary analysis report or `formal_rule` for a formal-rule judgement. Existing projections without this member are interpreted as `analysis`. |
| `formal_rule_selection` | Required when `run_kind` is `formal_rule`; absent when `run_kind` is `analysis`. It has exactly one member, `claims`, an array with one object per selected claim. Each object has exactly `claim_id` (the string id from report `selection.selected`), `source` (the same source span shape as the corresponding report assertion), `symbol` (the QSL id `qsl:<repo-relative path>::<label>`) and `state` (`approved` or `draft`, returned for that symbol by `quoin formal-rules status` when the run was prepared). |

The projection has no other members. It contains no query bytes, contract
package, model, stdout, stderr, proof/solver output or unrelated report member.
The `selection` member is defined and validated by filament-analyze (FR-005, FR-009), not by quoin. The run host SHALL set `run_kind` explicitly for each new report-backed run; the record command SHALL refuse a new run when it is absent or unknown. For a formal-rule run, the host supplies `formal_rule_selection` from the same package selection and FR-188 status report used to prepare the run. The record command SHALL retain it only when its `claim_id` values are unique and exactly equal the source report's `selection.selected` values, with one matching source span per claim; it SHALL refuse the run and projection if the mapping is absent, incomplete, duplicated, extra, or inconsistent with the report's selected claims. For `run_kind: analysis`, `formal_rule_selection` SHALL be absent. Each claim entry SHALL contain exactly `claim_id`, `source`, `symbol` and `state`; `state` SHALL be `approved` or `draft`. No hash, digest, checkout revision, version pin or repository file path is added for this mapping. The projection has no run-entry identity; the formal-rule mapping records only the claim-to-rule association needed for qualification. The exact suite/timestamp companion key pairs it with its run. The
reader validates its disposition against the run's entry cardinality and
outcome: `agreement` and `inconclusive`/`unavailable` require exactly one
entry with the mapped outcome; `disagreement` requires zero entries. This
one-report/one-entry rule prevents a projected result from selecting among
multiple run entries. Missing optional engine identity values remain absent so the qualifier leaves
the tool/configuration premise unevaluated. Projection JSON is canonical and
the companion is immutable at its paired run key (FR-030).

### Entry identity and what the entry binds

The entry symbol is the report's `analysisKind`. Each report is recorded as its own run, and the store's
current view of a suite is its newest run, so a later run recorded into the same suite supersedes the earlier one.
Recording each analysis kind into its own suite, so that no run supersedes another, is the caller's choice; the
adapter does not make it. The report names no obligation or criterion, so the entry carries
no `traceIds` and binds nothing by itself.

## Behavior

- The adapter SHALL be selected by `--adapter differential-report` and by `--tool differential-report` or
  `--tool filament-analyze`.
- The adapter SHALL accept a document only when `filament_analyze::validate_report_document` accepts it.
- If the adapter refuses a document, then it SHALL write no run and no projection.
- The adapter SHALL project a validated `selection` member unchanged.
- When the record command receives a run with `run_kind` `formal_rule`, then it SHALL validate
  that the supplied `formal_rule_selection` maps every and only selected claim
  to that claim's report source span, formal-rule symbol and status before
  retaining the projection.
- If a run with `run_kind` `formal_rule` has no `formal_rule_selection` or its
  mapping fails that check, then
  the record command SHALL write no run or projection.
- If a new report-backed run has no `run_kind`, has an unknown `run_kind`, or
  has `formal_rule_selection` with `run_kind` `analysis`, then the record
  command SHALL write no run or projection.
- The adapter SHALL produce exactly one run entry or one `unrepresented` result per accepted report, as the
  table of dispositions states.
- The adapter SHALL take the entry symbol from `analysisKind` of the report.
- The adapter SHALL leave `evidenceKind` and `traceIds` unset.
- The adapter SHALL give identical input bytes identical output, with no dependence on time, environment, input
  path or locale.
- If the input is larger than `filament_analyze::MAX_REPORT_BYTES`, then the adapter SHALL refuse it without parsing it.
- If the input is not a single JSON object, is not UTF-8, is empty, is truncated, or is not in the canonical compact,
  key-sorted form the owner's validator requires, then the adapter SHALL refuse it.
- If the `schema` member is absent, is not a string or is anything other than `filament.differential-report/v2`,
  then the adapter SHALL refuse the document naming the value found, so a `quire.differential-report/v2` document
  from the retired producer namespace, a `quire.differential-report/v1` document, a
  `<domain>.differential-summary/v1` document and any later version are each refused and never read by this reader.
- If a required member is absent, a member the schema does not declare is present, or a member has the wrong type or
  an out-of-set value (including a `disposition`, an engine `status` or an engine `outcome` outside the closed sets
  of the schema), then the adapter SHALL refuse the document naming the member.
- If `disposition` is `agreement` and `agreedStatus` is `null`, or `disposition` is not `agreement` and
  `agreedStatus` is not `null`, then the adapter SHALL refuse the document, because a report that contradicts itself
  states no conclusion.
- If `disposition` is `agreement` and either engine's `status` differs from `agreedStatus`, or the two engines
  are the same engine, then the adapter SHALL refuse the document.
- If the document is refused, then `quoin evidence record` SHALL write no run.
- If the document is refused, then `quoin evidence record` SHALL exit non-zero with an error naming the reason.
- The adapter SHALL NOT re-run a solver or replay a model.
- The adapter SHALL NOT adjudicate a disagreement.
- The adapter SHALL NOT map a disposition or an engine outcome other than as the table states.
- The adapter SHALL NOT run a solver or `filament-analyze`, read a file other than its input, or open the network (FR-069-CON-1).
- The adapter SHALL NOT read the retired `<domain>.differential-summary/v1` schema.
- The adapter SHALL NOT convert a v1 document, a v2 document or any other document into either schema.
- quoin SHALL NOT copy, re-embed or re-implement the v2 schema, its enums or the validator.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-151-CON-1 | quoin source SHALL contain no copy of the v2 schema, its enums or its text, and no report fixture except a byte-exact capture used as a test input (or a document derived from one by the changes AC-14 states). Runtime storage contains only the allowlisted FR-030 projection, never a source-report copy. | Integrity | Inspection |
| FR-151-CON-2 | The adapter SHALL add no field to `RunRecord`; `evidence record` retains only the allowlisted projection in the separate FR-030 companion family, with the same suite/timestamp key and immutable pair semantics. | Compatibility | Test (TC-001) |
| FR-151-CON-3 | quoin SHALL reach the validator and `MAX_REPORT_BYTES` only through a Cargo git dependency on `agent-ix/filament-analyze` following its `main` branch. | Architecture | Inspection |
| FR-151-CON-4 | The `filament-analyze` dependency SHALL build on every quoin release target, including `x86_64-pc-windows-msvc`. | Compatibility | Demonstration |

TC-001 step 5 records the Linux cross-target check and any host-toolchain limitation, and identifies the existing
native Windows release build as the target-platform verification. An installed Rust target alone is not evidence
that the dependency builds for that target.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-151-AC-1 | A report produced by `filament-analyze run-package` with `disposition` `agreement` and `agreedStatus` `satisfied` is validated, projected to the allowlisted companion beside its paired run, and recorded as one entry with outcome `pass` and symbol `<analysisKind>`. | Test |
| FR-151-AC-2 | A report with `disposition` `agreement` and `agreedStatus` `refuted` is validated, projected to the allowlisted companion beside its paired run, and recorded as one entry with outcome `fail`. | Test |
| FR-151-AC-3 | A report with `disposition` `disagreement` (one engine `satisfied`, the other `refuted`) is validated, projected beside its zero-entry run, and yields one `unrepresented` result with symbol `<analysisKind>` and state `disagreement`, whose reason names both engines with their `status` and `outcome` verbatim; `quoin evidence record` prints the result in human and JSON output. It is not recorded as `pass`, `fail`, `skip` or `error`. | Test |
| FR-151-AC-4 | A report with `disposition` `inconclusive` (for example an engine `timeout` or `unknown`) is validated, projected to the allowlisted companion beside its paired run, and recorded as one entry with outcome `error`. | Test |
| FR-151-AC-5 | A report with `disposition` `unavailable` (an engine `missing-executable`, and separately an engine `unsupported-platform`) is validated, projected to the allowlisted companion beside its paired run, and recorded as one entry with outcome `error` and symbol `<analysisKind>`. The `unsupported-platform` input is a captured or hand-constructed v2 document that the owner's validator accepts, not a runner capture: a Linux runner reports a containment failure as `cleanup-failed`, which is `inconclusive`. | Test |
| FR-151-AC-6 | A document whose `schema` is `filament.differential-report/v1`, retired `quire.differential-report/v2`, `tl-mltl.differential-summary/v1`, `filament.differential-report/v3`, absent, or not a string is refused naming the value, and no run is written. | Test |
| FR-151-AC-7 | A v2 document with a missing required member, an undeclared extra member (at the top level and inside an engine, including the removed `pgm01Envelope` member), a wrongly typed member, and each of an unknown `disposition`, engine `status` and engine `outcome` is refused naming the member, and no run is written. | Test |
| FR-151-AC-8 | Empty input, a truncated report, non-UTF-8 bytes, a JSON array, a JSON scalar and non-JSON text are each refused, and no run is written. | Test |
| FR-151-AC-9 | A report with `agreement` and a `null` `agreedStatus`, a report with `disagreement` and a non-null `agreedStatus`, a report with `agreement` whose engine `status` differs from `agreedStatus`, and a report naming the same engine twice are each refused. | Test |
| FR-151-AC-10 | An input of `filament_analyze::MAX_REPORT_BYTES` + 1 bytes is refused with an error naming the size limit before any JSON parsing; an input of exactly `MAX_REPORT_BYTES` bytes is not refused for size (it may be refused for another reason). | Test |
| FR-151-AC-11 | Two runs over the same bytes, from different paths, working directories and environments, return identical results. A copy of a valid report whose members are reordered, or that is pretty-printed, is refused, with the same error on every run. | Test |
| FR-151-AC-12 | `--adapter differential-report`, `--tool differential-report` and `--tool filament-analyze` each select the adapter, while `--tool quire-analyze`, `--tool tl-mltl`, `--tool r2u2` and `--tool c2po` do not; the adapter appears in the adapter listing naming `filament.differential-report/v2` and not `differential-summary`. | Test |
| FR-151-AC-13 | The adapter source opens no file other than its input, spawns no process and opens no network connection, and contains no `differential-summary` reader and no schema copy; `rust/Cargo.toml` names `agent-ix/filament-analyze` as a Cargo git dependency. Runtime projection and retention are performed by the record command under FR-030, not by the adapter. | Inspection |
| FR-151-AC-14 | The adapter's accepted fixtures are reports captured unedited from `filament-analyze run-package` (one per disposition that the runner can produce; the `unsupported-platform` fixture is AC-5's). Each refusal fixture is derived from one capture by one stated change, stays canonical unless the change is the non-canonical form itself, and the refusal tests are table-driven with one row per refusal class: schema `filament.differential-report/v1`, retired `quire.differential-report/v2`, `tl-mltl.differential-summary/v1`, `filament.differential-report/v3`, schema absent, schema not a string, a required member removed, an undeclared top-level member including `pgm01Envelope` removed from the analyzer 0.2.1 contract, an undeclared engine member, a wrongly typed member, an unknown `disposition`, an unknown engine `status`, an unknown engine `outcome`, empty input, a truncated report, non-UTF-8 bytes, a JSON array, a JSON scalar, non-JSON text, `agreement` with a `null` `agreedStatus`, `disagreement` with a non-null `agreedStatus`, `agreement` with an engine `status` differing from `agreedStatus`, the same engine twice, members reordered, a pretty-printed copy, and an input of `MAX_REPORT_BYTES` + 1 bytes (synthetic padding, the only fixture that is neither a capture nor a one-change derivation). | Test |
| FR-151-AC-15 | For each accepted disposition, the retained projection has exactly the FR-151 allowlist and no run-entry identity. The exact suite/timestamp key pairs it with a run containing exactly one entry with the mapped outcome for `agreement`, `inconclusive` or `unavailable`, or zero entries for `disagreement`; the reader refuses positive qualification for any other cardinality/outcome. Its producer/engine identity and disposition fields equal the validated source report. Query, model, stdout, stderr, proof/solver output and every undeclared source member are absent from the projection. | Test |
| FR-151-AC-16 | A report that `filament_analyze::validate_report_document` accepts with a `selection` member is recorded, and its retained projection holds `selection` equal to the source member; a report without `selection` yields a projection with no `selection` member. A report that the validator refuses, including one with an invalid `selection`, writes no run and no projection. | Test |
| FR-151-AC-17 | A run marked `formal_rule` with one `formal_rule_selection` entry per selected claim retains each claim id, matching source span, QSL symbol and status; missing, duplicate, extra, or source-mismatched entries are refused without writing a run or projection. An ordinary `analysis` run with no `formal_rule_selection` remains valid. | Test |
| FR-151-AC-18 | A new report-backed run with no or unknown `run_kind`, or an `analysis` run with `formal_rule_selection`, is refused without writing a run or projection. A legacy ordinary projection with no `run_kind` is interpreted as `analysis`. | Test |

## Dependencies

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md), [FR-069](./FR-069-campaign-native-adapters.md);
  `ix://agent-ix/filament-analyze/FR-005` and `FR-009` own the report.
- **Upstream enablement**: the `filament-analyze` library builds on every quoin release target, including
  `x86_64-pc-windows-msvc` (VER-73 removes the unguarded `std::os::unix` import from its runner); VER-80 checks the
  Windows target builds before the dependency lands.
- **Downstream**: retained-evidence counting over these entries is [FR-152](./FR-152-analysis-run-entry-link-to-obligation.md) and
  [FR-153](./FR-153-analysis-result-counting-by-disposition.md), and is not part of this requirement.
