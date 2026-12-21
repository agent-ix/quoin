---
id: FR-244
title: "A submission profile maps a reviewer's sections onto dossier documents and clauses"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-024"
    type: "satisfies"
  - target: "ix://agent-ix/quoin/FR-191"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-180"
    type: "references"
  - target: "ix://agent-ix/quoin/StR-010"
    type: "traces_to"
---

# FR-244: A submission profile maps a reviewer's sections onto dossier documents and clauses

## Description

A submission profile is module data that says how one kind of submission or audit package is laid out: its title, its
bundle id, and an ordered list of sections. Each section names the clauses it answers (by clause-set key and clause id)
and the dossier document kinds that answer them, and may name items the client provides that no generator produces.

The engine stays generic. It knows no authority, regulation or submission; every such fact lives in a profile shipped
by the module that ships the clause sets the profile names. A profile is a different thing from a source profile
([FR-180](./FR-180-source-profile-selection.md)): a source profile chooses which clause sets a repository answers to and
supplies the context; a submission profile says how the answering documents are packaged for one reader.

Profiles live in installed modules under `submissions/<name>.yaml`. A caller selects one by name with `--submission`.

## Format

`submission-profile-v1`, YAML without aliases:

| Member | Type | Rule |
|---|---|---|
| `schemaVersion` | string | exactly `submission-profile-v1` |
| `name` | string | non-empty, equal to the file stem |
| `title` | string | non-empty; the bundle title and the package document heading |
| `bundleId` | string | non-empty, matching `^[A-Z][A-Z0-9-]*$`; the bundle id passed to `quire export` |
| `description` | string | non-empty |
| `sections` | list | at least one section |
| `contextDecisions` | list | optional `{dimension, document, recordType, field}` exact source-to-context comparisons; dimensions unique, document selected by a section, all strings non-empty, `recordType` one plain path component |

Each section:

| Member | Type | Rule |
|---|---|---|
| `id` | string | non-empty, unique in the profile |
| `title` | string | non-empty |
| `clauses` | list | zero or more `{set: {authority, id, version}, ids: [clause id, ...]}`; each `ids` non-empty, no clause repeated in a section |
| `documents` | list | zero or more dossier document kinds, each registered (FR-191), none repeated in a section |
| `approvalRecords` | list | optional exact change-assurance record ids; required and non-empty when `documents` names `approval-trail`; ids unique in the section |
| `requiredAssetFields` | list | optional unique values from `asset_kind`, `criticality`, `lifecycle`; allowed only when `documents` names `security-controls` |
| `clientProvided` | list | zero or more `{id, description}` items the client supplies; `id` unique in the section |

A section names at least one document or one client-provided item. No other member is allowed within a section.

`approvalRecords` is the authoritative record scope for its section's `approval-trail` document when the section applies
or its applicability is undecided. A section evaluated as `does not apply` contributes no expected record ids. Quoin
does not infer expected record ids from supplied trail files or repository contents.

An optional top-level `contextDecisions` list declares exact comparisons between a source-profile context dimension and
an authored source-record field rendered by a selected document. Each item has `dimension`, `document`, `recordType`,
and `field` string members. The mapped document must be selected by a section, and each dimension may be mapped once.
The registered document generator must declare that it renders the exact `recordType` and `field`; Quoin rejects a
mapping for a different source type or an unrendered field. These declarations identify the two sources to compare;
they do not assign, translate, normalize, or infer a decision.

`requiredAssetFields` names the `governed_asset` frontmatter fields a
`security-controls` section requires. An applicable or undecided section adds
profile gaps for absent fields; a section evaluated as `does not apply` adds
none. Quoin does not infer required fields from clause text or identifiers.

## Inputs

- `--submission <NAME>` on `quoin dossier generate`, `check` and `export`.
- The module roots of the dossier run ([FR-191](./FR-191-dossier-command.md) "Module selection"): the `--module` roots when
  given, otherwise the installed modules the module catalog finds.

## Outputs

- The parsed profile, which selects the documents of the run ([FR-245](./FR-245-submission-package-document.md)) and
  their export order ([FR-246](./FR-246-submission-package-export.md)).

## Behavior

- Quoin SHALL read a submission profile only from `submissions/<NAME>.yaml` under a module root of the run.
- Quoin SHALL refuse a `<NAME>` that is not one plain path component.
- When no module root ships `<NAME>`, the command SHALL exit 2, name the profile and write nothing.
- When two module roots ship `<NAME>`, the command SHALL exit 2, name both roots and write nothing.
- When the profile breaks a rule of the format, the command SHALL exit 2, name the file and the rule, and write nothing.
- When a section names a document kind with no registered generator, the command SHALL exit 2 and name the section and the kind.
- `--submission` SHALL NOT be combined with `--doc`; the profile selects the documents. The combination is a usage error (exit 2).
- Quoin SHALL NOT infer a profile from repository contents and SHALL NOT select one by default.
- Quoin SHALL NOT read or write clause text, titles or rights metadata from a profile; a profile carries clause ids only.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-244-AC-1 | A module root that ships `submissions/p.yaml` with two sections is selected by `--submission p`, and the run selects the union of the sections' documents. | Test |
| FR-244-AC-2 | `--submission missing` exits 2, names `missing` and writes nothing. | Test |
| FR-244-AC-3 | Two module roots each shipping `submissions/p.yaml` exit 2 naming both roots. | Test |
| FR-244-AC-4 | A profile whose `name` differs from its stem, or with an unknown member, a repeated section id, an empty section, or a bad `bundleId`, exits 2 naming the file and the rule. | Test |
| FR-244-AC-5 | A section naming an unregistered document kind exits 2 naming the section and the kind. | Test |
| FR-244-AC-6 | `--submission p --doc srs` exits 2 and writes nothing. | Test |
| FR-244-AC-7 | `--submission ../p` exits 2 without reading any file. | Test |
| FR-244-AC-8 | A section naming `approval-trail` must declare unique, non-empty `approvalRecords`; those ids define the expected trail scope. | Test |
| FR-244-AC-9 | A `contextDecisions` mapping names a selected document generator that declares its exact recordType and field, and has a non-empty dimension with no repeated dimension; unsupported mappings are rejected. | Test |
| FR-244-AC-10 | A section may list unique `requiredAssetFields` only when it names `security-controls`; values are limited to `asset_kind`, `criticality` and `lifecycle`, and unknown, repeated or misplaced values are refused. | Test |

## Dependencies

- **Upstream**: [US-024](../usecase/US-024-hand-a-reviewer-dossier-documents-generated-from-records.md), [FR-191](./FR-191-dossier-command.md).
- **Downstream**: [FR-245](./FR-245-submission-package-document.md), [FR-246](./FR-246-submission-package-export.md).
