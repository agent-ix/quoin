---
id: FR-270
title: "Compare dated entitlement evidence with approved access"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-268"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-248"
    type: "depends_on"
---

# FR-270: Compare dated entitlement evidence with approved access

## Description

When supplied with dated customer entitlement exports and approved declarations,
Quoin SHALL report their effective access differences for the requested tenant
and identify what the available evidence establishes about access removal.

## Inputs

The customer integration engine produces `quoin.entitlement-snapshot/v1` JSON.
The [JSON Schema](../../rust/crates/quoin-core/schemas/entitlement-snapshot-v1.schema.json)
defines the envelope and row shapes. Each export names one authority, tenant
and source kind. A directory export carries account states and membership
edges. A cloud IAM, database or repository export carries application grants.
The effective time is the source observation time. Capture time is when the
export became available. Freshness ends at the exclusive `fresh_until` instant.
The format carries identifiers and entitlement metadata. Customer credentials
remain in the customer workflow engine.

An evaluation names the expected sources, an effective time and a knowledge
cutoff, a bounded [FR-268](./FR-268-effective-access.md) operational query and
the local members of the corresponding approved corpus. A comparison can
also name an earlier effective time, its knowledge cutoff and approved
members. The same tenant, query direction, seed and traversal limits apply
to both points.

## Behavior

- When ingesting an export, Quoin SHALL reject unknown versions or fields,
  wrong row kinds, repeated row keys, conflicting reuse of an export
  identity or an observation/capture pair, and malformed dates or
  qualified addresses. Repeating the same export with its rows in another
  order has the same effect as supplying it once. The export key is
  tenant, authority, source kind and export ID.
- When reconstructing a point, Quoin SHALL select the newest effective
  export per expected source observed by that point and available by its
  knowledge cutoff. Capture time breaks ties between observations. Absent,
  partial and stale sources remain explicit. Selecting a newer partial
  export does not restore rows from an older complete export.
- When evaluating a point, Quoin SHALL use FR-268 for approved declarations
  and independently for configured access reconstructed from the selected
  memberships and grants. Starts are inclusive. Revocation and expiry
  are exclusive. The original source export keeps both active and inactive
  rows. The explicit qualified GovernedAsset/Security Asset pair
  identifies the inventory item and the corresponding access resource.
  Quoin verifies the two record kinds and the Security tenant, and refuses
  conflicting bindings within one point. A change of binding between
  points has its own finding and prevents an access-removal conclusion
  from comparing the two identities.
- When comparing approved with configured access, Quoin SHALL identify
  configured allows outside approved access, expected removals that
  still leave configured access, and approved access missing from covered
  configurations. The report flags an active, overdue directory membership
  with a source-declared expected end and active evidence of an orphaned
  account. It distinguishes an account explicitly reported as orphaned
  from a principal missing from a fresh, complete directory population.
- When comparing consecutive points, Quoin SHALL show added, changed and
  removed entitlement rows by source and separately show changes in
  effective decisions. Revocation, expiry or an omitted row only
  establishes effective removal when the configured result denies or
  excludes the permission, the relevant bindings agree, the sources are
  fresh and complete, and the FR-268 traversal is complete. An independent
  surviving access path prevents a removal result.

## Outputs

`quoin entitlement-snapshots --request <file> --module <root>` and the Rust
API return `quoin.entitlement-drift/v1` JSON with the selected dated exports,
source gaps, approved and configured FR-268 reports, drift findings, and
optional row and effective-decision changes. Each projected grant witness
can be joined to its original source and row key. The report is an input
to release change assurance and access review. The caller supplies local
exports and module roots. The reader does not poll providers or make
review, carry-forward or closure decisions.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-270-AC-1 | A directory and three application export kinds pass the v1 schema and importer. Unknown fields, wrong versions, invalid UTC ordering and row/source mismatches are rejected with no accepted export. | Test |
| FR-270-AC-2 | Reordered reingestion is idempotent, conflicting duplicates are rejected, and selecting at two effective or knowledge times returns their distinct authoritative observations without admitting later captures. | Test |
| FR-270-AC-3 | Configured membership and grant paths resolve through FR-268 to qualified Security assets. Distinct inventory identities remain distinct even when their local IDs collide. An invalid pair is rejected and a changed valid pair yields binding drift. | Test |
| FR-270-AC-4 | The report identifies an overdue membership, an orphaned account, a newly widened permission and an approved withdrawal with surviving configured access. A grant-only change appears while the approved revision stays fixed. | Test |
| FR-270-AC-5 | A partially observed, stale or absent export leaves removal unproven. Fresh complete evidence proves removal at the exact revocation boundary only after the last independent path stops. The original revoked row remains in the report. | Test |
| FR-270-AC-6 | The offline CLI consumes the dated exports and module-backed approved snapshots, emits the reusable comparison report with source identifiers and path witnesses, and returns no report for an invalid request. | Test |

## Dependencies

- [Operational control evidence use case](../usecase/US-016-assess-operational-controls.md)
- [FR-268 effective access and delegated administration](./FR-268-effective-access.md)
- [FR-248 customer workflow engine boundary](./FR-248-workflow-engine-contract.md)
