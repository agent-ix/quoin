---
id: FR-250
title: "Import bounded ReqIF requirements as source-owned FR records"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-010"
    type: "references"
---

# FR-250: Import bounded ReqIF requirements as source-owned FR records

## Description

Tracked by Linear PLAT-2435. Quoin SHALL provide an offline `quoin import
reqif` command that reads a local ReqIF 1.2 file and projects supported
requirement objects into existing functional-requirement Markdown records.
Quoin SHALL NOT call Jama, Polarion, or another network service, and SHALL
NOT receive client credentials. The source ALM remains authoritative.

V1 supports functional requirements (`FR`) only. Each imported record carries
the source identity, revision, pull time, and canonical mapped-content digest
in the optional `external_source` frontmatter property defined by the
compatible installed `spec-artifacts-iso` module. The digest is distinct from
the local Markdown provenance digest.

## Inputs

- `quoin import reqif --input <FILE> --scope <DIR> --module <DIR> --mapping <FILE> [--accept-unversioned-change]`.
- `<FILE>` is a regular local ReqIF 1.2 XML file. `<DIR>` is a repository
  checkout whose functional requirements are below `spec/functional/`.
- `<module>` is the installed ISO artifact module. `<mapping>` is a bounded,
  closed JSON file (`quoin-reqif-import-mapping/v1`) mapping semantic
  `IX_*` attributes to exact ReqIF string attribute-definition identifiers.

## Behavior

- The mapping SHALL select one string definition for each required semantic
  attribute: `IX_SOURCE_NAMESPACE`, `IX_REQUIREMENT_KIND`,
  `IX_REQUIREMENT_TITLE`, `IX_REQUIREMENT_DESCRIPTION`, `IX_REQUIREMENT_WHY`,
  `IX_REQUIREMENT_DEPENDENCIES`, and `IX_CRITERIA_JSON`. The optional
  `IX_SOURCE_ITEM_ID` carries the native item id; when it is not mapped, the
  ReqIF `SPEC-OBJECT.identifier` is the item id. Optional
  `IX_SOURCE_REVISION` carries the native revision and optional
  `IX_SOURCE_LAST_CHANGED` is a source timestamp. `IX_CRITERIA_JSON` is a
  canonical UTF-8 JSON array of `{key, text, verification}` objects. A
  dependency value is `None` when empty or a JSON array of source item ids.
- The importer SHALL reject DTDs, external entities and external-resource
  resolution; reject files above 16 MiB, more than 10,000 selected objects,
  XML nesting deeper than 64, or a selected attribute value above 64 KiB.
  ReqIF values SHALL be treated as data. A value that cannot round-trip as
  Markdown without changing its parsed meaning SHALL be refused.
- The importer SHALL validate the whole selected batch before writing. It
  SHALL refuse malformed XML, duplicate definition or item identities,
  missing or invalid required attributes, unsupported requirement kinds,
  unresolved dependencies, or a module that does not declare and map
  `external_source` on FR records.
- The stable source identity is `(sourceNamespace, itemId)`. If no native item
  id attribute is mapped, the ReqIF `SPEC-OBJECT.identifier` is used. Source namespaces
  include the ALM instance and project. The local Quire id and path remain
  stable for this identity; new records are allocated deterministically in
  sorted source-identity order after existing FR ids.
- Every imported FR has stable acceptance-criterion ids. A source criterion
  key keeps its allocated number across reordering and text edits. A new key
  receives the next unused number; removed criteria remain as `Withdrawn`
  rows with their original ids, which are never reused. A source identity
  changing kind is refused.
- The canonical source digest covers identity and mapped FR content, including
  criteria and dependencies, but excludes XML formatting, unused definitions,
  local Markdown annotations, and pull time. Equal revision and equal digest
  is a no-op; equal revision with different content is a conflict. Numeric
  revisions or source timestamps are ordered only within their native type;
  older snapshots are refused. When revision is absent, the digest is the
  fallback revision and the command emits an `unversioned-source` diagnostic.
  A changed fallback digest requires `--accept-unversioned-change`. A changed
  revision with unchanged content updates source metadata and pull time.
- Partial and complete exports leave absent records untouched. V1 rejects
  source deletion/tombstones and never removes a local record. Before
  replacing an existing source-owned projection, the importer recomputes the
  current projection digest and refuses if a direct edit changed owned fields.
  Non-source-owned annotations are preserved. Each file replacement is atomic;
  a retry after an interrupted batch converges without removing records.
- The command SHALL write a reviewable Markdown diff under `spec/functional/`
  and report imported, unchanged, and refused items. It SHALL not claim an
  external workflow, credential, or repository-admission gate.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-250-AC-1 | A bounded ReqIF 1.2 fixture with the configured typed attribute definitions imports FR records carrying the source namespace, native id/revision, pull time, and canonical mapped digest; a missing native id falls back to the ReqIF object identifier. | Test |
| FR-250-AC-2 | Missing/duplicate definitions, malformed criteria JSON, duplicate or empty criterion keys, missing required fields, unsupported kind, unresolved dependency, invalid timestamp, and malformed identity refuse the whole batch before any file is written. | Test |
| FR-250-AC-3 | Reordering and editing source criteria preserve their local criterion ids; a new key allocates a never-used id; removing a key keeps a `Withdrawn` row whose prior test tag is not live coverage. | Test |
| FR-250-AC-4 | Same identity/revision/content is a no-op; same revision with changed content conflicts; older comparable revisions are refused; a revision change with identical content updates metadata; changed digest fallback requires explicit acceptance. | Test |
| FR-250-AC-5 | Partial input leaves absent records unchanged, deletion/tombstones are refused, source-owned local edits are detected before replacement, and non-source-owned annotations survive a re-import. | Test |
| FR-250-AC-6 | A ReqIF file with a DTD/external entity, excess bytes, object count, nesting depth, or attribute size is refused without resolving external resources or writing files. | Test |
| FR-250-AC-7 | Imported title, rationale, description, criterion text, dependency values and verification cells round-trip as Markdown data; table delimiters or values that cannot round-trip are escaped or refused without becoming frontmatter or Markdown structure. | Test |
| FR-250-AC-8 | The importer refuses before writes when the installed module lacks the required `external_source` FR schema and mapping; generated fixture records validate with the compatible module. | Test |
| FR-250-AC-9 | A test tagged to an imported criterion resolves through normal Quire trace and trace-matrix commands before and after same-revision re-import; the reviewable diff shows a changed source requirement on re-import. | Integration |
