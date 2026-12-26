---
id: FR-281
title: "Write a monitor rule from a flow report"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-280"
    type: extends
  - target: "ix://agent-ix/spec-objects-security/FR-064"
    type: depends_on
  - target: "ix://agent-ix/quire-rs/FR-096"
    type: depends_on
  - target: "ix://agent-ix/quire-rs/FR-105"
    type: depends_on
---
# FR-281: Write a monitor rule from a flow report

## Description

When a person runs `quoin evidence monitor-rule`, Quoin SHALL write the rule file
and the monitor request that `quoin evidence monitor --record sink-write`
([FR-280](./FR-280-run-and-record-a-monitoring-session.md)) needs for one
data-flow rule of a model, or say whether two existing files are still the ones
that the model gives.

The crate `agent-ix-flow-monitor` of spec-objects-security
[FR-064](ix://agent-ix/spec-objects-security/FR-064) owns the content: which rules
can be written, where each condition gets its value, what is refused, and the
comparison. This command reads the report, calls the crate and handles the files.

## Inputs

| Argument | Meaning |
| --- | --- |
| `--flow-report <file>` | The output of `quire relations --flow --json` for the model, `quire.flow-report/v1`. With `-` it comes from stdin. |
| `--rule <name>` | The name of one rule in that report. |
| `--out <dir>` | The directory of the two files, one directory for each rule. |
| `--check` | Compare the two files and write nothing. |
| `--evaluation-date <YYYY-MM-DD>` | The day, in UTC, on which a control has to be in force to give its safeguards. Without it, the current day. |

## Outputs

- `rule.fsl` and `request.json` in the directory, exactly as the crate gives them.
- One line on stdout for each file that was written, or, with `--check`, for each
  file that is missing or differs. When both are up to date, one line says so.
- Exit code 0 when the files were written or are up to date, and 1 when a file is
  missing or differs. A refusal has exit code 1 too, says why on stderr and has
  nothing on stdout.

## Behavior

- The command SHALL decide nothing about the rule. It SHALL pass the report and
  the name to the crate and the texts of the crate to the files, unchanged.
- The command SHALL give the crate one evaluation date for the whole run: the day
  of `--evaluation-date`, or else the current day in UTC. The crate decides which
  controls are in force on it. The flow report has to come from a Quire that has
  quire-rs [FR-105](ix://agent-ix/quire-rs/FR-105), which states the tests that a
  control has to pass.
- A refusal of the crate SHALL be shown with its cause. The command SHALL then
  write no file, also when an older pair is in the directory.
- Without `--check` the command SHALL create the directory when it does not exist,
  and SHALL replace files of these two names, each as a whole, so that a session
  never reads half of one.
- With `--check` the command SHALL create, change and remove nothing.
- A file that exists and cannot be read SHALL be a refusal and not a difference.
- The command SHALL start no program and use no network. The person runs `quire`.

A session does not notice that a rule file is older than the model, because the
model may not be where the session runs. `--check` in the repository of the model
does. The result of a session names the rule file by its digest.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-281-CON-1 | Quoin holds no copy of the mapping, the rule text or the kinds of FR-064. It calls the crate. | Architecture | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-281-AC-1 | From the flow report that the Quire engine gives for a model, the command writes `rule.fsl` and `request.json` with the bytes that the crate gives, into a directory that did not exist. A second run changes no byte. The report on stdin gives the same files. An older pair is replaced. | Test |
| FR-281-AC-2 | `--check` exits 0 for the two files just written. It exits 1 and names the file when one byte of either differs, when either is missing and when the directory does not exist. After the agreement of a sink is withdrawn in the model it names `rule.fsl`. It leaves the directory as it was in each case. | Test |
| FR-281-AC-3 | A text that is no flow report, a rule name that the report does not have, a rule about connections and a model with an id that occurs twice are each refused with the cause, with and without `--check`. Nothing is on stdout, and no file is written or changed. | Test |
| FR-281-AC-4 | With `fsl monitor`, a rule that the command wrote from the flow report of a model gives a stored session with the outcome `pass` for a write to a covered processor and `violation` for one to a processor that is not covered, and `rule.identity` of the result is the name of the declared rule. After the agreement of the covered processor is withdrawn in the model, `--check` exits 1. With the rule written again, the first stream is a `violation`. | Integration |
| FR-281-AC-5 | `quoin evidence --help` names the command, and its own help names each argument and what each exit code means. | Test |
| FR-281-AC-6 | For a model with a control that protects a sink and has a `validity_interval`, `--evaluation-date` gives the files that the crate gives for that day, which differ between a day on which the control is in force and one on which it is not. `--check` for a day on the other side names `rule.fsl`. Without the argument the day is the current one in UTC. A value that is not a date as `YYYY-MM-DD` is refused, and no file is written or changed. | Test |

## Dependencies

- **Upstream**: spec-objects-security
  [FR-064](ix://agent-ix/spec-objects-security/FR-064) owns the generator and the
  comparison; quire-rs [FR-096](ix://agent-ix/quire-rs/FR-096) owns the flow
  report.
- **Downstream**: [FR-280](./FR-280-run-and-record-a-monitoring-session.md) runs
  the two files over the events of a system.
