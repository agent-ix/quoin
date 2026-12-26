---
id: FR-252
title: "Operational evidence schema version 2: general control kinds, a system-of-record source and supported records"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/FR-059"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-060"
    type: "references"
---

# FR-252: Operational evidence schema version 2

## Description

Many clauses are answered by proof that lives in a client's own systems: a monitoring setup, a backup restore test, an
access review, identity proofing, build settings, a vulnerability scan, a threat intelligence feed, a configuration
baseline. An integration that pulls such an item writes an operational evidence record so that it joins the one evidence
family of [FR-059](./FR-059-operational-evidence-records.md) instead of starting a second one.

Quoin SHALL ship `schemas/operational-evidence-v2.schema.json`. It is the FR-059 schema with `schema_version` fixed at
`2`, and three additions:

- `control_kind` also admits `monitoring`, `backup_restore`, `access_control`, `identity_proofing`,
  `build_configuration`, `vulnerability_scanning`, `threat_intelligence`, `configuration_baseline` and
  `document_control` ([FR-295](./FR-295-document-evidence-state.md), which also adds `source.coverage` and
  `source.approval`).
- An optional `source` names where the evidence was pulled from: `system` (the system of record, as the producer names
  it), `item_id` (the item's identity there), an optional `item_revision`, `pulled_at` (an RFC 3339 instant) and
  `digest` (`algorithm` `sha256` or `sha512`, and its lowercase hex `value` of the matching length). No other member is
  allowed. The digest is that of the exact bytes of the record's raw-evidence file, and not of another form of the item in
  the source system. FR-060 compares the two before it makes a claim. A record that names several files keeps its claim
  only when every file has this digest, so a record that supports a claim normally names one raw-evidence file.
- An optional `supports` lists, once each, the records the evidence supports, such as a control, a policy revision or an
  asset, as FR-059 identities.

The version selector is the JSON number whose mathematical value is `2`; JSON spellings such as `2` and `2.0` select the
same schema. The typed record exposes either spelling as schema version `2`. Version 1 retains FR-059's typed integer
input contract: `1` is admitted, while a JSON float spelling `1.0` remains refused by typed intake.

Every other rule of FR-059 holds unchanged, including the two record shapes, the producer tuple, raw evidence, and
`strength` closed to `observed`. A `source` says what was pulled and a `supports` entry says what the evidence is about;
neither is a claim that a control works, and no report SHALL render either as one.
[Dossier FR-252](ix://agent-ix/dossier/FR-252) defines display of these fields.

Version 1 is unchanged: a version-1 record with a version-2 kind, a `source` or a `supports` member is refused.

## Version 3: a digest for each raw-evidence file

A version-2 record holds one digest, `source.digest`, so a record whose evidence is several files cannot show that each
of them is unchanged, and a version-1 record holds none. Quoin SHALL ship `schemas/operational-evidence-v3.schema.json`.
It is the version-2 schema with `schema_version` fixed at `3`, and two changes:

- Each `raw_evidence` entry requires a `digest`: `algorithm` `sha256` or `sha512`, and its lowercase hex `value` of the
  matching length. It is the digest of the exact bytes of that file, as the producer read it.
- `source` has no `digest`, because each file now carries its own. A `source.digest` in a version-3 record is refused.

The digest is a new version and not a member added to version 2, because version 2 is released (since v0.45.0) and its
`raw_evidence` entries refuse any undeclared member: a released reader would refuse a version-2 record that carried one.
A released reader refuses version 3 by its `schema_version`.

Quoin removed digests from raw evidence and from every other record in quoin#716. Those digests named which revision of a
source, corpus or tool a result came from, and nothing compared them with a claim, so they tracked files. This digest is
different: it binds the claim of a record to the exact bytes that the claim rests on, and FR-060 compares it with the
file each time it makes the claim. Without it, a changed or replaced file keeps a claim that its bytes no longer support.
It is a content digest of the evidence and records no revision, pin or manifest.

- Quoin SHALL validate a candidate whose `schema_version` is `3` against the version-3 schema.
- Intake SHALL refuse a version-3 record that names one path twice, with `invalid_record`, and a version-3 record of which
  a file does not have the digest of its entry, with `raw_evidence_mismatch` naming the entry, and write nothing.
- Quoin's own producers SHALL write version 3, with the digest that they compute from the bytes of each file.
- Version-1 and version-2 records stay readable and give the report answer of FR-060 for their version. Quoin SHALL NOT
  rewrite or convert them.

## Behavior

- Quoin SHALL validate a candidate whose `schema_version` is `2` against the version-2 schema, one whose `schema_version`
  is `3` against the version-3 schema, and every other candidate against the version-1 schema, whose `const` refuses any
  other version.
- Intake, the store, reading, clocked discharge and the typed report projection treat a version-2 record as a version-1 record of
  the same shape ([FR-060](./FR-060-operational-evidence-intake-report.md)), except
  that only a version-2 or version-3 record can carry the digests that a claim in the report needs, and the
  pull time that shows a wrong later time in the report and in clocked discharge. A version-3 record is treated the same
  way.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-252-AC-1 | A version-2 record with a `source` and `supports` validates, and its typed record keeps both. | Test |
| FR-252-AC-2 | Each of the nine version-2 kinds validates in version 2 and is refused in version 1; numeric spellings `2` and `2.0` both select version 2; a version-1 record with `source` or `supports`, and a record with `schema_version` 4, are refused. | Test |
| FR-252-AC-3 | A source without a digest, a digest of the wrong length or case, an impossible pull time, an undeclared source member, and an empty or repeated `supports` are refused; a source without a revision is admitted. | Test |
| FR-252-AC-4 | The shared operational evidence renderer lists `source` and `supports` on separate evidence lines when present. It omits absent fields and keeps a source line on one line by escaping control characters and Unicode line and paragraph separators while preserving stored values. | Test |
| FR-252-AC-5 | Version-2 records written through intake read back byte for byte, rewriting the same record keeps the same path and bytes, and a version-2 exercise read from intake discharges the same clocked obligation as its version-1 form. | Test |
| FR-252-AC-6 | A version-3 record with a digest on each raw-evidence entry validates, and its typed record keeps each digest. A version-3 entry without a digest, a digest of the wrong length, a version-3 `source.digest`, and a raw-evidence digest in a version-1 or version-2 record are refused. | Test |
| FR-252-AC-7 | Intake refuses a version-3 record that names one path twice with `invalid_record`, and one of whose files has another digest than its entry with `raw_evidence_mismatch` naming that entry; neither writes a record. An empty file with the digest of no bytes is admitted. | Test |
| FR-252-AC-8 | The GitHub release producer and the agent evaluation producer write version-3 operational and version-2 intervention records with the digest of each file, computed from the same bytes that the producer parsed. Producing again from unchanged files writes the same bytes. | Test |

## Schema

The version-2 schema is `rust/crates/quoin-jsonschema/schemas/operational-evidence-v2.schema.json`, and the version-3
schema is `rust/crates/quoin-jsonschema/schemas/operational-evidence-v3.schema.json`. Each is named by its `$id`:

```json
{
  "oneOf": [
    { "$ref": "https://agent-ix.github.io/quoin/schemas/operational-evidence-v2.schema.json" },
    { "$ref": "https://agent-ix.github.io/quoin/schemas/operational-evidence-v3.schema.json" }
  ]
}
```

## Dependencies

- **Upstream**: [FR-059](./FR-059-operational-evidence-records.md), [FR-060](./FR-060-operational-evidence-intake-report.md).
- **Downstream**: integrations that pull evidence from a client's systems (PLAT-2399, P-PLAT-275).
