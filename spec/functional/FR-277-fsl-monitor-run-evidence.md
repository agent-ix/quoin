---
id: FR-277
title: "Record FSL monitor outcomes as Quoin run evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-033"
    type: extends
  - target: "ix://agent-ix/filament-driver/FR-644"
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

- One existing Quoin run entry per clause in the accepted `filament.monitor-summary/1` summary.
- A typed refusal and no stored run when either input is malformed, inconsistent, or represents a refused monitor request.

## Behavior

- The `fsl-monitor` adapter reads the log and monitor output; it does not run FSL or infer a verdict from the log.
- When the adapter reads the log, it SHALL refuse any line other than an observation line followed by exactly one final `{"end":true}` line. The end marker is not an observation.
- The adapter SHALL take the final non-empty output line as exactly one `filament.monitor-summary/1` object, as specified by Filament Driver FR-644.
- The adapter SHALL refuse when the summary line is absent, `refused` is not `0`, or `records` differs from the total number of log lines, including the end line.
- The adapter SHALL map each clause category independently: `success` to `Pass`, `violation` to `Fail`, and `pending` to one `UnrepresentedResult` with state `pending`. Every other category, including `incomplete`, maps to `Error`.
- A refusal or malformed input SHALL produce no run entry.
- A refusal or malformed input SHALL write no run record.
- The recording command is `quoin evidence record --suite <suite> --tool "fsl monitor" --adapter fsl-monitor --log <log> --results <summary.json> --discharges <AC id>` when the caller supplies a discharge binding.
- The adapter SHALL retain the trace as supplied. It SHALL NOT select a requirement to discharge; the caller remains responsible for any supported `--discharges` binding.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-277-AC-1 | A valid `filament.monitor-summary/1` with one `success` clause yields exactly one `Pass` entry for that clause. | Test |
| FR-277-AC-2 | A valid summary with one `violation` clause yields exactly one `Fail` entry for that clause. | Test |
| FR-277-AC-3 | A valid summary with one `pending` clause yields one `UnrepresentedResult` with state `pending`; it yields no `Pass`. | Test |
| FR-277-AC-4 | A summary with `incomplete` or any category other than `success`, `violation`, or `pending` yields `Error` for that clause. | Test |
| FR-277-AC-5 | A non-summary document, truncated summary, log with a non-observation line or missing/duplicate/followed end marker, absent final summary line, nonzero `refused`, or mismatched `records` count is refused with a typed `EvidenceError` and writes no run. | Test |
| FR-277-AC-6 | After recording valid passing and failing summaries with `--discharges <AC id>`, the assurance query shows passing and failing evidence on the respective criterion. | Integration |
| FR-277-AC-7 | Integration outcomes are produced by invoking `fsl monitor <request> --input <log> --format json` through `FSL_BIN`; the integration check fails naming `FSL_BIN` when it is unset. Only malformed-category cases not produced by the request fixtures use hand-built summary documents. | Test |

## Dependencies

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md) defines run adapter registration and entry mapping; Filament Driver FR-644 defines `filament.monitor-summary/1`.
- **Downstream**: `ix://agent-ix/spec-objects-security/FR-055` defines the monitor rule and fictional fixture traces consumed by the integration check.
