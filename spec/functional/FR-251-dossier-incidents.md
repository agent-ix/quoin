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

## Outputs

- `dossier/DOS-INC.md`, a `DossierDocument` per spec-artifacts-process FR-018, with `document_kind: incidents` and
  `generated_by: quoin dossier`.
- A deterministic JSON gap report with the same gap rows and order as the Markdown.

## Behavior

### Document layout

- `## Incidents`: one row per incident in dossier id order, with `Incident`, `Title`, the number of notices, the number
  of recovery steps, and the corrective actions that address it as `<id> (<stage>)`, or `none`. A corrective action
  addresses an incident when its frontmatter relationships or its `## Relationships` table carry an `addresses` row whose
  target is exactly the incident's bare id or is a repository-qualified URI for that incident in the selected scope's
  Git origin. It SHALL NOT be matched by incident-id suffix alone.
- `## Notices`: one row per notice, in incident order then row order, with `Incident`, `Recipient`, `Kind`, `Due`,
  `Sent`, `Reference`.
- `## Recovery`: one row per recovery step, with `Incident`, `Step`, `Done at`, `Check`, `Result`.
- `## Timelines`: one `### <id> <title>` per incident holding its `## Timeline` text.
- The `Notices` and `Recovery` headers SHALL use the exact sequences declared by operational FR-007. Quire's typed
  record reader SHALL reject a reordered header as a source failure (exit 3), before DOS-INC is written. The renderer
  reads cells by column name after typed validation. An empty value is written `not stated`. With no incident the
  sections say `None in the selected scope.` and with no rows `None recorded.`; no incident in scope is not a gap.
- A corrective-action relationship addresses an incident when its target is exactly the incident's bare id, or when
  it is `ix://<organization>/<repository>/<incident-id>` and `<organization>/<repository>` exactly matches the
  selected scope's Git `origin` repository path. The comparison uses the repository path from the origin URL, including
  HTTPS, SSH, and SCP-style origins. A repository-qualified target is not reduced to its final path segment; a
  reference to an external repository's incident with the same id SHALL NOT be attributed to a local incident.

### Gaps

- A notice with no `Sent` value: `incident_notice_not_sent` naming `<incident>: <recipient>`.
- A recovery step with no `Check` or no `Result`: `incident_recovery_unchecked` naming `<incident>: <step>`. This
  classification takes precedence if the row also has a non-passed result; one row produces one gap.
- Otherwise, a recovery step whose `Result` is not `passed`: `incident_recovery_not_passed` naming
  `<incident>: <step>`.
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
| FR-251-AC-3 | A notice with no sent time, a step with no check and result `passed`, a checked step with result `pending`, and a step with no check and result `pending` yield exactly one gap each. The generated gap list follows FR-191's order: notice not sent, recovery unchecked for both steps in row order, then recovery not passed. | Test |
| FR-251-AC-4 | A corrective action that addresses another incident is not listed. | Test |
| FR-251-AC-5 | Records with the exact Notices and Recovery header sequences from operational FR-007 render their values in the corresponding columns; a reordered header fails typed source validation with exit 3 and writes no DOS-INC file. | Test |
| FR-251-AC-6 | Two runs give byte-identical bodies, and a malformed record is a source failure. | Test |
| FR-251-AC-7 | The shipped registry holds `incidents` as `DOS-INC`. | Test |

## Dependencies

- **Upstream**: [FR-191](./FR-191-dossier-command.md); spec-objects-operational FR-007; spec-objects-quality FR-001.
- **Related**: [FR-162](./FR-162-anomaly-report.md) (anomalies), [FR-249](./FR-249-dossier-security-controls.md).
