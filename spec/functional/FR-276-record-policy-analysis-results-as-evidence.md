---
id: FR-276
title: "Record policy-analysis result questions as Quoin run evidence"
type: FR
relationships:
  - target: "ix://agent-ix/engineering-assurance/FR-115"
    type: depends_on
---

# FR-276: Record policy-analysis result questions as Quoin run evidence

## Description

Quoin SHALL provide an explicitly selected `cedar-analysis` run adapter that
validates the versioned result document and maps each aggregate question
verdict to existing run evidence without re-running or re-interpreting Cedar.

## Inputs

- One `authorization-policy-analysis-result/v1` JSON document emitted by
  Engineering Assurance FR-115.
- Existing Quoin recording inputs: suite, exact versioned tool identity
  `cedar <semver>`, explicit adapter name `cedar-analysis`, result
  file, and timestamp.

## Outputs

- At most one `RunEntry` per represented aggregate question, using existing
  `Outcome`, `AdapterResult`, and evidence store types.
- The complete canonical `authorization-policy-analysis-result/v1` document
  retained beside the `RunRecord` at
  `spec/evidence/analysis-reports/<SUITE-N>/<timestamp>.json` under FR-030.
  This durable source preserves all six exact verdict distinctions;
  `RunRecord` alone cannot distinguish its three `Error` outcomes.
- A typed refusal for malformed JSON, unsupported schema, unknown verdict or
  kind, empty question array, or invalid field shape.

## Behavior

- The recorder requires explicit `--adapter cedar-analysis` and
  `--tool 'cedar <semver>'`, with the semantic version exactly matching
  `cedar_version` and `analysis_feature` exactly `analyze`. The command layer validates the adapter and exact parsed
  tool id before registry dispatch because `RunAdapter.parse` receives result
  bytes only. The tool id is exactly `cedar`; case variants, prefix/suffix
  matches and aliases such as `cedar-analysis` or `engineering-assurance` are
  refused. Explicit adapter selection does not bypass the exact tool check.
  Bare `--tool cedar` is refused under FR-030.
- The adapter accepts only schema
  `authorization-policy-analysis-result/v1`, with its closed shape validated
  against the JSON Schema generated from Engineering Assurance's TypeSpec and
  embedded in the released binary. Recording validates input bytes only; it reads no
  schema file or network resource and remains offline.
- The adapter validates every child step and stable caller step id but emits at most one
  `RunEntry` for each aggregate question. It maps only the top-level `verdict`
  to an outcome; it does not emit separate entries for the primitive steps or
  independently reinterpret Cedar. It validates cross-field consistency of
  the aggregate question verdict/classification against the ordered child
  verdicts as specified in FR-115, refusing contradictions.
- It SHALL not run Cedar, parse Cedar policy source, verify the solver's
  verdict, derive a digest, or copy counterexample text into a run entry.
- Each aggregate question maps as follows: `holds` to `Pass`;
  `does_not_hold` to `Fail`; `analysis_failed`, `unavailable`, and `timed_out`
  to `Error`; `unrecognized_output` to one `UnrepresentedResult` with its
  state verbatim. No entry is emitted for an unrepresented result.
- Each represented entry uses `symbol: cedar:<question id>` and the question's
  authored `traces` as `traceIds`. Counterexamples remain only in the retained
  result document. A question with no trace ids stays untraced and does not
  satisfy or discharge any requirement.
- In one recorded result, a criterion is bound only if every question of that
  result that names it holds. A question with another verdict,
  `unrecognized_output` included, that names the same criterion, by its own id
  or by a test case id that stands for it, prevents the binding. The run
  entries do not change. This rule is this adapter's; FR-030's rule for other
  entries stays as it is.
- The entry of a `holds` states what the proof covers in the entry's existing
  `config` map, as FR-030 does for other inputs that limit a result. An entry
  with another verdict has no `config`. The texts SHALL be true for every
  question set, one written by hand included.
  - `config.holds_scope`, for every question kind: `Covers only requests and
    entities that conform to the supplied schema. It says nothing about a
    service that does not validate against that schema.`
  - `config.holds_meaning` for `never_permits`: `In this environment, no request
    is permitted by both the application policy and the question's own policy.
    For a set written by quoin policy-analysis generate, this means that the
    role alone gives no access to a person who holds none of the granting roles
    separately.`
  - `config.holds_meaning` for `action_closed`: `In this environment, the
    application policy permits no request.`
  - `config.holds_meaning` for `change_impact`: `In this environment, the later
    policy permits no request that the earlier policy does not permit. It does
    not say that the earlier policy is correct.`
- The result's `cedar_version` must match the exact semantic version in
  `--tool cedar <semver>`. Before publish and on reopen, the store requires
  every represented run entry's `traceIds` to equal its question's `traces`;
  any release or trace mismatch is a typed pair-integrity refusal.
- For a `change_impact` question, the result carries the selected nullable
  `trace_binding` from Engineering Assurance FR-115 beside its `traces`. The
  binding is either `null` or the closed object
  `{principal_type, action, resource_type, trace_ids}`. Before publish and on
  reopen, the adapter checks from the result bytes that a non-null binding's
  tuple equals the question's `request_env` and its sorted `trace_ids` equal
  the question's sorted `traces`; `null` requires empty `traces`. A mismatch
  is a typed pair-integrity refusal. Ordinary question kinds must not contain
  `trace_binding`. This check reads no policy source or object state.
- For ordinary questions, traces come only from the exact question-specific
  binding emitted by FR-275. For a `change_impact` question, Engineering
  Assurance selects at most one entry from the input question set's
  `change_impact_bindings` and emits it as the result's nullable
  `trace_binding`, as FR-115 and FR-116 specify. The adapter validates and
  preserves those supplied result traces and binding; it never derives a union
  from other question kinds, policy-wide traces, or source object state, or
  copies traces to unrelated questions.
- An empty `questions` array is refused; missing questions SHALL not be
  treated as an empty passing run.
- Duplicate aggregate question ids or child step ids are refused before any
  run or companion document is written. Duplicate detection is a semantic
  reader check, not a claim made by JSON Schema `uniqueItems`.
- A missing or wrong `schema` value is a typed refusal whose diagnostic names
  the schema field and supplied value. An unknown per-question verdict is a
  typed refusal naming that question id and supplied verdict. Diagnostics name
  the first invalid JSON pointer and no run, companion or binding is written.
- If `--discharges` is supplied, the command returns typed refusal
  `discharges_not_supported` naming `cedar-analysis`; it adds no trace id and
  writes no run or companion.
- On acceptance, the command records the run and complete canonical source
  result as one FR-030 immutable companion/run pair. Reopening the exact
  suite/timestamp key validates the companion and recovers each original
  verdict, including `unrecognized_output`; it does not reconstruct the
  distinction from the RunRecord or immediate `unrepresented` response.
- A reader can list every recorded policy analysis of a store: one entry per
  suite and timestamp for which a run or a companion exists, sorted by suite,
  then by the instant that the timestamp names. An entry holds the checked pair,
  or the error that stopped it, so one broken pair does not hide the others. If
  one member cannot be read, the readable one decides whether the key is a
  policy analysis. A companion that cannot be read and has no run is an entry
  whose error says that its kind could not be determined. A run that cannot be
  read, when nothing identifies a policy analysis, is no entry.
- The `tool` of a run that can be read decides whether the run is a policy
  analysis; the companion does not. The companion of a policy analysis is not a
  `quoin.analysis-report-projection/v1` projection of a differential report.
  Analysis qualification reads the run as a run without a projection, so the
  criterion is not qualified by it and no conflict is reported.
- A damaged pair SHALL never make anything look better. In the qualification of
  the retained runs:
  - A run that can be read counts, whatever is wrong with its companion. A
    failing run stays the latest word of its suite when its companion is lost.
  - A run that is missing or cannot be read, and whose companion says that it
    is a policy analysis, could have failed. It is left out together with every
    earlier run of the same suite, so no older pass takes its place. Later runs
    of the suite still count. If its file name spells no time, no run of the
    suite counts.
  - Every other run record, and every companion of another tool's run, that
    cannot be read stops the qualification.
- `quoin matrix` and `quoin formal-rules coverage` name every damaged pair on
  stderr with code `damaged-policy-analysis`, its suite, its timestamp and the
  refusal, and say when earlier runs are left out. The library returns these
  diagnostics and prints nothing.
- Quoin's part of the handoff ends at the stored pair and its readers. The
  entries and the reopened result carry each question id, its verdict and its
  exact authored trace ids, also for a failed question whose trace has no
  passing binding. The display is `dossier assurance`: Dossier FR-153-AC-13 to
  FR-153-AC-16 own it. No removed `quoin assurance` command is part of this
  contract.
- The recording command is
  `quoin evidence record --suite <suite> --tool 'cedar 4.14.1' --adapter
  cedar-analysis --results <file> [--timestamp <timestamp>]` for the measured
  profile. A different selected Cedar release is recorded exactly in both
  `--tool` and `cedar_version`; `analysis_feature` remains `analyze`, and the
  tool id and adapter id stay fixed.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-276-AC-1 | A result with one `holds` and one `does_not_hold` question yields `Pass` and `Fail` entries with exact `cedar:<id>` symbols and authored trace ids. | Test |
| FR-276-AC-2 | `analysis_failed`, `unavailable`, and `timed_out` each map to `Error`; none may map to `Pass`. | Test |
| FR-276-AC-3 | `unrecognized_output` is preserved verbatim in `unrepresented` and emits no run entry. | Test |
| FR-276-AC-4 | Missing/wrong schema, truncated JSON, empty questions, unknown kind/verdict, missing field, or unknown property returns typed refusal and writes no evidence. | Test |
| FR-276-AC-5 | Recording a mixed result stores a failing entry for `does_not_hold` and a passing entry for `holds`, each with its exact authored question traces; a failure whose trace has no passing binding is stored with its question and trace ids. Dossier FR-153-AC-13 to FR-153-AC-16 own the display. | Test |
| FR-276-AC-6 | `quoin evidence record --help` lists `cedar-analysis` with its summary; omitting `--adapter`, using bare `--tool cedar`, using `cedar@4.14.1`, a mismatched semantic version, a tool id other than exact `cedar`, or explicit selection with another adapter refuses before dispatch. Prefix/suffix tool names never select Cedar analysis. Only `--tool 'cedar 4.14.1'` passes for the measured result. | Test |
| FR-276-AC-7 | A valid change-impact aggregate with multiple child steps creates one entry for the aggregate `cedar:<question id>` only; `holds` classifications `unchanged`/`narrowed` pass and `does_not_hold` classifications `widened`/`widened_and_narrowed` fail. | Test |
| FR-276-AC-8 | A child step with malformed shape or missing stable caller step id causes typed refusal and writes no evidence; child verdicts are never recorded as independent requirements. | Test |
| FR-276-AC-9 | The six verdicts `holds`, `does_not_hold`, `analysis_failed`, `unavailable`, `timed_out`, and `unrecognized_output` are recorded, the store is reopened, and the retained source result still distinguishes all six while RunEntry outcomes map only as specified. | Test |
| FR-276-AC-10 | Duplicate question ids with mixed `holds`/`does_not_hold` verdicts, duplicate child ids, wrong/missing schema, and unknown verdicts each produce a located typed refusal before any run, companion or binding is written. | Test |
| FR-276-AC-11 | `--discharges FR-001-AC-1` returns `discharges_not_supported`, names `cedar-analysis`, and writes no evidence. | Test |
| FR-276-AC-12 | A same-policy pair has one question-specific binding to a criterion and mixed `holds`/`does_not_hold` results; only the explicitly bound question has that trace id and only its passing entry can bind it. | Test |
| FR-276-AC-13 | After a mixed result is recorded and reopened, the reader returns the passing and failing entries and the complete source result, including a failure-only trace without a prior binding. Dossier FR-153-AC-13 to FR-153-AC-16 own the display. | Test |
| FR-276-AC-14 | A result whose aggregate verdict or `change_impact` classification contradicts its ordered child verdicts is refused at intake before any run, companion or binding is written. | Test |
| FR-276-AC-15 | After a valid pair is recorded, reopening refuses analysis qualification if the companion's question verdict, authored traces, or Cedar release no longer matches its stored run entries and immutable tool identity; this check is distinct from occupied-key replay refusal. | Test |
| FR-276-AC-16 | Intake refuses a change-impact result before any write when a non-null `trace_binding` tuple differs from `request_env`, its sorted ids differ from `traces`, or a null binding accompanies non-empty `traces`. This test uses the result's output field `trace_binding`, not the question-set input field `change_impact_bindings`. | Test |
| FR-276-AC-17 | Reopening a preseeded stored pair with a change-impact result whose `trace_binding` tuple or trace ids disagree with its `request_env` or `traces` returns a located pair-integrity refusal before analysis qualification; it does not consult the question-set input or object source. | Test |
| FR-276-AC-18 | A valid change-impact result with non-null `trace_binding` exactly matching `request_env` and `traces` is recorded as one aggregate entry with those exact trace ids; reopening the suite/timestamp pair preserves the same binding, trace ids, and aggregate verdict and qualifies without rereading the input question set. | Test |
| FR-276-AC-19 | The stored entry of each question that `holds` carries `config.holds_scope` and the `config.holds_meaning` of its kind, `never_permits`, `action_closed` or `change_impact`, with the exact documented text; an entry that does not hold carries neither. | Test |
| FR-276-AC-20 | A criterion named by one question that `holds` and by another whose verdict is `does_not_hold`, `analysis_failed`, `unavailable`, `timed_out` or `unrecognized_output` is not bound, also when the other question names it by a test case id. When both hold, it is bound. The run entries are the same as without the rule. | Test |
| FR-276-AC-21 | Listing a store returns its policy analyses sorted by suite, then by the instant of the timestamp, so `...00Z` comes before `...00.5Z`. A pair with one missing, unreadable or disagreeing member is an entry with its error when a readable member identifies it. An unreadable companion without a run is an entry whose error says that the kind could not be determined. An unreadable run that nothing identifies, and another analysis, are no entries. | Test |
| FR-276-AC-22 | A suite has a pass and a later failing policy analysis. With the companion of the failing run deleted, the criterion reads exactly as before. With the failing run missing or unreadable, no run of the suite up to it counts and the criterion is not evaluated; a later valid run counts. A run of another tool counts also when its companion is a policy-analysis result. An unreadable run record that its companion does not identify as a policy analysis stops the qualification. | Test |
| FR-276-AC-23 | A valid policy-analysis pair whose question holds and names a criterion verified by Analysis gives that criterion the same analysis evidence as a run with the same entries and no projection: no conflict, and not qualified. A differential-report projection that does not match its run still reports the conflict. | Test |
| FR-276-AC-24 | `quoin matrix` and `quoin formal-rules coverage` name each damaged pair on stderr with its suite, timestamp and refusal, and still answer on stdout. | Test |

## Dependencies

- **Upstream**: Engineering Assurance FR-115 defines the result protocol;
  FR-275 defines generated question ids and traces.
- **Downstream**: Policy change-impact results from Engineering Assurance
  FR-116 flow through this adapter. Dossier FR-153-AC-13 to FR-153-AC-16 own the
  display of the recorded analyses in `dossier assurance`.
