---
id: FR-277
title: "Record FSL monitor outcomes as Quoin run evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-033"
    type: extends
  - target: "ix://agent-ix/quoin/FR-041"
    type: depends_on
  - target: "ix://agent-ix/filament-spec-language/FR-644"
    type: depends_on
  - target: "ix://agent-ix/filament-spec-language/FR-285"
    type: depends_on
  - target: "ix://agent-ix/filament-driver/FR-025"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-055"
    type: depends_on
---
# FR-277: Record FSL monitor outcomes as Quoin run evidence

## Description

When a person records an offline FSL monitor run, Quoin SHALL validate the supplied observation log and monitor output before recording one result per clause. A represented result is a `RunEntry`; a `pending` clause is an `UnrepresentedResult` and has no `RunEntry`.

A log says nothing about events that never reached it. [FR-280](./FR-280-run-and-record-a-monitoring-session.md) runs the monitor over numbered events and records what the session covered. It changes nothing in this requirement.

A summary also does not say whether the log held anything that the rule had to check. A `success` over a log without such an event is recorded as a pass here. A monitoring session tells the two apart.

## Inputs

- The newline-delimited observation log supplied to `fsl monitor`.
- The JSON output produced by `fsl monitor <request> --input <log> --format json`, including its process exit status captured by the caller.
- The Quoin suite, immutable tool identity `fsl monitor <semver>` using the exact semantic version printed by the `fsl` executable, and explicit adapter `fsl-monitor`.
- Recording arguments `--log <log>` and `--results <summary.json>` identify the two input files. The command reads both files and passes their text to the pure adapter; the adapter does not access the filesystem or execute FSL.

## Outputs

- One adapter result per clause in the accepted `filament.monitor-summary/1` summary: a `RunEntry` for represented categories or an `UnrepresentedResult` for `pending`.
- A typed refusal and no stored run when either input is malformed, inconsistent, or represents a refused monitor request.

## Behavior

- The `fsl-monitor` adapter receives the log and monitor output as text; it does not access files or run FSL. It takes each verdict from the monitor output. From the log it takes one thing only: whether it holds an access, without which a `success` is recorded as skipped.
- When the offline monitor workflow is about to invoke `fsl monitor`, it SHALL apply the FR-055 reader check first. If the log contains any line other than observation lines followed by exactly one final `{"end":true}` line, the workflow SHALL refuse without invoking FSL or writing monitor output. The end marker is not an observation.
- When the adapter reads the log, it SHALL refuse any line other than observation lines followed by exactly one final `{"end":true}` line.
- Both checks SHALL refuse an observation whose `classification` FR-055 does not allow, naming the line and the value.
- The adapter SHALL take the final non-empty output line as exactly one `filament.monitor-summary/1` object, as specified by FSL FR-644.
- The adapter SHALL accept only a clause-only monitor summary. A summary containing either the `items` or `registry` member is refused; provider-routed items are not represented by this adapter.
- The adapter SHALL refuse when the summary line is absent, `refused` is not `0`, or `records` differs from the total number of log lines, including the end line.
- The recorder cannot tell whether the summary was written for this log: it accepts the summary of another log with the same line count. It does not see the exit status. The caller SHALL supply the log and the summary of one run.
- The summary does not identify the rule that was evaluated. The `fsl-monitor` adapter SHALL refuse `--discharges`; only the rule-bound `fsl-monitor-session` adapter may bind a criterion from a monitored result.
- The offline monitor workflow SHALL capture the process exit status. For an accepted clause-only summary, under FR-285 it SHALL derive the aggregate exit code from the final category of every clause and reject a status mismatch without invoking `quoin evidence record` or writing a run.
- The workflow SHALL count a whole log as passing only when the preflight required by FR-055 accepted the log, the process status is 0, every final clause category is `success`, `refused` is 0, `records` equals the total log line count including the final end line, and the log holds at least one access. Each part of a split log is its own run. A passing clause or part does not show that the others passed. The caller SHALL record each part under its own suite: in one suite, a later part's pass of a clause supersedes an earlier part's failure of it, as a rerun after a fix does (FR-032-AC-25).
- The adapter SHALL map each clause category independently: `success` to one `Pass` `RunEntry` when the log holds an access, `violation` to one `Fail` `RunEntry`, and `pending` to one `UnrepresentedResult` with state `pending` and no `RunEntry`. Every other category, including `incomplete`, maps to one `Error` `RunEntry`.
- An access is an observation whose `kind` is `0`. When the log holds no access, the adapter SHALL map a `success` clause to one `Skip` `RunEntry` and no `Pass`: `fsl` can answer `success` for a log in which it had nothing to check. This covers a log of the end line alone and a log of audits and window closes only. The other categories keep their mapping: for the end line alone the shipped access rule answers `pending`, which binds nothing.
- When the adapter records such a `Skip`, the recording SHALL exit 1 after the run record is written.
- When the adapter records such a `Skip`, the command SHALL say on stderr that nothing was observed. This line stands beside the line of FR-030-AC-32, if that holds too. A session over events answers the same: `nothing_observed`, which supports no criterion (FR-280-AC-6).
- An access in the log is not proof that a clause had something to check: a log of accesses that the rule does not watch is recorded as `fsl` answers it.
- Each result symbol SHALL be `fsl-monitor:<clause>`. The adapter SHALL refuse duplicate clause names because they would produce duplicate symbols.
- A refusal or malformed input SHALL produce no run entry.
- A refusal or malformed input SHALL write no run record.
- The recording command is `quoin evidence record --suite <suite> --tool "fsl monitor <semver>" --adapter fsl-monitor --log <log> --results <summary.json>`, where `<semver>` is the exact semantic version printed by that executable. A bare or mutable tool identity is refused under FR-030-AC-17.
- When `--discharges <AC id>` is supplied, the command SHALL add that id to each represented clause entry as a trace id. It SHALL NOT infer a requirement or criterion from the monitor output.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-277-AC-1 | A valid `filament.monitor-summary/1` with one `success` clause yields exactly one `Pass` entry with symbol `fsl-monitor:<clause>` when its log holds an access. | Test |
| FR-277-AC-2 | A valid summary with one `violation` clause yields exactly one `Fail` entry with symbol `fsl-monitor:<clause>`; the failed entry is retained and does not bind the criterion. | Test |
| FR-277-AC-3 | A valid summary with one `pending` clause yields exactly one `UnrepresentedResult` with symbol `fsl-monitor:<clause>` and state `pending`, and zero `RunEntry` values. | Test |
| FR-277-AC-4 | A summary with `incomplete` or any category other than `success`, `violation`, or `pending` yields `Error` for that clause. The summary fixtures hand-built for this case are limited to categories the request traces cannot produce. | Test |
| FR-277-AC-5 | A non-summary document, truncated summary, summary containing `items` or `registry`, log with a non-observation line, a `classification` FR-055 does not allow, or a missing/duplicate/followed end marker, absent final summary line, nonzero `refused`, or mismatched `records` count is refused with a typed `EvidenceError` and writes no run. | Test |
| FR-277-AC-6 | In a fresh store with no prior passing binding, recording the FR-055 case 2 failure first with `--discharges <AC id>` stores the failing entry with that exact trace id, and `dossier assurance --json` shows the criterion open. Recording the case 1 result second with the same id makes `dossier assurance --json` show the criterion supported, and the store keeps the earlier failure. | Integration |
| FR-277-AC-7 | The integration check invokes `fsl monitor <request> --input <log> --format json` through `FSL_BIN`; it fails naming `FSL_BIN` when unset and records the executable's exact semantic version as `--tool "fsl monitor <semver>"` (FR-030-AC-17). It refuses FR-055 cases 15 and 19 before invoking FSL. For cases 1, 2 and 5, it captures the process status and records only when the status agrees with the FR-285 aggregate exit derived from all final clause categories; case 1 with status 0 and every clause `success` is a whole-log pass, case 2 is a failure, and case 5 with `pending` and status 0 is not a pass. A producer-generated two-clause result with one `success` and one `violation` has aggregate exit 10 and is not a whole-log pass. Only malformed-category cases that the request fixtures cannot produce use hand-built summaries. | Integration |
| FR-277-AC-8 | A clause-only summary with two distinct clauses yields two entries with their distinct `fsl-monitor:<clause>` symbols; a summary with duplicate clause names is refused with no run. | Test |
| FR-277-AC-9 | Over a log that holds no access, a `success` clause yields exactly one `Skip` entry with symbol `fsl-monitor:<clause>` and no `Pass`, for a log of the end line alone and for a log of audits and window closes only. `violation`, `pending` and every other category map as over a log with an access. | Test |
| FR-277-AC-10 | `quoin evidence record --adapter fsl-monitor` with a `success` clause over a log without an access stores the run, binds nothing, exits 1 and says on stderr that nothing was observed. This is the exception that FR-030-AC-34 names. The same summary over a log with an access records the clause outcome without binding an obligation. | Test |
| FR-277-AC-11 | `quoin evidence record --adapter fsl-monitor --discharges <criterion>` refuses with no run or binding because `filament.monitor-summary/1` names no rule identity; the caller records a rule-bound monitoring session with `fsl-monitor-session` instead. | Test |

## Dependencies

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md) defines run adapter registration and pure text-input mapping; [FR-041](./FR-041-sbom-inventory-evidence.md) defines the `--discharges` adapter allowlist; FSL [FR-644](ix://agent-ix/filament-spec-language/FR-644) defines `filament.monitor-summary/1`; FSL [FR-285](ix://agent-ix/filament-spec-language/FR-285) defines category and aggregate exit statuses; filament-driver [FR-025](ix://agent-ix/filament-driver/FR-025) defines the command and process status; spec-objects-security [FR-055](ix://agent-ix/spec-objects-security/FR-055) defines the log and preflight check.
