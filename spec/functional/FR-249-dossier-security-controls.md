---
id: FR-249
title: "The dossier security controls document renders controls, access, audit events and data flows from records"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-191"
    type: extends
  - target: "ix://agent-ix/quoin/FR-244"
    type: references
  - target: "ix://agent-ix/spec-artifacts-process/FR-018"
    type: depends_on
---
# FR-249: The dossier security controls document renders controls, access, audit events and data flows from records

## Description

Security clause sets ask for the controls a product implements, who can do what, what is logged and how classified
data moves (for example HIPAA access control and audit controls, NIST SP 800-53, IEC 62443 component requirements, the
EU Cyber Resilience Act's essential requirements, NIS2 risk-management measures). The threat model
([FR-202](./FR-202-dossier-threat-model-content.md)) shows threats and their treatment; no dossier document showed the
controls themselves, roles and permissions, audit events or data classifications.

When `quoin dossier generate` selects `security-controls` (document id `DOS-SEC`), it SHALL render those records from
the selected scope, as authored, and report what is missing as gaps. It SHALL NOT judge whether a control is sufficient,
whether access is least privilege, or whether a clause is satisfied.

## Inputs

- Records of the types `control`, `role`, `permission`, `audit_event`, `data_classification`, `connection` and
  `data_sink` in the selected scope, read through `quoin-quire` with the run's modules.
- `DossierDocument` with `document_kind: security-controls` (spec-artifacts-process FR-018).

## Outputs

- `dossier/DOS-SEC.md`, with `type: DossierDocument`, `document_kind: security-controls` and `generated_by: quoin dossier`.
- A deterministic JSON gap report with the same gap rows and order as the Markdown.

## Field-to-source table

The source column is exhaustive. A missing source value is a gap; nothing is inferred from a name or another document.

| Section | Row | Source |
|---|---|---|
| Controls | one row per `control` | `id`; frontmatter `title`; the `Mappings` section table's `Set` and `Clause` columns, else frontmatter `mappings[].set` and `.clause`; the `Effectiveness` section's value, else frontmatter `effectiveness`; frontmatter `safeguards`; `implements`, `mitigates` and `protects` edges |
| Roles | one row per `role` | `id`; `title`; `grants` edges to `permission` records |
| Permissions | one row per `permission` | `id`; `title`; frontmatter `resource` and `verb`; the roles whose `grants` edges name it |
| Audit events | one row per `audit_event` | `id`; `title`; frontmatter `source` |
| Data classifications | one row per `data_classification` | `id`; `title`; frontmatter `level` and `regulated_categories` |
| Data flows | one row per `connection` and `data_sink` | `id`; `title`; `carries` edges to `data_classification` records; the controls whose `protects` edges name it |

## Behavior

### Document layout

- `DOS-SEC.md` SHALL contain, in this order, the sections `Controls`, `Roles`, `Permissions`, `Audit events`,
  `Data classifications` and `Data flows`, each a table with rows in dossier id order. A section with no records SHALL
  say `None in the selected scope.`
- Clause mappings SHALL be written as `<set> <clause>` with the set key exactly as authored, so a reader can match them
  to a clause set. Quoin SHALL NOT write clause titles or text.
- A missing value SHALL be written `not stated`.

### Gaps

Each gap names the record it is about.

- No `control` in the selected scope: one `no_security_control` gap naming `DOS-SEC`.
- A control with no clause mapping: `control_unmapped`.
- A control whose effectiveness is absent or `not_assessed`: `control_effectiveness_unassessed`.
- A control with no `implements` edge: `control_without_requirement`.
- A role that grants no permission: `role_without_permission`.
- A permission that no role grants: `permission_ungranted`.
- No `audit_event` in the selected scope: one `no_audit_event` gap naming `DOS-SEC`.
- A connection that carries no classification: `connection_unclassified`.
- A connection or data sink that carries a classification and that no control protects: `security_measures_unstated`.
- The new gap kinds SHALL follow `clause_not_in_package` in the FR-191 order: `no_security_control`,
  `control_unmapped`, `control_effectiveness_unassessed`, `control_without_requirement`, `role_without_permission`,
  `permission_ungranted`, `no_audit_event`, `connection_unclassified`.
- Every gap SHALL appear in the document's final `Gaps` section and in the JSON report, and the document SHALL have
  `status: incomplete` when any gap exists, following FR-191.

### Shared rules

- An unreadable or malformed selected record SHALL be a source failure named `security-controls records` (exit 3).
- The document carries the run's `--version`, like the other record-backed documents.
- The output SHALL be deterministic: two runs over the same inputs give byte-identical files.
- A submission profile ([FR-244](./FR-244-submission-profile.md)) MAY name `security-controls` in a section.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-249-AC-1 | A control with two mappings, `effective` effectiveness and an `implements` edge renders one row with both `<set> <clause>` values and no gap for it. | Test |
| FR-249-AC-2 | A scope with no control and no audit event yields exactly one `no_security_control` and one `no_audit_event` gap, both naming `DOS-SEC`. | Test |
| FR-249-AC-3 | A control with no mapping, `not_assessed` effectiveness and no `implements` edge yields `control_unmapped`, `control_effectiveness_unassessed` and `control_without_requirement`, each naming the control. | Test |
| FR-249-AC-4 | A role granting no permission yields `role_without_permission`; a permission no role grants yields `permission_ungranted`; a granted permission lists its role. | Test |
| FR-249-AC-5 | A connection with no `carries` edge yields `connection_unclassified`; a connection carrying a classification with no protecting control yields `security_measures_unstated`; one with a protecting control lists it and has no gap. | Test |
| FR-249-AC-6 | Two runs over the same records give byte-identical bodies, and rows follow dossier id order. | Test |
| FR-249-AC-7 | The shipped registry holds `security-controls` as `DOS-SEC`. | Test |

## Dependencies

- **Upstream**: [FR-191](./FR-191-dossier-command.md).
- **Related**: [FR-202](./FR-202-dossier-threat-model-content.md), [FR-207](./FR-207-dossier-records-of-processing-content.md), [FR-244](./FR-244-submission-profile.md).
