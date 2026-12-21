---
id: FR-269
title: "Trace declared field lineage and destination access"
type: FR
relationships:
  - {target: "ix://agent-ix/quoin/US-016", type: implements}
  - {target: "ix://agent-ix/quoin/FR-268", type: depends_on}
  - {target: "ix://agent-ix/quire-rs/FR-103", type: depends_on}
  - {target: "ix://agent-ix/spec-objects-architecture/FR-017", type: depends_on}
  - {target: "ix://agent-ix/spec-objects-security/FR-046", type: depends_on}
  - {target: "ix://agent-ix/spec-objects-security/FR-047", type: depends_on}
---

# FR-269: Trace declared field lineage and destination access

## Description

Quoin SHALL trace declared field occurrences toward their destinations or back
to their sources. It SHALL associate destination access decisions with those
paths and distinguish declared flow from allowed access.

## Inputs

The request SHALL supply a qualified starting address, a direction, a tenant,
a UTC evaluation instant, bounds, and explicit snapshot members with their
coverage. A downstream seed SHALL be a `data_field`. An upstream seed SHALL be
a `data_field`, a field location, or a `data_sink` reached through a
connection. An upstream recipient is identified by its declared sink address.

The caller MAY supply destination bindings. Each binding names one qualified
location or sink, one Security asset and one operational action. The access
evaluation also accepts the optional condition inputs owned by FR-268.
The architecture model and the access model give these records separate
identities. A shared name, processor or tenant establishes no binding.

The depth bound counts field mappings in one branch and accepts 0–64. The path
bound accepts 1–10,000 and limits retained branches as well as each native
search. The work bound accepts 1–100,000 and limits branch expansion as well
as each native search. Each constituent access evaluation uses the same path
and work bounds. Bindings cannot outnumber the path bound.

## Outputs

Quoin SHALL return a typed report containing the request, source coverage,
ordered branch paths, scoped destination decisions, and gaps. The report
SHALL identify field paths, mapping kind and operation, field locations,
delivery sinks, recipient and purpose attributes, boundary crossings and
declared controls. It SHALL retain the native located occurrence of every
traversed FR-103 relation and the source location of each reported record.

## Behavior

- Quoin SHALL use the typed families admitted by the `regulated-assurance`
  version 1 policy of the combined Architecture, Security and Governance
  module set. It SHALL follow pairs of `maps_from` and `maps_to` occurrences
  and keep distinct witnesses through joins and forks. Quoin SHALL stop
  expanding when a branch revisits a field and retain the closing hop.
  Quoin SHALL evaluate another branch that reaches the same field.
- Quoin SHALL compute classifications in source-to-destination order for
  each returned branch. It SHALL begin with the branch's starting field
  assignments and add independent assignments at the field where declared.
  Along each mapping it SHALL carry forward each existing class, except
  for an unambiguous, matching substitution supported by an approved
  FR-047 record. An incomplete, conflicting or unresolved decision SHALL
  leave the affected source class in place. For a proposed or rejected decision,
  Quoin SHALL supply no class replacement. Quoin SHALL report a connection or sink
  classification as context separate from field assignments.
- When a branch lacks a usable mapping endpoint, transform operation,
  location or classification, Quoin SHALL return a gap naming that record.
  When an explicitly scoped connection has no mapping, Quoin SHALL report a coverage gap.
  Quoin SHALL retain source gaps and bounds that suppressed results and mark the report partial.
- For each reached field location and delivery sink and each additional
  supplied destination binding, Quoin SHALL return the FR-268 resource
  access report at the request scope and instant when a binding exists.
  A reached destination without a binding SHALL have unknown access and
  a named gap. Quoin SHALL mark a destination declared when the trace reaches it,
  absent only when the structural search establishes absence, and otherwise
  unknown. The result SHALL preserve allowed, denied and unknown access
  separately from the declaration verdict.
  When access is allowed at an absent destination, Quoin SHALL report allowed access without a declared flow path.
- Quoin SHALL provide the same typed report through its reusable Rust
  interface and the offline `quoin field-lineage` command.
  The command SHALL accept a JSON request file and explicit module roots.

## Error Conditions

Quoin SHALL refuse an invalid scope, seed kind, destination or access binding, or bounds.
Malformed JSON, unknown request fields, invalid roots and fatal
Quire policy errors SHALL produce no report. A well-formed request against
unavailable or incomplete snapshots SHALL produce a partial report.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-269-AC-1 | A downstream diagnosis trace through a rename recovers the backup, screen, log and AI prompt. The report retains the diagnosis classification, distinct mapping and location occurrences, an authored boundary, declared control, recipient and purpose. | Test |
| FR-269-AC-2 | An upstream supplier analytics sink recovers T7 and T8 separately. An approved substitution changes only its named source class on the T7 branch. A proposed or conflicting decision leaves the source class on its branch. | Test |
| FR-269-AC-3 | A missing mapping endpoint, incomplete transform operation, field without a classification and a marked connection without a mapping each yields a distinct gap. Unresolved or ambiguous approvals retain the source class. | Test |
| FR-269-AC-4 | Both alternatives through a diamond survive when a later edge closes a cycle. The closed branch terminates. Reaching a request bound marks the report partial and retains paths already found. | Test |
| FR-269-AC-5 | Each modeled destination has a scoped access report or a missing-binding gap. An allowed bound destination outside the trace is marked absent only with complete structural evidence. Partial evidence keeps the declaration unknown. Denied or unknown access never becomes an allowance. | Test |
| FR-269-AC-6 | The CLI loads explicit module and snapshot roots and emits the reusable report as JSON. An invalid request produces no report. | Test |

## Dependencies

- [FR-103](ix://agent-ix/quire-rs/FR-103) owns typed structural occurrences,
  source gaps, time, policy and traversal bounds.
- [Architecture FR-017](ix://agent-ix/spec-objects-architecture/FR-017) owns
  the field, location, connection and sink vocabulary. Its lineage scope
  relation supplies coverage context, separate from traversal.
- [Security FR-046](ix://agent-ix/spec-objects-security/FR-046) and
  [FR-047](ix://agent-ix/spec-objects-security/FR-047) own classification
  characteristics and decision records. Security's `protects` relation
  supplies declared control context.
- [FR-268](./FR-268-effective-access.md) owns point-in-time access decisions.
  Lineage supplies the input bindings and reports declarations independently.
  The report supplies modeled paths for downstream offline replay. It
  supplies no finding of an observed transfer or actual receipt.
