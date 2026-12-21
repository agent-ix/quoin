---
id: FR-251
title: "The dossier incidents document renders incidents with their notices, recovery steps and corrective actions"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-191"
    type: extends
  - target: "ix://agent-ix/spec-objects-operational/FR-007"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-quality/FR-001"
    type: depends_on
  - target: "ix://agent-ix/spec-artifacts-process/FR-018"
    type: depends_on
---
# FR-251: The dossier incidents document renders incidents with their notices, recovery steps and corrective actions

## Description

Incident response and recovery clauses (NIST CSF RS and RC, IEC 62443-2-1, NIS2 incident reporting, sector rules for
energy, water and pharmaceutical operators) ask what happened, who was told and when, what was done to recover and how
each step was checked, and what follow-up was raised. spec-objects-operational FR-007 lets an `incident` record carry a
`## Notices` table and a `## Recovery` table; spec-objects-quality FR-001 lets a `corrective_action` address an
incident.

When `quoin dossier generate` selects `incidents` (document id `DOS-INC`), it SHALL render the `incident` and
`corrective_action` records in `--scope` as written. Quoin SHALL NOT decide whether a notice was late, which notices a
rule requires, whether recovery is complete, or whether an incident is closed.

## Inputs

- `incident` and `corrective_action` records read through quire's typed record reader from `--scope` with the selected
  modules.
- `DossierDocument` with `document_kind: incidents` (spec-artifacts-process FR-018).

## Outputs

- `dossier/DOS-INC.md`, with `type: DossierDocument`, `document_kind: incidents` and `generated_by: quoin dossier`.
- A deterministic JSON gap report with the same gap rows and order as the Markdown.

## Behavior

### Document layout

- `## Incidents`: one row per incident in dossier id order, with `Incident`, `Title`, the number of notices, the number
  of recovery steps, and the corrective actions that address it as `<id> (<stage>)`, or `none`. A corrective action
  addresses an incident when its frontmatter relationships or its `## Relationships` table carry an `addresses` row whose
  target ends in the incident's id.
- `## Notices`: one row per notice, in incident order then row order, with `Incident`, `Recipient`, `Kind`, `Due`,
  `Sent`, `Reference`.
- `## Recovery`: one row per recovery step, with `Incident`, `Step`, `Done at`, `Check`, `Result`.
- `## Timelines`: one `### <id> <title>` per incident holding its `## Timeline` text.
- Cells are read by column name, so a reordered header keeps each value in its own column. An empty value is written
  `not stated`. With no incident the sections say `None in the selected scope.` and with no rows `None recorded.`; no
  incident in scope is not a gap.

### Gaps

- A notice with no `Sent` value: `incident_notice_not_sent` naming `<incident>: <recipient>`.
- A recovery step with no `Check` or no `Result`: `incident_recovery_unchecked` naming `<incident>: <step>`.
- A recovery step whose `Result` is not `passed`: `incident_recovery_not_passed` naming `<incident>: <step>`.
- The new gap kinds SHALL follow `approval_entry_not_verified` in the FR-191 order: `incident_notice_not_sent`,
  `incident_recovery_unchecked`, `incident_recovery_not_passed`.

### Shared rules

- An unreadable or malformed file in the selected records SHALL be a source failure (exit 3).
- The document carries the run's `--version`. The output SHALL be deterministic.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-251-AC-1 | An incident with a sent notice, a passed recovery step and a corrective action that addresses it renders all of them and adds no gap. | Test |
| FR-251-AC-2 | A scope with no incident renders the empty sections and adds no gap. | Test |
| FR-251-AC-3 | A notice with no sent time, a step with no check and a step with result `pending` yield one gap each, in that order. | Test |
| FR-251-AC-4 | A corrective action that addresses another incident is not listed. | Test |
| FR-251-AC-5 | A reordered table header keeps each value in its own column. | Test |
| FR-251-AC-6 | Two runs give byte-identical bodies, and a malformed record is a source failure. | Test |
| FR-251-AC-7 | The shipped registry holds `incidents` as `DOS-INC`. | Test |

## Dependencies

- **Upstream**: [FR-191](./FR-191-dossier-command.md); spec-objects-operational FR-007; spec-objects-quality FR-001.
- **Related**: [FR-162](./FR-162-anomaly-report.md) (anomalies), [FR-249](./FR-249-dossier-security-controls.md).
