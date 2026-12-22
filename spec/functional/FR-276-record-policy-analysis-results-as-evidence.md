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

Quoin SHALL provide a `cedar-analysis` run adapter that validates the
versioned policy-analysis result document and maps each aggregate question
verdict to existing run evidence without re-running or re-interpreting Cedar.

## Inputs

- One `authorization-policy-analysis-result/v1` JSON document emitted by
  Engineering Assurance FR-115.
- Existing Quoin recording inputs: suite, tool, adapter, result file, and
  optional discharges.

## Outputs

- At most one `RunEntry` per represented aggregate question and any
  unrepresented result, using existing `Outcome`, `AdapterResult`, and evidence
  store types.
- A typed refusal for malformed JSON, unsupported schema, unknown verdict or
  kind, empty question array, or invalid field shape.

## Behavior

- The Quoin adapter SHALL accept exact tool names `cedar`, `cedar-analysis`,
  and `engineering-assurance`, and SHALL reject any other tool name without
  invoking another adapter.
- The adapter accepts only schema
  `authorization-policy-analysis-result/v1`, with its closed shape validated
  against the generated semantic-core TypeSpec schema. It reads the published
  schema as data and does not copy schema JSON into Quoin.
- The adapter validates every child step and request id but emits at most one
  `RunEntry` for each aggregate question. It maps only the top-level `verdict`
  to an outcome; it does not emit separate entries for the primitive steps or
  independently recompute a `change_impact` classification.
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
- An empty `questions` array is refused; missing questions SHALL not be
  treated as an empty passing run.
- The recording command is
  `quoin evidence record --suite <suite> --tool cedar --adapter cedar-analysis
  --results <file> [--discharges <criterion id>]`.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-276-AC-1 | A result with one `holds` and one `does_not_hold` question yields `Pass` and `Fail` entries with exact `cedar:<id>` symbols and authored trace ids. | Test |
| FR-276-AC-2 | `analysis_failed`, `unavailable`, and `timed_out` each map to `Error`; none may map to `Pass`. | Test |
| FR-276-AC-3 | `unrecognized_output` is preserved verbatim in `unrepresented` and emits no run entry. | Test |
| FR-276-AC-4 | Missing/wrong schema, truncated JSON, empty questions, unknown kind/verdict, missing field, or unknown property returns typed refusal and writes no evidence. | Test |
| FR-276-AC-5 | Recording a mixed result makes `quoin assurance` show a failing entry for `does_not_hold` and passing entry for `holds` on the authored trace ids. | Test |
| FR-276-AC-6 | `quoin evidence record --help` lists `cedar-analysis` with its summary. | Test |
| FR-276-AC-7 | A valid change-impact aggregate with multiple child steps creates one entry for the aggregate `cedar:<question id>` only; `holds` classifications `unchanged`/`narrowed` pass and `does_not_hold` classifications `widened`/`widened_and_narrowed` fail. | Test |
| FR-276-AC-8 | A child step with malformed shape or missing request id causes typed refusal and writes no evidence; child verdicts are never recorded as independent requirements. | Test |

## Dependencies

- **Upstream**: Engineering Assurance FR-115 defines the result protocol;
  FR-275 defines generated question ids and traces.
- **Downstream**: Policy change-impact results from Engineering Assurance
  FR-116 flow through this adapter.
