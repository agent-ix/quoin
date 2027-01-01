---
id: FR-115
title: "Evidence-backed test matrix (`matrix.build`)"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-040"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-021"
    type: "references"
  - target: "ix://agent-ix/quire-rs/FR-050"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quoin/FR-153"
    type: "references"
---

# FR-115: Evidence-backed test matrix (`matrix.build`)

## Description

`quoin-core` SHALL expose `matrix.build`, an operation beside
`assurance.build_case`, that joins the quire-rs static coverage matrix
([FR-050](ix://agent-ix/quire-rs/FR-050)-AC-47..51's `coverage_matrix`) with
the `quoin-evidence` binding graph ([FR-030](./FR-030-evidence-store.md)) and
the `quoin-auditor` `AuditReport` ([FR-032](./FR-032-evidence-auditor.md)) to
answer the question the static matrix cannot: was a criterion discharged by a
**passing run**, or only tagged?

`coverage_matrix` already computes, per criterion, one of `tagged` /
`untagged` / `tagged-by-ignored-test` / `method-without-symbol` /
`inspection-record` / `gated` — whether a
test *exists* for the obligation. It is silent on whether that test *ran and
passed*, or whether the binding backing it is *suspect*. Those two questions
are exactly what
[FR-030](./FR-030-evidence-store.md)'s binding graph and
[FR-032](./FR-032-evidence-auditor.md)'s auditor already answer per
obligation — `matrix.build` is a join, not a new check.

### Two independent axes, one row

A criterion's row carries **both** its static status (unchanged, sourced
verbatim from `coverage_matrix`) and a new **evidence status**, computed from
the binding graph and the audit report alone. The two axes answer different
questions and neither is derived from the other: a criterion can be `tagged`
and `undischarged` (a test exists, tagged, but no passing run is recorded —
the tag alone proves nothing), or `untagged` and, trivially, carry no
evidence status worth reporting beyond `no run evidence`.

### What `bound` does not say

No status says that a run is *current*. The revision that a run tested is not
compared with the present state (FR-032-AC-3, withdrawn finding), so a
requirement, a test or a program that changed after the run stays `bound` until
its suite is recorded again. `quoin matrix --help` SHALL say so, and SHALL
explain each evidence status in the words of the table below.

### The evidence-status vocabulary is closed and total

Every criterion in the population gets exactly one of:

| Status | Meaning |
|---|---|
| `bound` | A passing run backs this criterion, and the auditor found nothing wrong with it. |
| `stale` | The auditor reports `stale-evidence`: a binding names a suite with **no recorded run** at all, or its bound run failed or errored, or a monitoring session recorded a violation that is open or cannot be accepted, or a binding names a suite of monitoring sessions of which none names the criterion, or a session made the binding and its suite holds none any more ([FR-280](./FR-280-run-and-record-a-monitoring-session.md)). |
| `suspect` | The auditor distrusts the binding: `mocked-confirmation` (a stand-in for the verified behavior), `insufficient-independence` (a separation-axis violation), or `vacuous-evidence` (every bound symbol was skipped or absent from its run, or a suite of monitoring sessions has no newest session that supports the criterion, follows the one before it and has a stated rule). All three are the auditor's own "claims to exist and does not hold" class. |
| `undischarged` | No binding exists for this criterion while the store holds bindings for others, or the auditor's remaining finding kinds apply (`undischarged`, `unknown-method`, `method-conformance`, `insufficient-multiplicity`, `insufficient-mutation-score`, `unmeasured-mutation-score`, `surviving-mutant`, `combinatorial-gap`), or the criterion has an `unevaluated` entry, or it appears in none of `healthy`/`findings`/`unevaluated`. |
| `no run evidence` | The evidence store's binding graph is **empty** — no criterion in this run has ever been discharged. A graph whose tests are all withdrawn or not evaluated is not empty. |

That is all 12 `FindingKind` values this FR reads
(`quoin-finding-types::FindingKind::ALL`): `mocked-confirmation`,
`insufficient-independence`, and `vacuous-evidence` map to `suspect`;
`stale-evidence` maps to `stale`; `undischarged`, `unknown-method`,
`method-conformance`, `insufficient-multiplicity`,
`insufficient-mutation-score`, `unmeasured-mutation-score`,
`surviving-mutant` (always raised beside `insufficient-mutation-score`), and
`combinatorial-gap` map to `undischarged`. Folding `vacuous-evidence` into
`suspect` (rather than `stale`, where an earlier draft of this FR left it) is
deliberate: a stale-evidence finding does not stop the auditor's ladder, so a run
in which every symbol was skipped could otherwise carry both
`stale-evidence` and `vacuous-evidence` and render only `stale` — hiding the
vacuity behind it. Folding vacuity into
`suspect` (which outranks `stale`, below) means that case now renders
`suspect`.
The audit is not in conflict with this: it reports the first finding that disqualifies a
criterion, so a suite without a run beside one that only skipped its tests gives one
`stale-evidence` finding ([FR-032](./FR-032-evidence-auditor.md)), and the matrix lists
every finding that its input has.

`no run evidence` is a store-wide precondition, not a per-criterion finding:
it is reported for every criterion when, and only when, the binding graph is
empty, **overriding** what would otherwise be a uniform `undischarged` from
the auditor. This is deliberate (CR-001, below): it distinguishes "the
evidence pipeline has never been fed" from "this one criterion, in an
otherwise populated store, has no test." Until [Quoin#413](https://github.com/agent-ix/quoin/issues/413)
feeds the evidence store from real CI runs, every criterion in every repository
reads `no run evidence`. **That is correct**, not a defect to work around.

### `bound`'s "passing" promise depends on the auditor's failed-run check (CR-002)

`quoin-auditor`'s ladder ([FR-032](./FR-032-evidence-auditor.md)-AC-17,
**PLAT-1086**, agent-ix/quoin#647) raises `stale-evidence` when the newest
recorded run of a bound suite reports `Outcome::Fail`/`Outcome::Error` for the
bound symbol, alongside its existing `Outcome::Skip` vacuity check. A binding
minted by an earlier passing run no longer survives a later failing run of
that suite: the obligation leaves `healthy`. `AuditReport.healthy` is
therefore a guarantee that the bound run passed, and `matrix.build` keeps the
word "passing" in `bound`'s definition above with no change to this FR's
text.

### Mapping precedence

When the binding graph is non-empty, each criterion's obligation id is looked
up in the supplied `AuditReport` (`Finding.obligation` / `healthy` /
`UnevaluatedCheck.obligation` are all the same id space as the criterion's own
`id` — quire-rs's `Obligation.id: String`, unchanged by this FR):

1. **`bound`** — the id appears in `AuditReport.healthy`.
2. **`suspect`** — else, the id has a `Finding` whose `kind` is one of
   `mocked-confirmation`, `insufficient-independence`,
   `vacuous-evidence`.
3. **`stale`** — else, the id has a `Finding` whose `kind` is `stale-evidence`.
4. **`undischarged`** — else (any other `Finding` kind, an `unevaluated`
   entry, or absence from all three collections).

This order mirrors `quoin-auditor`'s own ladder (`mocked-confirmation` is asked before `unrecorded_evidence`),
which already prevents an obligation from carrying both a suspect-class and a
stale-class finding in the common case. Folding `vacuous-evidence` into `suspect` (above)
closes the one case that rung could otherwise hide.

**A contradictory `AuditReport` is refused, not resolved by precedence.**
`healthy` is constructed to be disjoint from `findings` and `unevaluated`
(`quoin-auditor`'s own `clean` computation), so a genuine audit report never
names one id in both. An id appearing in `AuditReport.healthy` **and** in any
`Finding` or `UnevaluatedCheck` for that id is a contradictory input — a
hand-edited or merged report, not one the auditor produced — and
`matrix.build` SHALL refuse the whole request rather than let precedence pick
a winner silently.

### Assembling the auditor's inputs

`quoin matrix` SHALL assemble the `AuditReport` it passes to `matrix.build`
through **the same code path `quoin evidence audit` already uses** — not a
second, parallel assembly. The mock-inspection, catalog, and independence
inputs are the identical values `quoin evidence audit` would supply for the
same working tree. Before invoking the auditor, `quoin matrix` adds the
in-memory trace associations defined by AC-26, and both commands then count the
associations by the rule of FR-030-AC-46. `quoin evidence audit` continues
to use only the persisted binding graph. No commit is resolved or supplied.

### Grouping diverges deliberately from quire's own grouping

`coverage_matrix`'s entries group criteria by their **owning document**
(a file path — FR-050-AC-48). `matrix.build` flattens every criterion across
every document into one list and re-groups by
**`quoin_assurance::requirement_of(criterion.id)`** — the same requirement-id
prefix grouping [FR-040](./FR-040-assurance-case-view.md)'s `build_case`
already uses. This is the same principle in both places: a document holding
more than one requirement's obligations must not collapse them into one
section keyed by the document that happens to hold them.

### The op is pure, like `assurance.build_case`

`matrix.build` runs nothing and reads nothing from disk or network. Its three
required inputs — the coverage matrix, the bindings, and the audit report —
are supplied whole on stdin by the caller, which already had to assemble them
(run `quire coverage`, read the store, run the auditor) to produce this call's
arguments. The caller may also supply the optional FR-153 analysis-evidence
projection described below.
`matrix.build` adds no second freshness comparison of its own: whether a binding
holds was already decided by the auditor, before
`matrix.build` ever sees the result (see "Assembling the auditor's inputs",
above, and CR-002 for the failed/errored-run check that decision now includes).

When the caller also supplies the FR-153 analysis-evidence projection,
`matrix.build` joins each selected analysis result to the exact criterion target
and preserves it beside the legacy evidence axis. Analysis results do not alter
the auditor's verdict or the existing `evidence_status`; they are a separate,
qualified-evidence view. This additive output is owned by quoin-assurance and
does not change quire-rs FR-078 or its `CoverageReport` schema.

## Inputs

- `coverage`: the quire-rs `coverage_matrix` payload as published by
  FR-050-AC-47..51 — a **bare array** of `{document, criteria[]}` entries
  (`criteria[].id`/`method`/`binders`/`status`), with no wrapping object — or
  **absent** when the module declares no `obligations:` source and the field
  is omitted entirely (FR-050-AC-51). Absent is the only zero-criteria form
  the engine emits (CR-003).
- `bindings`: the `BindingsFile` assembled by `quoin matrix` from the
  evidence store's persisted graph plus the in-memory trace associations in
  AC-26 (`{schema_version, bindings: Vec<Binding>}`), not a bare array. The
  persisted graph remains unchanged; `matrix.build` receives the complete
  per-invocation view.
- `audit`: the `quoin-auditor` `AuditReport` (`findings`, `healthy`,
  `unevaluated`, [FR-032](./FR-032-evidence-auditor.md)) computed over the
  same `bindings` and the same obligations.
- `analysis_evidence`: optional FR-153 projection containing FR-078
  `record_binders` and `evidence_results` from the same selected inventory. It
  is absent on the legacy path. Each member retains the exact FR-078 target,
  locators, cause/status and provenance used by quire-rs; `matrix.build` does
  not reconstruct or reinterpret those values.
- `implements`: optional list of the marks on production code that quire-rs found
  ([FR-062](ix://agent-ix/quire-rs/FR-062)), each `{path, symbol, trace_id, form}`
  as the engine reports it.

## Outputs

- A `MatrixOutput`: `requirements[]`, each carrying the requirement id and its
  `criteria[]` in `coverage_matrix`'s own relative order; each criterion
  carries its `id`, `method` (omitted, never `null`, when the upstream
  obligation record omits it — mirroring FR-053's own
  `skip_serializing_if` convention), verbatim `static_status`, `binders`
  and, when the input has it, `test_case_binders` (FR-115-AC-32),
  a computed `evidence_status`, and a **total** `evidence_detail`.
- `evidence_detail` is present on **every** criterion, whatever its
  `evidence_status`, and is never a "pick one" summary. It carries three
  lists, each empty (not absent) when nothing applies:
  - `findings`: every `Finding` this id carries in `audit.findings`, each
    reduced to `{kind, summary, path, line, symbol}` plus the optional typed
    `cause` (`Finding`'s own optional fields, taken verbatim; see "Typed cause
    of `stale-evidence`" below), ordered by the same bucket order the
    status mapping uses (suspect-class kinds, alphabetically among
    themselves, then `stale-evidence`, then the remaining undischarged-class
    kinds alphabetically), then by `kind` name within a tie.
  - `bindings`: every `Binding` for this id, reduced to `{suite}`, ordered by suite.
  - `unevaluated`: the `check` name of every `UnevaluatedCheck` entry for
    this id, ordered lexically.
  - An id appearing in none of `audit.healthy`/`findings`/`unevaluated` — for
    example a criterion the caller's `bindings` never mentions — carries all
    three lists empty; this is the well-defined "reported nowhere" case, not
    an error.
- **Typed cause of `stale-evidence`.** The `stale` status folds two conditions
  together, a bound suite with **no recorded run** and a bound run that
  **failed or errored**, and a consumer must not tell them apart by parsing
  `summary`. The auditor ([FR-032](./FR-032-evidence-auditor.md)) sets an
  optional typed `cause` on a `stale-evidence` `Finding`, and `matrix.build`
  copies it verbatim into the matching `evidence_detail.findings` item; it
  derives nothing from `summary`.
  - `cause` is a closed enum of exactly `missing-run` (the bound suite has no
    recorded run, a monitoring session is not accepted, or no session of a bound suite of sessions names the criterion) and `failed-run` (the suite's newest recorded run reports
    `fail` or `error` for a bound symbol, or a monitoring session recorded a
    violation that no person has closed), defined by FR-032-AC-17,
    FR-032-AC-18..19, FR-032-AC-51 and FR-032-AC-53.
  - `cause` is **omitted** (never `null`) on every `FindingKind` other than
    `stale-evidence`. A `stale-evidence` finding the auditor supplies without a
    `cause` stays without one in the output; the matrix does not infer it.
  - A `cause` value outside the enum, or a `cause` on a finding whose `kind`
    is not `stale-evidence`, is a malformed `audit`: `matrix.build` refuses the
    request as it does a contradictory one (see Behavior), rather than drop or
    repair the field.
  - If an obligation carries more than one `stale-evidence` finding, all of
    them are listed, ordered by `cause` (`failed-run` before `missing-run`, an
    absent `cause` last), then `path`, `line`, `symbol` and `summary` (bytewise,
    `line` numerically, an absent value first). The `evidence_status` is `stale`
    whatever the causes.
  - The cause is additive: it changes no `evidence_status` value, the mapping
    precedence, any `summary` text, any binding, or any verdict
    (FR-115-CON-2).
  - **Canonical-JSON compatibility change.** The `cause` key is new on the
    auditor's `Finding` JSON and on `evidence_detail.findings` items, so the
    canonical bytes of a `stale-evidence` finding differ from those before this
    change; every other finding's bytes are unchanged. Requests are
    `deny_unknown_fields`, so a reader of `audit` must accept `cause`. No
    compatibility reader or fallback is provided.
- When `analysis_evidence` is supplied, each criterion carries a total
  `analysis_evidence` list, empty when no analysis result targets that criterion.
  Each item is a tagged union: a qualified item has `status: "qualified-record"`
  and the exact FR-078 `RecordBinder` under `record_binder`; a non-qualified
  item has its exact FR-078 cause category under `status` and the complete
  matching FR-078 `EvidenceResult` under `result`. Multiple causes remain
  separate items. Items are sorted by status, record/run/entry locator, then
  detail in ASCII byte order. No result is matched by suite, symbol or digest
  alone.
- `monitoring_lost`: for each criterion and suite whose monitoring sessions lost
  something, `{obligation, suite, lost}`, where `lost` is the list of texts of
  `monitoringSeries` in the audit
  ([FR-280](./FR-280-run-and-record-a-monitoring-session.md)). It is absent when nothing
  was lost. It changes no `evidence_status`: a criterion can be `bound` now although
  the monitoring lost events before.
- `monitoring_rules`: for each criterion and each of its suites of monitoring sessions,
  `{obligation, suite, rules}`, where `rules` has the `clause`, the `digest` of the rule
  file and the `request_digest` of each version of the rule that judged a session. Quoin
  does not compare two suites, so a reader sees here that one of them has another rule.
  The text shows the same below the table. It is absent without a session, and changes no
  `evidence_status`.
- A criterion carries `images`, the image results of the input's `images` member that
  state it (FR-300). The member is omitted when there is none, and it changes no
  `evidence_status`.
- A requirement carries `implements`: the marks from the input whose id is the
  requirement or one of its criteria. The marks of the requirement come first,
  then those of each criterion in the order of `criteria`, and for one id by path
  and symbol. The member is omitted when there is no mark. A mark is not evidence:
  it changes no `static_status`, `binders` or `evidence_status`.
- `inspection_records`: the number of criteria whose `static_status` is `inspection-record`
  (FR-115-AC-43). It is omitted when there is none. The text ends with the same number and
  says that these criteria are not counted as backed.
- `reason`: present, and `requirements` empty, when the supplied `coverage`
  is absent or carries no criteria at all (mirrors `AssuranceCase.reason`,
  [FR-040](./FR-040-assurance-case-view.md)).

## Behavior

- `quoin-core` SHALL register `matrix.build` exactly as it registers
  `assurance.build_case`: an `OPERATIONS` entry, an exhaustive `dispatch()`
  match arm calling `crate::ops::matrix::build(request)`, no `Capabilities`
  (the op is pure).
- `matrix.build` SHALL enforce a byte ceiling on the whole request
  (`MAX_MATRIX_BUILD_BYTES`, refused via `CoreErrorCode::Refused` naming `op`,
  `limit_bytes`, `observed_bytes`), and SHALL reject an unrecognized field via
  `#[serde(deny_unknown_fields)]` on every request type. `coverage` is
  optional; `bindings` and `audit` are required.
- `matrix.build` SHALL refuse the whole request — `CoreErrorCode::Refused`
  (exit 2, `Outcome::Refused`), the existing code for "the request was
  understood and refused by a stated rule of the operation" — with `context`
  naming `reason: "contradictory-audit"` and the offending obligation id,
  rather than compute a status, when the supplied `audit` names one id in
  both `healthy` and a `Finding`/`UnevaluatedCheck`. This is not a new code:
  it is the same `Refused` a caller already gets from
  `MAX_MATRIX_BUILD_BYTES`, distinguished only by `context.reason`.
- `matrix.build` SHALL copy a `stale-evidence` finding's `cause` verbatim into
  the matching `evidence_detail.findings` item and SHALL NOT read `summary` to
  determine it.
- `matrix.build` SHALL refuse the whole request — `CoreErrorCode::Refused`
  with `context` naming `reason: "invalid-stale-cause"` and the offending
  obligation id — when a finding's `cause` is outside the closed enum or is
  present on a finding whose `kind` is not `stale-evidence`.
- `matrix.build` SHALL emit canonical JSON (`protocol::canonical_json`): two
  calls over byte-identical input SHALL emit byte-identical output, including
  every field of the payload, not only its exit class.
- `quoin matrix` SHALL render `MatrixOutput` as markdown (default) or JSON
  (`--json`) to stdout, and SHALL write nothing under `spec/`.
- When analysis evidence is supplied, the JSON row SHALL expose every matching
  qualified record and every non-qualified result, including its record
  locators and unmet premise.
- When analysis evidence is supplied, the text table SHALL show
  `qualified-record` for a qualified item and each non-qualified FR-078 cause
  with its detail.
- The text table SHALL NOT collapse multiple analysis causes into one unnamed
  status.
- `quoin matrix` SHALL give `matrix.build` every mark on production code that the
  engine reports for the forms the loaded modules declare.
- When a requirement has marks, the text of `quoin matrix` SHALL list them under
  its heading, before the table, after the word `Code:`. Each line SHALL name the
  id, the file and the marked symbols in that file.
- `quoin matrix` SHALL assemble its `AuditReport` input through the same
  assembly path `quoin evidence audit` uses (mock-inspection,
  catalog, and independence inputs identical for the same working tree).
- `quoin matrix` SHALL no longer launch `ix-flow` ([FR-021](./FR-021-launch-ix-flow-runs.md)).
  `quoin-cli`'s `flow::FLOWS` table SHALL drop its `("matrix", "matrix")` entry,
  and the CLI's flow-dispatch match SHALL route only `"review"` and
  `"to-plan"` through `flow::run` — `matrix` SHALL instead assemble the three
  inputs (running `quire coverage`, reading the evidence store, running the
  auditor) and call `matrix.build`.
- `quoin matrix --help` SHALL describe the computed evidence-backed view,
  replacing `help.rs`'s retained "Build or update a requirements test
  matrix" summary, which described the retired agent workflow.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-115-CON-1 | `matrix.build` SHALL perform no file, network, or subprocess I/O; every input is supplied on stdin. | Architecture | Test |
| FR-115-CON-2 | `matrix.build` SHALL NOT re-derive or override any `AuditReport` finding; it maps existing `Finding.kind` values to an evidence status and invents no new evidence-of-rot check ([FR-032](./FR-032-evidence-auditor.md) owns that, including the failed-run check PLAT-1086/CR-002 added). | Architecture | Inspection |
| FR-115-CON-3 | `quoin matrix` SHALL write nothing under `spec/`. | Architecture | Test |
| FR-115-CON-4 | `matrix.build` SHALL refuse a contradictory `AuditReport` (an id in both `healthy` and `findings`/`unevaluated`) rather than resolve it by precedence. | Architecture | Test |

- `quoin matrix` and every dossier document built from its matrix SHALL list only the requirements whose documents lie below `<repo>/spec`; an id found only in a file outside that directory, such as a requirement-shaped file under `skills/` or `tests/fixtures/`, SHALL NOT appear as a requirement.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-115-AC-1 | `matrix.build` is registered in `quoin-core`'s `OPERATIONS` list and dispatched by an exhaustive `match` arm identically in shape to `assurance.build_case`'s (no capabilities), covered by the existing `the_operations_const_is_every_operation_dispatch_routes` drift test. | Test |
| FR-115-AC-2 | The request is a `#[serde(deny_unknown_fields)]` struct carrying optional `coverage` and optional FR-153 `analysis_evidence`, and required `bindings` (the persisted `BindingsFile` shape) and `audit`; a request missing `bindings` or `audit`, or carrying an unrecognized field, is refused with `CoreErrorCode::BadRequest` naming `op`; a request over `MAX_MATRIX_BUILD_BYTES` is refused with `CoreErrorCode::Refused` naming `op`, `limit_bytes`, `observed_bytes`. | Test |
| FR-115-AC-3 | When `bindings.bindings` is empty and `audit.unbackedTests` is absent or empty, every criterion's `evidence_status` is `no run evidence`, regardless of what `audit` contains; `evidence_detail` is still computed per AC-9 and is not suppressed by this override. | Test |
| FR-115-AC-4 | When `bindings.bindings` is non-empty: a criterion whose id is in `audit.healthy` is `bound`; else a criterion with a `mocked-confirmation`, `insufficient-independence`, or `vacuous-evidence` finding is `suspect`; else a criterion with a `stale-evidence` finding is `stale`; else (any other finding kind, an `unevaluated` entry, or absence from `healthy`/`findings`/`unevaluated`) is `undischarged`. | Test |
| FR-115-AC-5 | An `audit` naming one obligation id in both `healthy` and a `Finding` or `UnevaluatedCheck` refuses the whole `matrix.build` call with `CoreErrorCode::Refused` (exit 2), `context` carrying `reason: "contradictory-audit"` and the offending id; no partial `MatrixOutput` is emitted. | Test |
| FR-115-AC-6 | A fixture evidence store holding one passing binding **with a mock inspection recorded** (so its obligation reaches `healthy` rather than an `unevaluated` entry), one binding whose suite has no recorded run (`stale-evidence`), and one criterion with zero bindings (while the store holds the other two) yields three distinct `evidence_status` values (`bound`, `stale`, `undischarged`) in one `matrix.build` call. | Test |
| FR-115-AC-7 | Each criterion's `static_status` and `binders` are copied verbatim from the supplied `coverage_matrix` criterion, unmodified by evidence computation; a criterion's `evidence_status` never influences its `static_status` or vice versa. A criterion whose upstream obligation record omits `method` renders with `method` omitted, never `null`. | Test |
| FR-115-AC-8 | `requirements[]` groups criteria by `quoin_assurance::requirement_of(criterion.id)`, not by `coverage_matrix`'s own document grouping; a fixture document holding obligations from two requirement-id prefixes yields two `requirements[]` entries, not one. Requirements are ordered by requirement id (ASCII byte order); criteria within a requirement retain `coverage_matrix`'s own relative order. | Test |
| FR-115-AC-9 | `evidence_detail` is total: for every criterion it carries `findings` (every `Finding` for that id, ordered suspect-class-then-`stale-evidence`-then-remaining-undischarged-class kinds, alphabetically by kind name within each group), `bindings` (every `Binding` for that id as `{suite}`, ordered by suite), and `unevaluated` (every matching `UnevaluatedCheck.check` name, ordered lexically) — each an empty list, never an absent key, when nothing applies. A fixture exercising all three non-empty, and a criterion appearing in none of `healthy`/`findings`/`unevaluated`/`bindings` (all three lists empty), are both covered by one test. | Test |
| FR-115-AC-10 | Two `matrix.build` calls over byte-identical canonical JSON input emit byte-identical canonical JSON **output** (the full payload, compared byte for byte — not only exit class or diagnostic code), covered by a `quoin-core` protocol test (`tc_NNN_matrix_boundary.rs`) built on the same fixture-corpus pattern as `tc_447_assurance_boundary.rs`. | Test |
| FR-115-AC-11 | `quoin matrix` renders `MatrixOutput` as a markdown table (`Requirement`/`Criterion`/`Method`/`Static Status`/`Evidence Status`/`Detail`, grouped under a `##` heading per requirement in requirement-id order) by default, and as the canonical `MatrixOutput` JSON under `--json`; a `coverage` that is absent or carries no criteria renders the `reason` string (never an empty table), and `quoin matrix` exits 0 on that empty population. `quoin matrix` has no `--strict` flag of its own: it is a read-only view, and the gates over the same two data sources already exist elsewhere — `quire matrix --strict` (quire-cli FR-026 §G/AC-10) gates the static axis (`quire coverage --strict` gates a *different* report, the unbacked/status-lie/untracked-symbol one, not `coverage_matrix`), and `quoin evidence audit --strict` gates the evidence axis (FR-032's own `--strict`-gated exit; `quoin-cli-support/src/evidence/audit.rs`'s `Outcome::Partial` arm fires when `arguments.get_flag("strict")`, and also when a class policy given by `--class-policy` sets `gate: true` and a finding it caused remains, FR-160). This command adds no third gate. | Test |
| FR-115-AC-12 | Running `quoin matrix` against a fixture repository leaves the fixture's `spec/` directory byte-for-byte unchanged (directory listing and every file's bytes diffed before/after). | Test |
| FR-115-AC-13 | `quoin-cli`'s `flow::FLOWS` no longer maps `"matrix"`; the CLI's flow-dispatch match routes only `"review"` and `"to-plan"` through `flow::run`; invoking `quoin matrix` never spawns `ix-flow`. | Test |
| FR-115-AC-14 | `quoin matrix` resolves the mock-inspection/catalog/independence inputs through the identical assembly path `quoin evidence audit` uses for the same working tree. Withdrawn: refusal when HEAD cannot be resolved; no commit is resolved or supplied. | Test |
| FR-115-AC-15 | `quoin matrix --help` (and the retained CLI help surface, `help.rs`) describes the deterministic evidence-backed render, not the retired "Build or update a requirements test matrix" agent-workflow summary. | Test |
| FR-115-AC-16 | With FR-153 analysis evidence supplied, each Analysis criterion receives only result items whose exact FR-078 target matches its identity; qualified claims appear as `qualified-record`, and every non-qualified cause retains its exact category, locator and unmet-premise detail. JSON and text show the same complete item set; no item is joined by suite, symbol or digest alone, and the legacy auditor-derived `evidence_status` is unchanged. | Test |
| FR-115-AC-17 | An `audit` whose `stale-evidence` finding carries `cause` `missing-run` yields an `evidence_detail.findings` item with `cause` `missing-run` and `evidence_status` `stale`. | Test |
| FR-115-AC-18 | An `audit` whose `stale-evidence` finding carries `cause` `failed-run` yields an `evidence_detail.findings` item with `cause` `failed-run` and `evidence_status` `stale`. | Test |
| FR-115-AC-19 | A criterion in `audit.healthy`, with its mock inspection recorded, is `bound` and carries no `stale-evidence` finding and no `cause`. | Test |
| FR-115-AC-20 | A criterion whose bound symbol passed but whose suite has no mock-inspection record is `undischarged` through its `unevaluated` entry (not `bound`), and carries no `stale-evidence` finding and no `cause`. | Test |
| FR-115-AC-21 | An `evidence_detail.findings` item whose `kind` is not `stale-evidence` has no `cause` key in the JSON output, not `null` and not empty. | Test |
| FR-115-AC-22 | An `audit` finding of kind `stale-evidence` with `cause` outside `missing-run`/`failed-run` is refused with `Refused` and `context.reason` `invalid-stale-cause` naming the obligation id. | Test |
| FR-115-AC-23 | An `audit` finding of a kind other than `stale-evidence` that carries a `cause` is refused with `Refused` and `context.reason` `invalid-stale-cause` naming the obligation id. | Test |
| FR-115-AC-24 | An obligation with a `missing-run` and a `failed-run` `stale-evidence` finding lists both in `evidence_detail.findings`, `failed-run` first, whatever order `audit.findings` supplies them, and is `stale`. | Test |
| FR-115-AC-25 | Two `matrix.build` calls over one fixture that differ only in whether the `stale-evidence` findings carry `cause` produce identical `evidence_status` values, `summary` text, `bindings` lists and `unevaluated` lists. | Test |
| FR-115-AC-26 | `quoin matrix` adds an in-memory binding for each `traceId` on the results of the latest retained run that did not pass and that names an id in the selected coverage population, merging symbols into an existing `(obligation, suite)` binding while preserving its lineage. A binding that names no test, such as one of a clean scan, takes no symbols and stands beside the added one. An added entry has no stored origin, so FR-030-AC-46 counts it only while its test carries the tag, keeps it when it failed, and otherwise lists it as not evaluated; an entry whose test is already in the binding follows the stored origin. Unknown trace ids are ignored; no binding or run record is written or changed. A passing result adds none, and neither does a monitoring session: a pass binds through the persisted graph, the only one `quoin evidence audit` reads, so a run record edited from `fail` to `pass` leaves its criterion unbound in both. | Test |
| FR-115-AC-27 | `matrix.build` accepts requests up to its documented hard ceiling below the core transport ceiling. `quoin matrix` defaults to 64 MiB, checks the serialized request before invoking the core, and accepts a positive `--max-request-bytes` override (which takes precedence over `quoin.matrix_max_request_bytes`); matrix-backed Dossier sources use the same configured limit. An over-limit refusal names the observed size and selected limit, gives the config key and repeatable `--module` scoped alternative, and mentions `--max-request-bytes` only when the invoking command provides that flag. Help documents the default, hard ceiling, override and config key. Hand-written sizes immediately below and above a limit respectively pass and refuse; an override raises the selected limit. | Test |
| FR-115-AC-28 | Before matrix assembly, `quoin matrix` writes one concise progress line to stderr so a long run is distinguishable from a hang; the matrix payload remains on stdout unchanged. | Test |
| FR-115-AC-29 | Over a repository holding requirement-typed documents under `skills/`, `docs/` and `tests/fixtures/` as well as under `spec/`, `quoin matrix --json` lists only the requirements of the documents under `spec/`. | Test |
| FR-115-AC-30 | The text of `quoin matrix` shows `bound by <suite> (run <timestamp>)` with the timestamp of the newest run that holds a counted test, without a verdict on its age and without a revision; a binding without such a run shows the suite only. | Test |
| FR-115-AC-31 | The detail text of a criterion names suite, test and reason of every stored test that is withdrawn, not evaluated or kept only because it failed, also when the criterion is `bound`. The JSON output has no member for them: the summary of an `undischarged` finding names a withdrawn test, and `unevaluated` holds `test-origin`. | Test |
| FR-115-AC-32 | Each criterion of `quoin matrix --json` has the member `test_case_binders`: the tests that carry the id of a test case which the criterion's row names (FR-030-AC-50), in the shape of `binders`, and an empty list when there is none. `matrix.build` copies the member verbatim and omits it when its input does not have it. `binders` and `static_status` do not depend on it. | Test |
| FR-115-AC-33 | The outcome counts and the run that `quoin matrix` states for a binding are those of the results that belong to the bound tests (FR-030-AC-57). A result of a test of the same name in another file is not counted and selects no run, and neither does a pass or a skip that does not say which of several tests ran. When a result states the criterion and the recording did not bind its test, only the results that state the criterion count: with a skip that states it and a pass that does not, `quoin matrix` and `quoin evidence audit` both leave the criterion undischarged. | Test |
| FR-115-AC-34 | For a criterion whose monitoring sessions lost events and are in a good state again, `quoin matrix` shows `bound`, names the hole with its numbers and times below the table, and has it in `monitoring_lost`. For a pause, and for a store without a loss, the member and its lines are absent. | Test |
| FR-115-AC-35 | For a criterion with two suites of monitoring sessions under two rules, `quoin matrix` names the clause and both digests of each suite below the table, and has them in `monitoring_rules`, also while the criterion is not `bound`. After a stated change of the rule both versions are there. Without a session the member and the lines are absent and the output is as before. | Test |
| FR-115-AC-36 | `matrix.build` puts each mark of its `implements` input under the requirement whose id, or one of whose criteria, the mark names, in the order the Outputs section states, and leaves out a mark that names neither. The text lists one line for each id and file with the symbols of that file. Without a mark, the JSON has no `implements` member and the text has no `Code:` list. The criteria are the same with and without marks. | Test |
| FR-115-AC-37 | Over a module that declares C and C++ `implements` comment forms, `quoin matrix` names, as text and as JSON, the file of a marked C function, of a C++ method marked in its class body and of one marked outside it as the code of the requirement. A file that names the same id only in an ordinary comment is not named, and no criterion counts as tagged. | Test |
| FR-115-AC-38 | Over the same module, `quoin matrix --json` names the file and the typedef name of a marked unnamed `typedef struct`, `union` and `enum`, in a C file and in a C++ file. | Test |
| FR-115-AC-39 | On the default modules, `quoin matrix` names a C function and a C++ method marked `IX_IMPLEMENTS("<id>");` as the code of the criterion, and a C test and a C++ test marked `IX_TRACE("<id>", ...);` as its tests. A comment that names a criterion id, also in the form `// trace:` or `// implements:`, names no code and tags no test. | Test |
| FR-115-AC-40 | On the default modules, `quoin matrix` names a C# type and method marked `[Implements("<id>")]` as the code of the criterion, and a C# test method marked `[Trace("<id>")]` as its test. The same id in a comment counts as neither. | Test |
| FR-115-AC-41 | On the default modules, `quoin matrix` names a Java type and method marked `@Implements("<id>")` as the code of the criterion, and a Java test method marked `@Trace("<id>")` as its test. The same id in a comment counts as neither. | Test |
| FR-115-AC-42 | On the default modules, `quoin matrix` names a Go type and method marked `//ix:implements <id>` as the code of the criterion, and a Go test that calls `ixtrace.Verifies` with the id as its test. A comment that only names an id counts as neither. | Test |
| FR-115-AC-43 | When the matrix has criteria whose `static_status` is `inspection-record`, `matrix.build` gives their number in the member `inspection_records`, and the text of `quoin matrix` states that number and that a record is not backing. Without one, the JSON has no `inspection_records` member and the text has no such line. A record changes no `evidence_status`: the criterion is never `bound` because of it. | Test |
| FR-115-AC-44 | Over a module that declares a metric-row obligation source, `quoin matrix` shows the criterion of an `NFR` and a metric row `NFR-nnn-M-n`, each named by a passing row of an `Inspections` document, as `inspection-record`, and reports no dangling reference. | Test |
| FR-115-AC-45 | A criterion that only tests running under some condition back (quire-rs FR-050-AC-88), such as a Rust test under an undecided `cfg`, has the status `gated`, which `quire.coverage` and `quoin matrix` carry verbatim; each such binder has `gated: true`, a member that is absent otherwise. A gated test backs its criterion: it is matched to run evidence as any other test is. | Test |
| FR-115-AC-46 | `quoin matrix --help` names the five evidence statuses with their meaning, says that the revision of a run is not compared with the present state, and does not promise a current run. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) (the binding graph),
  [FR-032](./FR-032-evidence-auditor.md) (the audit report, including the
  failed/errored latest-run check PLAT-1086/CR-002 added, and the typed
  `stale-evidence` `cause` of FR-032-AC-18..21),
  [FR-040](./FR-040-assurance-case-view.md) (`requirement_of`, the grouping
  and `reason`-on-empty conventions this FR reuses), quire-rs
  [FR-050](ix://agent-ix/quire-rs/FR-050)-AC-47..51 (`coverage_matrix`, and
  its own repin into quoin — see CR-001) and
  [FR-062](ix://agent-ix/quire-rs/FR-062) (the marks on production code).
- **Downstream**: [FR-021](./FR-021-launch-ix-flow-runs.md), narrowed by this
  FR to `review` and `to-plan` only (see its own CR note);
  [FR-167](ix://agent-ix/dossier/FR-167), which projects
  `evidence_detail.findings`, `cause` included, into `open_findings`.

> **CR note (PLAT-2544, 2026-12-22):** The outcome counts of a binding included results
> of a test of the same name in another file. FR-115-AC-33 is new.
>
> **CR note (PLAT-2832, 2026-12-22):** FR-115-AC-36 and FR-115-AC-37 are new: the
> matrix names the code of a requirement. Before, it named tests only, in every
> language.
>
> **CR note (PLAT-2832, 2026-12-23):** FR-115-AC-38 is new. The engine names an unnamed
> `typedef` struct, union or enum after its typedef; before, a mark above one named no code.

> **CR note (PLAT-2996, 2026-12-24):** FR-115-AC-40 is new: Quoin reads C#, and the default
> `spec-artifacts-process` declares its two attribute marks.

> **CR note (PLAT-2995, 2026-12-24):** FR-115-AC-41 is new: the default `spec-artifacts-process`
> declares the two Java annotation marks.

> **CR note (PLAT-2650, 2026-12-24):** FR-115-AC-42 is new: the default `spec-artifacts-process`
> declares the Go call and directive marks.

> **CR note (PLAT-2994, 2026-12-23):** FR-115-AC-39 is new. The C and C++ forms of the default
> `spec-artifacts-process` are macro marks in code; its comment forms are removed.

> **CR note (PLAT-2525, 2026-12-22):** FR-115-AC-32 is new: the matrix also names the
> tests that carry the id of a test case. FR-115-AC-3 and FR-115-AC-26 follow the
> shared rule of FR-030-AC-46. FR-115-AC-30 and FR-115-AC-31 are new.

> **CR note (PLAT-3200, 2026-12-24):** `quoin matrix` added a binding for a passing result of a
> stored run, so it read covered where `evidence audit` did not. FR-115-AC-26 now adds one only
> for a result that did not pass.

> **CR-001 (2026-09-27, PLAT-1080):** quoin depends on quire-rs by git revision in `Cargo.toml`
> — not a vendored copy — whose
> `CoverageReport` carries `obligations: Vec<Obligation>` and
> `criteria: Vec<CriteriaCounts>` (per-document property-shape counts) but no
> `coverage_matrix` field and no per-criterion `binders`/`status`.
> `coverage_matrix` is [quire-rs#494](https://github.com/agent-ix/quire-rs/issues/494)'s
> `CoverageMatrix` implementation (quire-rs's own `PLAT-1077`, tracked in that
> repository, not this one) — a distinct piece of engine work this FR depends
> on but does not own. **The quoin-side repin** that brings a quire-rs
> revision carrying `coverage_matrix` into this repository's `Cargo.toml` is
> part of **this ticket's own implementation** (PLAT-1080), not a separate
> blocking ticket: once quire-rs#494 lands upstream, repinning
> `quoin-quire`'s `quire-rs` dependency is ordinary implementation work for
> whoever builds `matrix.build`. This FR is written against the target
> contract FR-050-AC-47..51 states; no interim shape is authorized —
> implementing against `obligations` alone and calling it `coverage_matrix`
> would be exactly the kind of compatibility layer this program exists to
> avoid building twice.
>
> **CR-002 (2026-09-27, PLAT-1080):** `bound`'s "passing run" promise
> outran what `AuditReport.healthy` guaranteed — see "`bound`'s 'passing'
> promise depends on the auditor's failed-run check" above. The gap was
> `quoin-auditor`'s. **Resolved by PLAT-1086 (agent-ix/quoin#647):** the
> ladder now raises `stale-evidence` on a failed or errored latest run, with
> no change to this FR's own text — `matrix.build` still reads `healthy`
> verbatim (CON-2).
>
> **CR-003 (2026-09-28, PLAT-1080):** the wire shape of `coverage`, measured
> at the linked quire-rs rather than assumed. `CoverageReport.
> coverage_matrix` is `Vec<CoverageMatrixRequirement>` with
> `skip_serializing_if = "Vec::is_empty"`: it serializes as a bare array of
> `{document, criteria[]}` entries and is omitted entirely when empty. There
> is no `{requirements: [...]}` wrapper and no present-but-empty form, so the
> earlier "`coverage_matrix.requirements[]`" spelling in this FR described a
> shape the engine never emits; the Inputs and grouping text now name the
> real one. `quoin-core`'s `quire.coverage` carries the field under the same
> rule (omitted when empty), and `quoin matrix` forwards the absence to
> `matrix.build`, which renders `reason`. AC-11's "absent or carries no
> criteria" is unchanged: `matrix.build` renders `reason` whenever the
> flattened criterion population is empty, which the absent form always is.

> **CR-004 (PLAT-1529):** [FR-165](./FR-165-matrix-design-column.md) adds the design column and supersedes
> three statements here. (1) Inputs: `coverage` is the quire-rs `design_matrix` payload, so the request type
> under `deny_unknown_fields` (AC-2) accepts the entry keys `id`, `repo`, `criticality`, `carried` (when declared) and `design` and the criterion key
> `design_elements`. (2) Behavior: `quoin matrix` assembles `coverage` by calling `quire.design_matrix`, not
> by running `quire coverage`. (3) Outputs: with entries that have no criteria, `reason` and a non-empty
> `requirements` can coexist. Everything else here is unchanged.

> **CR note (PLAT-3550, 2026-12-30):** FR-115-AC-46 is new. The captured help page of the retired
> shell said that `stale` covers a run behind HEAD and that `bound` is a current run. That finding was
> withdrawn (FR-032-AC-3), and the current help explained no status. The behavior is unchanged.
