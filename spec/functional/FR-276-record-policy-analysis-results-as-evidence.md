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
- The entry of a `holds` states what the proof covers in the entry's existing
  `config` map, as FR-030 does for other inputs that limit a result.
  `config.holds_scope` is `Covers only entities that fit the schema.` for every
  question kind. For a `never_permits` question `config.holds_meaning` is `This
  role gives no access to a person who holds none of the granting roles
  separately.`, the meaning defined in FR-275. An entry with another verdict has
  no `config`.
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
- The current consumer handoff is `dossier assurance`, delivered through
  Dossier FR-153 and rendered in the derived assurance view under FR-040. It
  reads the retained Quoin run and analysis companion through the existing
  evidence-store path.
  It displays each question and verdict by `cedar:<question id>` and lists its
  exact authored trace ids, including failed questions whose trace has no
  existing passing binding; it does not require a prior binding to display a
  failure. No removed `quoin assurance` command is part of this contract.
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
| FR-276-AC-5 | Recording a mixed result makes the current `dossier assurance` handoff show a failing entry for `does_not_hold` and passing entry for `holds` on exact authored question traces; a failure with no existing passing binding still appears with its question and trace ids. | Test |
| FR-276-AC-6 | `quoin evidence record --help` lists `cedar-analysis` with its summary; omitting `--adapter`, using bare `--tool cedar`, using `cedar@4.14.1`, a mismatched semantic version, a tool id other than exact `cedar`, or explicit selection with another adapter refuses before dispatch. Prefix/suffix tool names never select Cedar analysis. Only `--tool 'cedar 4.14.1'` passes for the measured result. | Test |
| FR-276-AC-7 | A valid change-impact aggregate with multiple child steps creates one entry for the aggregate `cedar:<question id>` only; `holds` classifications `unchanged`/`narrowed` pass and `does_not_hold` classifications `widened`/`widened_and_narrowed` fail. | Test |
| FR-276-AC-8 | A child step with malformed shape or missing stable caller step id causes typed refusal and writes no evidence; child verdicts are never recorded as independent requirements. | Test |
| FR-276-AC-9 | The six verdicts `holds`, `does_not_hold`, `analysis_failed`, `unavailable`, `timed_out`, and `unrecognized_output` are recorded, the store is reopened, and the retained source result still distinguishes all six while RunEntry outcomes map only as specified. | Test |
| FR-276-AC-10 | Duplicate question ids with mixed `holds`/`does_not_hold` verdicts, duplicate child ids, wrong/missing schema, and unknown verdicts each produce a located typed refusal before any run, companion or binding is written. | Test |
| FR-276-AC-11 | `--discharges FR-001-AC-1` returns `discharges_not_supported`, names `cedar-analysis`, and writes no evidence. | Test |
| FR-276-AC-12 | A same-policy pair has one question-specific binding to a criterion and mixed `holds`/`does_not_hold` results; only the explicitly bound question has that trace id and only its passing entry can bind it. | Test |
| FR-276-AC-13 | After a mixed result is recorded and reopened, the current `dossier assurance` handoff reads the passing and failing entries and durable source result, including a failure-only trace without a prior binding; no `quoin assurance` command is invoked. | Test |
| FR-276-AC-14 | A result whose aggregate verdict or `change_impact` classification contradicts its ordered child verdicts is refused at intake before any run, companion or binding is written. | Test |
| FR-276-AC-15 | After a valid pair is recorded, reopening refuses analysis qualification if the companion's question verdict, authored traces, or Cedar release no longer matches its stored run entries and immutable tool identity; this check is distinct from occupied-key replay refusal. | Test |
| FR-276-AC-16 | Intake refuses a change-impact result before any write when a non-null `trace_binding` tuple differs from `request_env`, its sorted ids differ from `traces`, or a null binding accompanies non-empty `traces`. This test uses the result's output field `trace_binding`, not the question-set input field `change_impact_bindings`. | Test |
| FR-276-AC-17 | Reopening a preseeded stored pair with a change-impact result whose `trace_binding` tuple or trace ids disagree with its `request_env` or `traces` returns a located pair-integrity refusal before analysis qualification; it does not consult the question-set input or object source. | Test |
| FR-276-AC-18 | A valid change-impact result with non-null `trace_binding` exactly matching `request_env` and `traces` is recorded as one aggregate entry with those exact trace ids; reopening the suite/timestamp pair preserves the same binding, trace ids, and aggregate verdict and qualifies without rereading the input question set. | Test |
| FR-276-AC-19 | The stored entry of a `never_permits` question that `holds` carries `config.holds_scope` and `config.holds_meaning` with the exact documented text; the entry of another kind that `holds` carries only `config.holds_scope`; an entry that does not hold carries neither. | Test |

## Dependencies

- **Upstream**: Engineering Assurance FR-115 defines the result protocol;
  FR-275 defines generated question ids and traces.
- **Downstream**: Policy change-impact results from Engineering Assurance
  FR-116 flow through this adapter. Dossier FR-153-AC-13 owns the failure-only
  analysis evidence display from the retained companion in the FR-040 derived
  assurance view.
