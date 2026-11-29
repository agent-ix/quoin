---
id: FR-224
title: "State the tool-confidence evidence in an assurance case"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-040"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-217"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-236"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-219"
    type: "requires"
  - target: "ix://agent-ix/spec-artifacts-process/FR-024"
    type: "requires"
---

# FR-224: State the tool-confidence evidence in an assurance case

## Description

When an assurance-case leaf relies on output from a tool represented in the
Toolchain Validation Kit, `quoin assurance` SHALL include a tool-confidence
strategy that identifies the tool's stated intended use, retained self-test
run, and known anomaly records. The strategy SHALL report these source facts
without calculating or asserting a confidence score, qualification, or
compliance verdict.

## Inputs

- The evidence leaf's declared producing tool identity.
- The tool's `IntendedUse` record, retained validation report and referenced
  self-test run records, and typed per-tool `Anomaly` records. The initial
  tool set includes quoin, quire-rs, quire-cli, engineering-assurance, and
  filament-analyze.
- For GSN export, the caller may supply the retained FR-217 JSON report with
  `quoin assurance --validation-report <file>`, as `quoin validation report`
  writes it. A tool is read from it as follows:
  - `tools` rows (`name`, `version`, `suite`, `timestamp`, `retainedLocation`)
    are its retained self-test runs. A row belongs to a retained RunRecord whose
    `tool` is `<name> <version number>`; the row's `version` is either the number
    or the tool's version output `<name> <number>`, surrounding whitespace
    ignored. `name` is the package identity.
  - `intendedUse` rows whose `tool` is the name are its IntendedUse records.
  - `results` rows whose `tool` is the name are its self-test results. They name
    no version, so they are read only where `tools` holds one version of the name.
  - `knownAnomalies.producers` rows of the name and version state whether the
    inventory was provided; `knownAnomalies.anomalies` rows whose `tool` is the
    name are the FR-219 anomaly rows. They name no version either, so they are
    read only where `tools` holds one version of the name.
  - The validation report reference is the `<file>` the caller named.

## Outputs

- A tool-confidence strategy and references to the source records used to
  populate it.
- An open sub-goal with a specific missing-source reason when a required
  source is unavailable or cannot be linked to the producing tool.

## Behavior

- The strategy SHALL identify each producing tool by the package identity in
  the Toolchain Validation Kit record and SHALL retain the source record ids it carries
  and reported tool versions.
- Derived-case producer identity SHALL be joined only by an exact retained
  run match: a leaf's suite id and timestamp SHALL match the suite and
  timestamp of a retained run record, whose source-owned `tool` name/version
  then selects the report entry. A missing suite timestamp, run record, or
  matching report entry SHALL leave a specific open sub-goal. The command
  SHALL NOT infer identity from suite name, a remote, executable path, or host.
- The optional validation report SHALL be read only for `--gsn` output. It
  SHALL NOT change the existing case payload, auditor verdict, or default
  renderer.
- The strategy SHALL show the tool's declared purpose and limits from its
  `IntendedUse`, the retained outcome and identity of the relevant self-test
  run, and every applicable per-tool `Anomaly` record in the known-anomaly
  list. It SHALL use the existing Anomaly type defined by
  [FR-014](ix://agent-ix/spec-artifacts-process/FR-014),
  [FR-015](ix://agent-ix/spec-artifacts-process/FR-015), and
  [FR-016](ix://agent-ix/spec-artifacts-process/FR-016), and the existing
  carry-selection behavior in [FR-162](./FR-162-anomaly-report.md) and
  authored release rationale in
  [FR-163](./FR-163-anomaly-report-release-rationale.md); it SHALL NOT define
  a parallel anomaly record type. It SHALL NOT read or calculate the
  Git-derived change-attribution fields from those reports.
- When an intended-use record, self-test run, validation-report reference, or
  anomaly inventory is missing, `quoin assurance` SHALL state that absence as
  an open sub-goal. `Quoin assurance` SHALL NOT interpret absence as a passing
  result or as evidence that no anomalies exist.
- If a `results` row of the tool is `not-executed`, or the report is not `complete`
  for a reason naming the tool, `quoin assurance` SHALL state that as an open
  sub-goal.
- The strategy SHALL show recorded status and anomaly facts as source-owned
  values. It SHALL NOT infer trustworthiness from them, assign a confidence
  level, or change the assurance case's existing auditor verdict.
- A confidence strategy SHALL appear only when the input case identifies a
  producing tool; it SHALL NOT guess tool identity from a Git remote,
  executable path, or host state.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-224-AC-1 | A fixture with an identified evidence-producing tool emits a strategy linked to its IntendedUse, retained self-test run, validation report, and known anomaly records, preserving source ids and tool versions. | Test |
| FR-224-AC-2 | An absent or unlinked required record emits an open sub-goal naming the missing record kind and never emits a passing confidence result. | Test |
| FR-224-AC-3 | Changing a source anomaly or self-test record changes only the displayed source facts and does not change the auditor verdict or create a confidence score. | Test |
| FR-224-AC-4 | A case with no identified producing tool emits no inferred tool-confidence node. | Test |
| FR-224-AC-5 | A producer identity joins only through an exact retained suite/timestamp run; a missing report entry leaves an open sub-goal, while no producer identity emits no tool-confidence node. | Test |
| FR-224-AC-6 | The `validation-report.json` that `quoin validation report` writes, supplied to `quoin assurance --gsn --validation-report` over a retained run of a tool it reports, links that run to the intended use, retained runs, self-test results and anomaly inventory of that tool, with no tool-confidence gap. | Test |
| FR-224-AC-7 | A `results` row of the tool with `result` `not-executed`, and a reason naming the tool in a report whose `status` is not `complete`, each leave an open sub-goal. | Test |

## Dependencies

- **Upstream**: [FR-236](./FR-236-selftest-run-record.md), [FR-217](./FR-217-validation-report.md), [FR-219](./FR-219-validation-report-tool-evidence.md), [FR-220](./FR-220-external-tool-configuration-index.md)
- **Downstream**: [PLAT-1447](https://linear.app/agent-ix/issue/PLAT-1447), [PLAT-1647](https://linear.app/agent-ix/issue/PLAT-1647)
