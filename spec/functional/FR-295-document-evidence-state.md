---
id: FR-295
title: "Operational evidence of a controlled document: its kind, the coverage of the reading and the source's approval"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/FR-252"
    type: "extends"
---

# FR-295: Operational evidence of a controlled document

## Description

A policy or procedure of a client can live in a document control system. Evidence that an
integration pulls from it has to say which state the source gave the revision, and from when. It
also has to say whether the reading saw every revision. Without that, a reader cannot tell which
revision was in force at a time.

The version-2 schema of [FR-252](./FR-252-operational-evidence-v2.md) SHALL admit:

- the `control_kind` `document_control`;
- an optional `source.coverage`, `complete` or `partial`. It says whether the reading that
  produced the record saw every revision of the item that the source holds. An absent value
  claims nothing, and a reader takes it as not `complete`;
- an optional `source.approval` with `state`, `stated_value` and an optional `effective_on`.
  `state` is `approved`, `superseded` or `not_approved`. `stated_value` is the non-empty text that
  the source gives as its own state. `effective_on` is the day or the instant from which the
  revision is in force: an RFC 3339 full-date or date-time. A full-date starts at 00:00 UTC. No
  other member is allowed.

A `superseded` revision was approved and a later one replaced it. It was in force from its
`effective_on` until that of the later revision. Like every member of `source`, these say what
was pulled. None is a claim that a control works.

## Behavior

- Quoin SHALL refuse a version-1 record of the kind `document_control`.
- When a record has `source.coverage` or `source.approval`, the shared operational evidence
  renderer SHALL list each on its own evidence line, on one line as FR-252 requires of the source
  line, and SHALL omit what is absent.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-295-AC-1 | A version-2 `document_control` record with `source.coverage` and `source.approval` validates, its typed record keeps every value, and intake writes and reads it byte for byte. | Test |
| FR-295-AC-2 | The same kind in version 1, another coverage or state value, an approval without `state` or without a non-empty `stated_value`, an `effective_on` that is no date, and an undeclared approval member are refused. A source without coverage or approval, and an approval without `effective_on` or with a date-time, are admitted. | Test |
| FR-295-AC-3 | The report lists the coverage and the approval on separate lines, escapes control characters and line separators in `stated_value`, and omits each when absent. | Test |

## Schema

```json
{
  "$ref": "https://raw.githubusercontent.com/agent-ix/quoin/df94468496392b11ee0759dcf37df9147c25f4b8/rust/crates/quoin-jsonschema/schemas/operational-evidence-v2.schema.json"
}
```

## Dependencies

- **Upstream**: [FR-252](./FR-252-operational-evidence-v2.md).
- **Downstream**: integrations that pull documents from a client's systems.
