---
id: FR-277
title: "Record FSL monitor outcomes as Quoin run evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-033"
    type: extends
  - target: "ix://agent-ix/filament-spec-language/FR-644"
    type: depends_on
---
# FR-277: Record FSL monitor outcomes as Quoin run evidence

## Description

When a person records an offline FSL monitor run, Quoin SHALL validate the supplied observation log and the monitor summary before recording one run entry per clause.

## Inputs

- The newline-delimited observation log supplied to `fsl monitor`.
- The JSON output produced by `fsl monitor <request> --input <log> --format json`.
- The Quoin suite, tool identity `fsl monitor`, and explicit adapter `fsl-monitor`.
- Recording arguments `--log <log>` and `--results <summary.json>` identify the two input files without making the adapter execute FSL.

## Outputs

- One adapter result per clause in the accepted `filament.monitor-summary/1` summary: a `RunEntry` for represented categories or an `UnrepresentedResult` for `pending`.
- A typed refusal and no stored run when either input is malformed, inconsistent, or represents a refused monitor request.

## Behavior

- The `fsl-monitor` adapter reads the log and monitor output; it does not run FSL or infer a verdict from the log.
- When the offline monitor workflow is about to invoke `fsl monitor`, it SHALL apply the FR-055 reader check first. If the log contains any line other than observation lines followed by exactly one final `{"end":true}` line, the workflow SHALL refuse without invoking FSL or writing monitor output. The end marker is not an observation.
- When the adapter reads the log, it SHALL refuse any line other than observation lines followed by exactly one final `{"end":true}` line.
- The adapter SHALL take the final non-empty output line as exactly one `filament.monitor-summary/1` object, as specified by FSL FR-644.
- The adapter SHALL refuse when the summary line is absent, `refused` is not `0`, or `records` differs from the total number of log lines, including the end line.
- The offline monitor workflow SHALL capture the process exit status and record evidence only when the status agrees with the summary category under FR-285. The workflow SHALL reject a mismatch without writing a run.
- The adapter SHALL map each clause category independently: `success` to `Pass`, `violation` to `Fail`, and `pending` to one `UnrepresentedResult` with state `pending`. Every other category, including `incomplete`, maps to `Error`.
- A refusal or malformed input SHALL produce no run entry.
- A refusal or malformed input SHALL write no run record.
- The recording command is `quoin evidence record --suite <suite> --tool "fsl monitor" --adapter fsl-monitor --log <log> --results <summary.json>`.
- The adapter SHALL retain the trace as supplied. It SHALL NOT select a requirement to discharge or add trace ids to a run entry.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-277-AC-1 | A valid `filament.monitor-summary/1` with one `success` clause yields exactly one `Pass` entry for that clause. | Test |
| FR-277-AC-2 | A valid summary with one `violation` clause yields exactly one `Fail` entry for that clause. | Test |
| FR-277-AC-3 | A valid summary with one `pending` clause yields one `UnrepresentedResult` with state `pending`; it yields no `Pass`. | Test |
| FR-277-AC-4 | A summary with `incomplete` or any category other than `success`, `violation`, or `pending` yields `Error` for that clause. | Test |
| FR-277-AC-5 | A non-summary document, truncated summary, log with a non-observation line or missing/duplicate/followed end marker, absent final summary line, nonzero `refused`, or mismatched `records` count is refused with a typed `EvidenceError` and writes no run. | Test |
| FR-277-AC-6 | Recording accepted summaries containing `success` and `violation` clauses yields one passing and one failing `RunEntry` in the stored run, without adding trace ids or discharging a requirement. | Integration |
| FR-277-AC-7 | The integration workflow checks an invalid log before invoking FSL and confirms the monitor is not run. For valid logs it captures the command exit status and checks it against FR-285 before recording; a status/category mismatch writes no run. | Test |
| FR-277-AC-8 | `quoin evidence record --suite <suite> --tool "fsl monitor" --adapter fsl-monitor --log <log> --results <summary.json> --discharges <AC id>` is refused under FR-041-AC-9 and writes no run. | Test |

## Dependencies

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md) defines run adapter registration and entry mapping; FSL FR-644 defines `filament.monitor-summary/1`; FSL FR-285 defines category exit statuses.
- **Downstream**: `ix://agent-ix/spec-objects-security/FR-055` defines the monitor rule and fictional fixture traces consumed by the integration check.
