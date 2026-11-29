---
type: how-to
title: Retain a customer-supplied record
description: Add a record or document that only your customer holds to the evidence store.
---

# Retain a customer-supplied record

Add a record or document that your customer holds, such as a complaint record or
a supplier agreement, to the evidence store. Quoin keeps a description and a
locator. It never opens or copies the document itself.

## Before you start

You need Quoin and a Git repository. Run the commands from its root.

Follow these steps:

1. Describe the artifact.
2. Record it.
3. Cite it where it is evidence.

## Describe the artifact

Save these five fields as `complaint.json`:

```json
{
  "artifactId": "complaint-001",
  "title": "Late alarm reported by a household",
  "location": "support-desk ticket 4821",
  "suppliedBy": "Alice Example",
  "suppliedAt": "2026-11-20T09:00:00Z"
}
```

`artifactId` is up to 64 ASCII letters, digits and `-`. `location` says where the
document is kept in your own system. `suppliedBy` names the person or role that
supplied it, and `suppliedAt` is a UTC time.

## Record it

```sh
quoin evidence record-customer-artifact --repo . --artifact complaint.json
```

```text
complaint-001 created ./spec/evidence/customer-artifacts/complaint-001.json
```

Running the same command again prints `exists`. Records are never overwritten:
a changed document under the same id is refused, so give a replacement a new id.

## Cite it

A [clause discharge fact](assurance-workflows.md#2-account-for-discharge) cites
the record by this reference, with the id in lowercase:

```text
evidence://customer-artifacts/complaint-001
```

## Result

The store holds the record under `spec/evidence/customer-artifacts/`. Commit it.
It shows that the customer supplied the artifact. It does not show that the
artifact's content is adequate or unchanged.
