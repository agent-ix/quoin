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
  - target: "ix://agent-ix/spec-objects-security/FR-004"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-014"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-023"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-025"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-architecture/FR-013"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-architecture/FR-015"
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

- Records of the types `control`, `role`, `permission`, `audit_event`, `data_classification`, `connection`,
  `data_sink` and `governed_asset` (spec-objects-governance FR-012) in the selected scope, read through `quoin-quire` with the run's modules.
- `DossierDocument` with `document_kind: security-controls` (spec-artifacts-process FR-018).

## Outputs

- `dossier/DOS-SEC.md`, with `type: DossierDocument`, `document_kind: security-controls` and `generated_by: quoin dossier`.
- A deterministic JSON gap report with the same gap rows and order as the Markdown.

## Field-to-source table

The source column is exhaustive. Missing values in a required gap rule below are gaps. Other absent optional values are
rendered `not stated` and do not affect completeness. Nothing is inferred from a name or another document. The
verification-evidence and audit-retention source contracts are unresolved by the current security record schemas; the
document SHALL NOT infer either from effectiveness, event fields or unrelated records. PLAT-2470 tracks those upstream
contracts, so this projection remains partial until that blocker is resolved.
For the Assets section, an absent value is written `not stated` and adds no gap.

| Section | Row | Source |
|---|---|---|
| Controls | one row per `control` | `id`; frontmatter `title`; the `Mappings` section table's `Set` and `Clause` columns, else frontmatter `mappings[].set` and `.clause`; the `Effectiveness` section's value, else frontmatter `effectiveness`; frontmatter `safeguards`; `implements`, `mitigates` and `protects` edges |
| Roles | one row per `role` | `id`; `title`; only `grants` edges that resolve to an in-scope `permission` |
| Permissions | one row per `permission` | `id`; `title`; frontmatter `resource` and `verb`; in-scope roles whose `grants` edges name it |
| Audit events | one row per `audit_event` | `id`; `title`; frontmatter `source` |
| Data classifications | one row per `data_classification` | `id`; `title`; frontmatter `level` and `regulated_categories` |
| Assets | one row per `governed_asset` | `id`; `title`; frontmatter `asset_kind`, `location`, `criticality` and `lifecycle`; `owned_by_unit` targets from edges or the `Relationships` table |
| Data flows | one row per `connection` and `data_sink` | `id`; `title`; only `carries` edges that resolve to an in-scope `data_classification`; in-scope controls whose `protects` edges name it |

For a submission run, the set of applicable clauses is the set of `binding` clauses in the supplied
`source-profile-evaluation-v1` that a submission section naming `security-controls` lists. A clause mapping is an exact
`<authority>/<set>@<version> <clause>` pair from the control's authored mapping; Quoin does not read clause text.

## Behavior

### Document layout

- `DOS-SEC.md` SHALL contain, in this order, the sections `Controls`, `Roles`, `Permissions`, `Audit events`,
  `Data classifications`, `Assets` and `Data flows`, each a table with rows in dossier id order. A section with no records SHALL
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
- A role with a `grants` edge to a permission missing from the selected scope: `role_permission_unresolved`, naming the role and target. The missing target is not rendered as a grant.
- A permission that no role grants: `permission_ungranted`.
- No `role` or no `permission` in the selected scope: one `no_role` or `no_permission` gap naming `DOS-SEC`.
- No `audit_event` in the selected scope: one `no_audit_event` gap naming `DOS-SEC`.
- No `connection` or `data_sink` in the selected scope: one `no_data_flow` gap naming `DOS-SEC`.
- A connection that carries no classification: `connection_unclassified`; a data sink that carries no classification: `data_sink_unclassified`.
- A flow with a `carries` edge to a target that is not an in-scope `data_classification`: `flow_classification_unresolved`, naming the flow and target. Such a target is not rendered as a classification.
- A connection or data sink that carries a classification and that no control protects: `security_measures_unstated`.
- For a submission section naming `security-controls`, each applicable `binding` clause with no exact control mapping is a `clause_without_control` gap naming the clause. Clauses are compared by set key and id; an absent applicability input does not produce this gap.
- Control verification evidence and audit-event retention are not represented in the current authoritative source schemas. The document SHALL NOT claim either fact is present or absent on a record, SHALL NOT infer it from another field, and SHALL NOT treat an assessed effectiveness value as verification evidence. PLAT-2470 owns this blocked source-contract gap.
- Optional `safeguards`, audit-event `source`, permission `resource` or `verb`, and classification `level` or `regulated_categories` values that are absent are rendered `not stated`; their absence alone does not add a gap.
- The new gap kinds SHALL follow `clause_not_in_package` in the FR-191 order: `no_security_control`,
  `control_unmapped`, `control_effectiveness_unassessed`, `control_without_requirement`, `role_without_permission`,
  `role_permission_unresolved`, `permission_ungranted`, `no_role`, `no_permission`, `no_audit_event`, `no_data_flow`,
  `connection_unclassified`, `data_sink_unclassified`, `flow_classification_unresolved`, `clause_without_control`.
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
| FR-249-AC-8 | A role grant or flow classification reference that has no in-scope target is reported as an unresolved-target gap and is not shown as a resolved permission or classification. | Test |
| FR-249-AC-9 | A scope missing roles, permissions, or both flow record types is incomplete with the corresponding document-level gaps; if those records exist, a non-binding optional field displayed `not stated` does not itself create a gap. | Test |
| FR-249-AC-10 | With a submission applicability input, a binding clause listed by a `security-controls` section and absent from all in-scope control mappings yields `clause_without_control`; a clause with an exact mapping does not. | Test |
| FR-249-AC-11 | A valid authored security-record scope selected through `--submission` reads control, audit, role, permission, classification and flow records, writes their DOS-SEC rows, and reports the document and package status from its gaps. | Test |
| FR-249-AC-12 | For a one-member security-record source with caller-declared `--scope-identity ORG/REPO`, a well-formed `ix://` relationship resolves only when its repository authority matches that identity using ASCII case folding; its path-qualified trailing artifact ID resolves to the in-scope record. A foreign repository remains unresolved. Without a declared identity, qualified targets follow FR-085-AC-10 lexical trailing-ID resolution. | Test |
| FR-249-AC-13 | A governed asset renders its kind, location, criticality, life cycle and owning unit as written; an asset with only a kind renders `not stated` for the rest and adds no gap. | Test |

## Dependencies

- **Upstream**: [FR-191](./FR-191-dossier-command.md).
- **Qualified relationship resolution**: [Quire FR-085](https://github.com/agent-ix/quire-rs/blob/main/spec/functional/FR-085-cross-repository-edge-resolution.md) defines caller-supplied member identity and fallback lexical resolution when identity is absent.
- **Record contracts**: [spec-objects-security FR-004](https://github.com/agent-ix/spec-objects-security/blob/main/spec/functional/FR-004-role-schemas.md), [FR-014](https://github.com/agent-ix/spec-objects-security/blob/main/spec/functional/FR-014-control-mappings-are-clause-references.md), [FR-023](https://github.com/agent-ix/spec-objects-security/blob/main/spec/functional/FR-023-regulated-data-categories-on-data-classification.md), and [FR-025](https://github.com/agent-ix/spec-objects-security/blob/main/spec/functional/FR-025-control-safeguards-and-starter-flow-rules.md); [spec-objects-architecture FR-013](https://github.com/agent-ix/spec-objects-architecture/blob/main/spec/functional/FR-013-connection-carries-data-classification.md) and [FR-015](https://github.com/agent-ix/spec-objects-architecture/blob/main/spec/functional/FR-015-data-sink.md).
- **Blocked source contract**: [PLAT-2470](https://linear.app/agent-ix/issue/PLAT-2470/spec-gap-define-control-verification-evidence-and-audit-event) must define control verification evidence and audit-event retention before PLAT-2381 can be complete.
- **Related**: [FR-202](./FR-202-dossier-threat-model-content.md), [FR-207](./FR-207-dossier-records-of-processing-content.md), [FR-244](./FR-244-submission-profile.md).
