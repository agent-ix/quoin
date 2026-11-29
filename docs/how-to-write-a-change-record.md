---
type: how-to
title: Write a change record for approval
description: Retain a change-assurance record and get the digest an approver signs.
---

# Write a change record for approval

Retain the full definition of a change as a record, and get the digest that an
approver signs.

## Before you start

You need Quoin and a Git repository. Run the commands from its root.

Follow these steps:

1. Stop Git from converting stored records.
2. Describe the change.
3. Retain the record.
4. Commit it and get its digest.

Stop Git
from converting line endings in stored records, so their digest stays the same on
every checkout:

```sh
echo 'spec/evidence/change-assurance/records/** -text' >> .gitattributes
```

## Describe the change

Save the record as `record.json`. Every field is written by you; Quoin fills in
nothing.

```json
{
  "schema_version": 2,
  "record_type": "change_assurance",
  "record_id": "CA-001",
  "revision": 1,
  "subject": {
    "repository": "example.invalid/sensor",
    "base_revision": "v0.1.0",
    "scope": ["spec"]
  },
  "source_connections": [
    {
      "source_id": "FR-001",
      "kind": "requirement",
      "revision": "1",
      "path": "spec/functional/FR-001-alarm.md"
    }
  ],
  "impact_snapshot": {
    "identity": "impact-001",
    "revision": "1",
    "completeness": "complete",
    "truncated": false,
    "gaps": []
  },
  "definition": {
    "requirements": [
      {
        "id": "FR-001",
        "statement": "The sensor raises an alarm above the limit.",
        "source_ids": ["FR-001"]
      }
    ],
    "preservation_constraints": [],
    "proof_obligations": [
      {
        "proof_id": "proof-alarm",
        "statement": "A reading above the limit raises the alarm.",
        "obligation_ids": ["FR-001-AC-1"],
        "evidence_kind": "Test",
        "command": {"argv": ["make", "test"], "working_directory": "."},
        "tool_identity": "make",
        "configuration_ref": "Makefile"
      }
    ],
    "unknowns": []
  },
  "review_workflow": {
    "run_id": "review-001",
    "decision_event_kind": "change_assurance.review_decided",
    "signed_approval": {
      "required": true,
      "signature_kinds": ["ssh"],
      "approvers": ["alice@example.test"]
    }
  }
}
```

`quoin change-assurance schema --name change-assurance-record-v2.schema.json`
prints every field and its allowed values.

## Retain the record

```sh
quoin change-assurance write-record --repo . --input record.json --json
```

The output names the stored file and its digest:

```json
{"path":"./spec/evidence/change-assurance/records/CA-001/1.json","record_digest":"sha256:<64 hex characters>","record_id":"CA-001","revision":1}
```

A stored revision is never rewritten. To change the definition, raise `revision`
and write the record again.

## Get the digest later

Commit the record, then ask for its digest at any time:

```sh
git add .gitattributes spec
git commit -m "Add change record CA-001"
quoin change-assurance record-digest --repo . --record CA-001 --revision 1
```

## Result

You have a committed record and its `sha256:` digest.
[Sign a change approval](https://github.com/agent-ix/engineering-assurance/blob/main/docs/how-to-sign-a-change-approval.md)
with it.
