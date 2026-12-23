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

## Behavior

- Quoin SHALL validate a candidate whose `schema_version` is `2` against the version-2 schema, and every other candidate
  against the version-1 schema, whose `const` refuses any other version.
- Intake, the store, reading, clocked discharge and the typed report projection treat a version-2 record as a version-1 record of
  the same shape ([FR-060](./FR-060-operational-evidence-intake-report.md)), except
  that only a version-2 record can carry the digest that a claim in the report needs, and the
  pull time that shows a wrong later time in the report and in clocked discharge.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-252-AC-1 | A version-2 record with a `source` and `supports` validates, and its typed record keeps both. | Test |
| FR-252-AC-2 | Each of the nine version-2 kinds validates in version 2 and is refused in version 1; numeric spellings `2` and `2.0` both select version 2; a version-1 record with `source` or `supports`, and a record with `schema_version` 3, are refused. | Test |
| FR-252-AC-3 | A source without a digest, a digest of the wrong length or case, an impossible pull time, an undeclared source member, and an empty or repeated `supports` are refused; a source without a revision is admitted. | Test |
| FR-252-AC-4 | The shared operational evidence renderer lists `source` and `supports` on separate evidence lines when present. It omits absent fields and keeps a source line on one line by escaping control characters and Unicode line and paragraph separators while preserving stored values. | Test |
| FR-252-AC-5 | Version-2 records written through intake read back byte for byte, rewriting the same record keeps the same path and bytes, and a version-2 exercise read from intake discharges the same clocked obligation as its version-1 form. | Test |

## Schema

```json
{
  "$ref": "https://raw.githubusercontent.com/agent-ix/quoin/0e4365b9a03793226c31d9f0fb8af6dbe42c539c/rust/crates/quoin-jsonschema/schemas/operational-evidence-v2.schema.json"
}
```

## Dependencies

- **Upstream**: [FR-059](./FR-059-operational-evidence-records.md), [FR-060](./FR-060-operational-evidence-intake-report.md).
- **Downstream**: integrations that pull evidence from a client's systems (PLAT-2399, P-PLAT-275).
