---
id: FR-254
title: "Import bounded ReqIF requirements as source-owned FR records"
type: FR
relationships:
  - target: "ix://agent-ix/spec-artifacts-iso/FR-010"
    type: "depends_on"
  - target: "ix://agent-ix/spec-artifacts-iso/FR-007"
    type: "depends_on"
---

# FR-254: Import bounded ReqIF requirements as source-owned FR records

## Description

Tracked by Linear PLAT-2435. Quoin SHALL provide an offline `quoin import
reqif` command that reads a local ReqIF 1.2 file and projects supported
requirement objects into existing functional-requirement Markdown records.
The importer SHALL NOT make network requests. The CLI SHALL NOT accept ALM
client credentials. The source ALM remains authoritative.

V1 supports functional requirements (`FR`) only. Each imported record carries
the source identity, revision, pull time, and canonical mapped-content digest
in the optional `external_source` frontmatter property defined by the
compatible installed `spec-artifacts-iso` module, including `lastChanged` when
the source supplies it. The digest is distinct from the local Markdown
provenance digest.

## Inputs

- `quoin import reqif --input <FILE> --scope <DIR> --module <DIR> --mapping <FILE> [--accept-unversioned-change] [--json]`.
- `<FILE>` is a regular local ReqIF 1.2 XML file. `<DIR>` is a repository
  checkout whose functional requirements are below `spec/functional/`.
- `<module>` is the installed ISO artifact module. `<mapping>` is a bounded,
  closed JSON file (`quoin-reqif-import-mapping/v1`) mapping semantic
  `IX_*` attributes to exact ReqIF string attribute-definition identifiers.
  When `IX_SOURCE_REVISION` is mapped, the mapping SHALL also provide
  `revisionKind`, either `opaque` or `integer`; the field is forbidden when no
  native revision is mapped.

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
- The importer SHALL accept a ReqIF 1.2 root in the namespace
  `http://www.omg.org/spec/ReqIF/20110401/reqif.xsd`. The importer SHALL read
  each string value's definition identifier from the exact
  `ATTRIBUTE-VALUE-STRING/DEFINITION/ATTRIBUTE-DEFINITION-STRING-REF` path.
  It SHALL read standard ReqIF string content from the `THE-VALUE` attribute
  on `ATTRIBUTE-VALUE-STRING`, and SHALL also accept the nested `THE-VALUE`
  element encoding. Both encodings of one text SHALL give the same result:
  the exact text or the same refusal. The five predefined entities, character
  references and CDATA sections are part of the text. The importer SHALL refuse
  an entity that XML does not predefine, an element inside a string value or
  inside its definition reference, text beside them, and a second `THE-VALUE`. Unrelated standard definitions and typed defaults, plus
  standard specification, relation, and relation-group records, SHALL be
  ignored without preventing an import. The importer SHALL strictly validate
  mapped values within `SPEC-OBJECT/VALUES`.
  ReqIF elements SHALL remain in that namespace throughout the document;
  prefixed element names and namespace resets are refused.
  Mapped string definitions SHALL be under a `SPEC-ATTRIBUTES` section under a
  standard `SPEC-OBJECT-TYPE` in `CORE-CONTENT/REQ-IF-CONTENT/SPEC-TYPES`.
  Unrelated string definitions under standard `SPEC-RELATION-TYPE`,
  `SPECIFICATION-TYPE`, and `RELATION-GROUP-TYPE` elements SHALL be ignored.
  ReqIF 1.2 relation groups are named `RELATION-GROUP-TYPE` and
  `RELATION-GROUP` (within `SPEC-RELATION-GROUPS`), without a `SPEC-` prefix.
  imported objects SHALL be direct children of
  `CORE-CONTENT/REQ-IF-CONTENT/SPEC-OBJECTS`.
- The importer SHALL reject DTDs, external entities and external-resource
  resolution; reject files above 16 MiB, more than 10,000 selected objects,
  XML nesting deeper than 64, or a selected attribute value above 64 KiB.
  The importer SHALL treat ReqIF values as data. The importer SHALL reject a
  batch before writes when a source value cannot round-trip through generated
  Markdown without changing its parsed text. Acceptance-criterion table
  separators SHALL be escaped; values that would create unsupported HTML or
  inline Markdown structure SHALL be refused. A `<` creates such structure
  before a letter, `/`, `!` or `?`, and a `>` at the start of a value; as a
  comparison, such as `< 10 bar` or `>= 5`, both are kept. Values with line separators or
  leading/trailing whitespace SHALL be refused because Markdown can normalize
  those boundaries.
- The importer SHALL validate the whole selected batch before writing. The
  importer SHALL refuse malformed XML, duplicate definition, transport, or source
  identities,
  missing or invalid required attributes, unsupported requirement kinds,
  unresolved dependencies, or a module that does not declare and map
  `external_source` on FR records.
  Standard XML Schema boolean values `true` and `1` for
  `ReqIF.ForeignDeleted` SHALL both be treated as an explicit deletion marker
  and refused before writes. The ReqIF transport `LAST-CHANGE` attribute SHALL
  not supply source freshness; only the mapped `IX_SOURCE_LAST_CHANGED` value
  SHALL be treated as a native source timestamp.
- Each imported FR SHALL have at least one acceptance criterion. Each
  verification value SHALL be exactly `Analysis`, `Demonstration`,
  `Inspection`, or `Test`; description, rationale, criterion text, and a
  supplied native revision SHALL be nonempty. When a mapping selects a native
  revision field, every imported object SHALL provide a nonempty value. If a
  later export omits a previously comparable native revision, the importer
  SHALL refuse that object rather than replace its revision with a digest.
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
- The importer SHALL compute the RFC 8785 SHA-256 digest of canonical UTF-8
  JSON for source identity and mapped FR content, including criteria and
  dependencies, but excluding XML formatting, unused definitions, revision,
  local annotations, and pull time. The importer SHALL sort criteria by source
  key and dependencies by source id before canonicalization. Equal native
  revision and digest is a no-op; equal native revision with different content
  is a conflict. The importer SHALL order `integer` revisions numerically and
  SHALL NOT infer numeric ordering for `opaque` revisions from their spelling.
  The importer SHALL refuse older revisions or source timestamps before a
  no-op decision. Without a native revision, the digest SHALL be the fallback
  revision and the command SHALL emit an `unversioned-source` diagnostic. Any
  changed fallback digest SHALL require `--accept-unversioned-change`, even
  when a source timestamp is present. A changed native revision with unchanged
  content updates source metadata and pull time after freshness checks. If a
  later export omits a previously recorded source timestamp, the importer SHALL
  retain the last known timestamp instead of erasing it.
- The importer SHALL own the imported FR frontmatter and the body between its
  source-projection markers, including Description, Rationale, Dependencies,
  and Acceptance Criteria. Local notes are permitted only after the closing
  marker; the importer SHALL preserve those bytes. The importer SHALL refuse
  edits inside its owned fields. A scope-wide lock SHALL serialize import, id
  allocation, journal, and file replacement.
- Partial and complete exports leave absent records untouched. V1 rejects
  source deletion/tombstones and never removes a local record. The importer
  SHALL refuse an explicit object deletion marker (`IS-DELETED`, `IS_DELETED`,
  `DELETED`, or `ReqIF.ForeignDeleted` set to `true`). Before
  replacing an existing source-owned projection, the importer recomputes the
  current projection digest and refuses if a direct edit changed owned fields.
  Non-source-owned annotations are preserved. Each file replacement is atomic.
  During journal recovery, the importer SHALL compare the file with the current
  and pending projection and SHALL refuse a file matching neither. A retry
  after an interrupted batch SHALL converge without removing records. The
  importer SHALL enforce one 8 MiB limit on journal reads and writes.
- The importer SHALL write a reviewable Markdown diff under `spec/functional/`
  and report imported, unchanged, and refused items. The importer SHALL NOT
  claim an external workflow, credential, or repository-admission gate.

## Gone requirements

A requirement is gone when an earlier import of the same source holds its
record and a later file of that source no longer holds its source identity.

- On every successful import the importer SHALL remember, for each imported
  requirement, the input file name and the `IDENTIFIER` of each
  `SPECIFICATION` whose `SPEC-HIERARCHY` lists its object.
- The importer SHALL compare only records whose source namespace occurs in
  the file. A record of another namespace SHALL NOT be counted or reported as
  gone. When the file covers where it was last seen, by having the same file
  name and every specification that listed it, the importer SHALL name it as
  not compared. A record of another namespace that the file does not cover
  SHALL NOT be named.
- The importer SHALL report an absent requirement as gone only when the file
  covers where it was last seen: it holds every specification that listed the
  requirement, or, when none listed it, it has the same file name. A
  requirement that moved between specifications and is still in the file is
  not gone.
- The file is incomplete when a `SPEC-HIERARCHY` lists an object that
  `SPEC-OBJECTS` does not hold. The importer SHALL NOT report any requirement
  as gone from an incomplete file and SHALL emit a `reqif.file-incomplete`
  diagnostic.
- The importer SHALL name every absent requirement that it could not compare,
  with the reason: the file is incomplete, the file lacks a specification that
  listed it, the file is a different one, no earlier import recorded where
  it was seen, or the file holds no requirement of its source.
- The report SHALL give the number of gone requirements and, for each, the
  local id, record path, source namespace and source item id. When none is
  gone it SHALL say so. When there is no earlier requirement of the source it
  SHALL say that there is nothing to compare.
- The importer SHALL NOT change or remove the record of a gone requirement or
  of one it could not compare. A requirement that returns in a later file is
  matched to its record again.
- A person decides to drop a requirement by deleting its record. When a record
  is missing, its requirement is not in the file, the file is complete and it
  covers where the requirement was last seen (or no import recorded where), the
  importer SHALL retire the requirement and name it once in the report, under
  `retired` in `--json`. A retired requirement SHALL NOT be compared again. Its
  local id, record path and criterion ids SHALL stay reserved for its source
  identity, and SHALL be used again when it returns or its record is restored.
- A retired requirement SHALL NOT resolve a dependency. The importer SHALL
  refuse with `reqif.dependency-unresolved` before any write, and say to
  restore the record or to remove the dependency at the source. A gone
  requirement that still has its record resolves a dependency.
- When a record is missing and its requirement is in the file, or the file is
  incomplete, the importer SHALL refuse with `reqif.record-missing` before any
  write and say how to proceed: restore the record, or import a complete file
  that lacks the requirement.
- A missing record of another source, or of a requirement that the file does
  not cover, SHALL NOT refuse the import and SHALL NOT retire the requirement.
- `--json` SHALL print the report as one JSON object with `created`,
  `updated`, `unchanged`, `compared`, `goneCount`, `gone` and `notCompared`.
- A gone requirement is a result of a complete comparison and SHALL NOT change
  the exit status. An incomplete file gives the partial status, as other
  diagnostics do, because the comparison is then incomplete.

## Dependencies

- **Upstream**: [FR-010](ix://agent-ix/spec-artifacts-iso/FR-010) source-owned metadata and [FR-007](ix://agent-ix/spec-artifacts-iso/FR-007) typed Markdown mappings in the compatible ISO module.
- **Downstream**: none in this offline importer slice; client-owned workflow dispatch remains outside this requirement.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-254-AC-1 | A schema-shaped ReqIF fixture with mapped definitions under `CORE-CONTENT/REQ-IF-CONTENT/SPEC-TYPES/SPEC-OBJECT-TYPE/SPEC-ATTRIBUTES`, unrelated standard definitions/defaults and specification/relation/relation-group records, and nested typed value references imports FR records carrying source namespace, native id/revision kind, pull time, and RFC 8785 canonical mapped digest; a missing native id falls back to the unique ReqIF object identifier. | Test |
| FR-254-AC-2 | The importer refuses before writes on missing/duplicate definitions, malformed criteria JSON, empty criteria, duplicate/empty criterion keys, empty text/version, unknown verification, missing mapped revision, missing fields, unsupported kind, unresolved dependency, invalid timestamp, or malformed/duplicate source and transport identities. | Test |
| FR-254-AC-3 | Reordering and editing source criteria preserve their local criterion ids; a new key allocates a never-used id; removing a key keeps a `Withdrawn` row whose prior test tag is not live coverage. | Test |
| FR-254-AC-4 | Same identity/native revision/content is a no-op; same revision with changed content conflicts; an older integer revision or mapped native source timestamp is refused even when content is unchanged; transport `LAST-CHANGE` does not supply native source freshness; missing native revision is refused when a prior comparable revision exists; missing later mapped timestamps retain the last known timestamp; a newer revision with identical content updates metadata; changed opaque or digest-fallback content requires explicit acceptance. | Test |
| FR-254-AC-5 | Partial input leaves absent records unchanged, explicitly marked deletion/tombstone objects are refused before writes, source-owned frontmatter and marked body edits are refused, post-marker notes survive re-import, and interrupted recovery refuses a file matching neither current nor pending projection. | Test |
| FR-254-AC-6 | A ReqIF file with a DTD/external entity, wrong root namespace or typed-definition section, excess bytes, expanded or empty object count, nesting depth, or selected attribute size is refused without resolving external resources or writing files. | Test |
| FR-254-AC-7 | A pipe-containing criterion round-trips through the Quire matrix with its original text; a value containing inline Markdown or HTML structure is refused before writes. | Test |
| FR-254-AC-8 | The importer refuses before writes when the installed module lacks the required `external_source` FR schema and mapping; generated fixture records validate with the compatible module. | Test |
| FR-254-AC-9 | A test tagged to an imported criterion produces a `verifies` relation naming that criterion through normal Quire trace and a matrix binder naming the test source before and after same-revision re-import; the reviewable diff shows a changed source requirement on re-import. | Integration |
| FR-254-AC-10 | A held scope lock excludes a second ReqIF import for the same scope while allowing a lock for a different scope. The same scope can be locked again after the first import releases its lock. | Test |
| FR-254-AC-11 | A value with `&lt;`, `&gt;`, `&amp;`, `&quot;`, a decimal and a hexadecimal character reference, or a CDATA section gives the same result as a nested element and as an attribute: `a & b`, `a < 10` and `a >= 5` are written exactly, and a text in which `<` or `>` would be Markdown or HTML structure is refused before writes. White space around a definition reference is no part of the id. An undeclared entity, an element inside the value, a second `THE-VALUE` element and a value without a definition are refused. A `ReqIF.ForeignDeleted` value of `true` written with a character reference or CDATA is a deletion marker. | Test |
| FR-254-AC-12 | A refusal because `mappings.yaml` of the installed module cannot be opened or does not parse states the path of that file. | Test |
| FR-254-AC-13 | Importing a file, removing one requirement and importing it again reports one gone requirement with its local id, path, namespace and item id, in the text and in the `--json` report, exits as the same import with nothing removed does, and leaves every record of an absent requirement byte for byte unchanged. | Test |
| FR-254-AC-14 | A re-import with nothing removed says that no requirement is gone, and a first import says that there is nothing to compare. A requirement moved to another specification of the file is not gone, and one that returns after being gone is reported as unchanged. | Test |
| FR-254-AC-15 | Importing a file of other specifications, or without specifications under another file name, reports no requirement as gone and names the ones it could not compare. Records of another source namespace are not counted or reported as gone. When the file has the name and the specifications they were last seen in, they are named as not compared, also when every requirement of their source has left the file; otherwise they are not named. | Test |
| FR-254-AC-16 | A file whose specification lists an object that it does not hold reports no requirement as gone, names each absent one as not compared, emits `reqif.file-incomplete` and returns the partial status. | Test |
| FR-254-AC-17 | After the record of a gone requirement is deleted, the next import of a complete file succeeds and names it once as retired, in the text and the `--json` report, and the import after that does not mention it. A new requirement does not take its id, and when it returns it has the same id, path and criterion ids. An import of other specifications succeeds and retires nothing. A file with a dependency on a retired requirement is refused with `reqif.dependency-unresolved` and a message saying how to proceed, and changes neither the records nor the import state. | Test |
| FR-254-AC-18 | With a record missing, an import of a file that holds its requirement, or of an incomplete file, is refused with `reqif.record-missing` and a message saying how to proceed, and changes neither the records nor the import state. | Test |
