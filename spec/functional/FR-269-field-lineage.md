---
id: FR-269
title: "Trace declared field lineage and destination access"
type: FR
relationships:
  - {target: "ix://agent-ix/quoin/US-016", type: implements}
  - {target: "ix://agent-ix/quoin/FR-268", type: depends_on}
  - {target: "ix://agent-ix/quire-rs/FR-103", type: depends_on}
  - {target: "ix://agent-ix/spec-objects-architecture/FR-015", type: depends_on}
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
a `data_field`, `data_schema`, `part`, or `data_sink`. For an upstream
location, Quoin SHALL find fields through reverse `located_in`. For an
upstream sink, Quoin SHALL also find fields through an authored delivery
from a part or from a connection used by a field mapping.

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
  leave the affected source class in place. When the decision has a unique
  resolved source class, Quoin SHALL retain unrelated valid substitutions.
  When the affected source class cannot be identified, Quoin SHALL
  retain all original classes on that mapping. For a proposed or rejected decision,
  Quoin SHALL supply no class replacement. Quoin SHALL report a connection or sink
  classification as context separate from field assignments.
- When a branch lacks a usable mapping endpoint, transform operation,
  location or classification, Quoin SHALL return a gap naming that record.
  When an explicitly scoped connection has no mapping, Quoin SHALL report a coverage gap.
  Quoin SHALL retain an upstream sink's delivery witness even when the
  delivering connection supplies no field mapping.
  Quoin SHALL retain source gaps and bounds that suppressed results and mark the report partial.
- Quoin SHALL apply the rule of [FR-268](./FR-268-effective-access.md) for
  sources that were not read in full to every relation it follows: a record file
  that was not loaded, and a declaration that names a record in a repository
  outside the request, are gaps in `path_gaps`. So is a record that departs from
  its type, where that rule counts it. The rule also covers the
  `scopes_field_lineage` relation of a connection. A record of another type that
  has this relation to a traced field is a `type_mismatch` gap. With a gap from a
  file that was not loaded, from a repository outside the request, from a departing
  record or from `scopes_field_lineage`, a destination is never absent.
  The rule covers the `protects` relation of a control too: a record of another
  type that protects a traced record is a `type_mismatch` gap, and a control
  with a relation or key that cannot be read is a gap by the rule above. Such a
  gap makes the report partial. It changes no destination, as a control adds no
  flow. A mapping that declares no source
  or no target can belong to any branch, so it is an incomplete mapping in every
  trace. A proposed or rejected reclassification changes no class, so its
  references are no gap. A connection that scopes a field in such a repository
  counts as explicitly scoped.
- Quoin SHALL list a control only when it is in force on the UTC day of `as_of`.
  A control whose `status` is `rejected` is not in force, and neither is one whose
  `validity_interval` has ended or not started. A control that states neither field
  is in force. Both fields are read as in quire-rs
  [FR-105](ix://agent-ix/quire-rs/FR-105).
- Quoin SHALL apply the rule of [FR-268](./FR-268-effective-access.md) for the age
  of a snapshot. When a member has no observation, or one that does not cover the
  instant of the request, the gap is in `path_gaps` and no destination is declared
  or absent: each one is unknown. The paths found in the records stay in the
  report, which lists the stated `observations`.
- For each reached field location and delivery sink and each additional
  supplied destination binding, Quoin SHALL return the FR-268 resource
  access report at the request scope and instant when both binding endpoints resolve.
  When a binding endpoint is unresolved in an incomplete snapshot, Quoin SHALL report a gap and withhold access for that destination.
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
When a binding endpoint fails to resolve in a complete snapshot, Quoin SHALL refuse the binding.
Malformed JSON, unknown request fields, invalid roots and fatal
Quire policy errors SHALL produce no report. A well-formed request against
unavailable or incomplete snapshots SHALL produce a partial report.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-269-AC-1 | A downstream diagnosis trace through a rename recovers the backup, screen, log and AI prompt. The report retains the diagnosis classification, distinct mapping and location occurrences, an authored boundary, declared control, recipient and purpose. | Test |
| FR-269-AC-2 | An upstream supplier analytics sink recovers T7 and T8 separately through a connection. Direct field locations and deliveries from a part are also traversable. An approved substitution changes only its named source class. A proposed or conflicting decision leaves the affected class on its branch. | Test |
| FR-269-AC-3 | A missing mapping endpoint, incomplete transform operation, field without a classification and a marked connection without a mapping each yields a distinct gap. An upstream sink retains the delivery witness for an unmapped connection. An unresolved approval retains the affected source class and preserves an independent valid substitution. | Test |
| FR-269-AC-4 | Both alternatives through a diamond survive when a later edge closes a cycle. The closed branch terminates. Each reached depth, path or work bound marks the report partial and retains paths already found. | Test |
| FR-269-AC-5 | Each modeled destination has a scoped access report or a binding gap. An allowed bound destination outside the trace is marked absent only with complete structural evidence. Partial evidence keeps the declaration unknown. An unresolved binding in an incomplete snapshot yields unknown access. Denied or unknown access never becomes an allowance. | Test |
| FR-269-AC-6 | The CLI loads explicit module and snapshot roots and emits the reusable report as JSON. A malformed request or a binding naming a nonexistent destination in a complete snapshot produces no report. | Test |
| FR-269-AC-7 | A field mapping that is cut off inside its frontmatter makes the report partial with a gap that names the file, and the bound destination it led to is unknown and not absent. | Test |
| FR-269-AC-8 | A connection, sink or classification in a repository that the request does not name is a `missing_member` gap, and an unreached bound destination is unknown. A rejected reclassification that names such a repository is no gap. | Test |
| FR-269-AC-9 | A mapping without a source, which no search from a source field finds, is an `incomplete_mapping` gap that names it, and an unreached bound destination is unknown. A mapping whose source has no record, met by a trace from another field, is a `dangling_target` gap and the report is partial. | Test |
| FR-269-AC-10 | A misspelled key or relation on a field, a field mapping, a connection, a part, a sink or a reclassification that the trace reads is an `invalid_declaration` gap that names it, and an unreached bound destination is unknown. So is a connection whose `scopes_field_lineage` relation is misspelled. A record of another type with this relation to a traced field is a `type_mismatch` gap. An undeclared key on a mapping that the trace does not reach is no gap. | Test |
| FR-269-AC-11 | In the published wind farm example, the open window declares the historian and the supplier analytics, and the report is complete. With the supplier mapping cut off inside its frontmatter, or with a misspelled relation in it, the report is partial and the supplier analytics are unknown. | Test |
| FR-269-AC-12 | A flow repository without an observation, or with one that ended before the instant of the request, makes the report partial, with a gap in `path_gaps` that names it. A destination that the trace reaches and one that it does not reach are both unknown, no access is allowed at either, and the paths stay listed. In the published wind farm example, the records of the open window declare no destination for 11:05. | Test |
| FR-269-AC-13 | A control whose `protects` relation or entry key is misspelled, or a record of another type that protects a traced record, makes the report partial with a gap in `path_gaps` that names it, and the destinations keep their declarations. A readable control that protects a record outside the trace is no gap. | Test |
| FR-269-AC-14 | A control that protects a traced record is not listed, in `controls` or in `records`, when its `status` is `rejected` or its `validity_interval` does not cover the whole UTC day of `as_of`. A control that states neither field is listed, as is one whose interval covers that day. A value that cannot be read lists nothing. | Test |

## Dependencies

- [FR-103](ix://agent-ix/quire-rs/FR-103) owns typed structural occurrences,
  source gaps, time, policy and traversal bounds.
- [Architecture FR-017](ix://agent-ix/spec-objects-architecture/FR-017) owns
  field lineage and its scope relation. [FR-015](ix://agent-ix/spec-objects-architecture/FR-015)
  owns destination sinks and the delivery edges from parts and connections.
- [Security FR-046](ix://agent-ix/spec-objects-security/FR-046) and
  [FR-047](ix://agent-ix/spec-objects-security/FR-047) own classification
  characteristics and decision records. Security's `protects` relation
  supplies declared control context.
- [FR-268](./FR-268-effective-access.md) owns point-in-time access decisions.
  Lineage supplies the input bindings and reports declarations independently.
  The report supplies modeled paths for downstream offline replay. It
  supplies no finding of an observed transfer or actual receipt.
