---
name: spec-criterion-strength-analysis
description: Judge whether each acceptance criterion can actually fail, over spec text only. Emits a validated SpecReview recording weakness_kind per AC and adverse_case_coverage per FR.
---

# Criterion-Strength Analysis

If this plugin is not initialized or an Agent IX command fails, read [the quoin setup guide](https://github.com/agent-ix/quoin/blob/main/setup.md) for its prerequisites and local diagnosis.

## Purpose

Judge whether an acceptance criterion **can actually fail**, as distinct from
whether a passing test is tagged with it. A spec can have every criterion tagged
by a passing test and still prove nothing, because the criteria were written to be
satisfied by whatever got built. This lens measures that.

It reads spec text only: the FR and its criteria. It never reads code, trace tags
or test bodies. Whether a test that backs a criterion is vacuous is a different
question, answered by `gap-analysis`.

## How to judge

The calibrated judge client this lens was designed around is not available yet.
Until it is, judge each criterion yourself against the questions and answer spaces
in [`assets/question-set.json`](assets/question-set.json), and label every row in
the findings table "reviewer judgement" so it is not read as a calibrated verdict.

Cover the criteria in the scope the caller gives: the criteria selected by
`spec-review`, or the whole spec only for a full audit. For each FR in scope, read
the FR statement, its Description, Behaviour and Constraints, and each AC row. Then:

- For each AC, answer the five yes/no questions (`falsifiable`,
  `states_observable_outcome`, `threshold_present`, `restates_requirement`,
  `implementation_coupled`) and pick one `weakness_kind`.
- Once per FR, over its whole AC set, score `adverse_case_coverage` from 0 to 3
  using the rubric in the question set.

| `weakness_kind` | Meaning |
| --- | --- |
| `sound` | The criterion can fail, states an observable outcome and adds something beyond the FR sentence. |
| `unfalsifiable` | No concrete system behaviour would make it false. |
| `unmeasurable_threshold` | It asserts a quantity without stating the number. |
| `restates_requirement` | It is the FR sentence with `shall` swapped out. |
| `implementation_coupled` | It names an internal symbol, private field or call sequence, so exactly one implementation satisfies it and it survives refactors that should break it. |
| `happy_path_only` | It covers only the success case. |

Emit under `analysis: criterion-strength`, following the
[SpecReview emit contract](../spec-review/references/emit.md).

## Severity mapping

Severity reflects how much the weakness degrades what the criterion can prove:

- `unfalsifiable`: **high** (the criterion cannot fail; tests tagged with it prove nothing).
- `implementation_coupled`: **medium** (over-specified; it passes forever once written).
- `unmeasurable_threshold`: **medium** (asserts a quantity it never states).
- `restates_requirement`: **low** (adds no discriminating power, but is not false).
- `happy_path_only`: **low**, as its own per-AC finding.
- `sound`: no finding.

`happy_path_only` is both a per-AC finding and an input to the FR's
`adverse_case_coverage` score; the two are not alternatives. Record each FR's
`adverse_case_coverage` score in the Summary.

## Annotate, do not suppress

This lens reports; it never edits a criterion, never authors a requirement and
never changes a matrix row. Its only write is the `SpecReview`.

A verdict you are unsure of is annotated, not suppressed: the row stays in the
findings table at its mapped severity, marked "uncertain", and is never dropped or
lowered to `low`.

## When to use

When `spec-review` selects it for criteria that may be unfalsifiable, or on an FR
whose criteria are about to be trusted as a merge gate.

Not for authoring or rewording criteria (`specify`), tagging tests to criteria
(`spec-matrix`), or judging whether a test backing a criterion is vacuous
(`gap-analysis`).
