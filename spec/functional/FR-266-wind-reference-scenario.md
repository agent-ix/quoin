---
id: FR-266
title: "Identify the shared synthetic wind scenario and evidence sources"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: implements
  - target: "ix://agent-ix/quoin/FR-059"
    type: references
---

# FR-266: Identify the shared synthetic wind scenario and evidence sources

## Description

When a consumer loads the wind reference scenario, it SHALL resolve a
versioned, offline set of synthetic identities, source records and cases
according to this contract. PLAT-2472 publishes the immutable fixture that
implements the contract. [FR-267](./FR-267-wind-reference-replay.md) specifies
decisions and audience projections.

## Inputs

### Manifest and record bounds

The manifest and normalized record file are UTF-8 JSON. All listed fields are
required unless marked optional. Objects are closed, null and duplicate object
keys are invalid, and IDs are case-sensitive. The same field rules apply to
embedded objects. Record variants admit only the common fields and the fields
of the declared kind.

| Type | Wire value |
| --- | --- |
| Local ID | ASCII matching `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$` |
| Digest | `sha256:` followed by exactly 64 lowercase hexadecimal digits of the exact referenced bytes |
| Instant | Valid Gregorian UTC whole-second timestamp `YYYY-MM-DDTHH:MM:SSZ`, years 0001–9999, seconds 00–59 |
| Interval | Object with `from` and `until` instants, with `from < until`. Contains the start and excludes the end. |
| Relative path | Up to 256 ASCII bytes, slash-separated local ID segments. A segment of `.` or `..`, a symlink, or a resolution outside the bundle root is invalid. |
| Reference list | Array of 0–256 distinct IDs of the stated kind, unless the field requires a positive count |
| Text label | Nonempty UTF-8 string up to 256 bytes, free of control characters |

The manifest has at most 64 KiB and these fields.

| Field | Wire value |
| --- | --- |
| `schema_version` | Integer `1` |
| `scenario_id` | Local ID `wind-reference` |
| `fixture_revision` | Integer 1–2147483647. Revision 1 defines the cases below. |
| `synthetic` | Boolean `true` |
| `records` | Object with `path` and `digest` |
| `artifacts` | 0–256 entries, each with local `id`, `path`, `digest`, and `audience` of `operator`, `shared`, or `public` |
| `cases` | 1–64 entries, each with local `case_id`, case `domain` of `t7`, `fleet_rollout`, `fleet_advisory`, or `brake_example`, `as_of` and `known_at` instants, `input_ids` of normalized records and `expected_decision_ids` of decision IDs. Both lists are nonempty. |

Record files contain a single array of 1–4,096 records. The record file and
each artifact have a limit of 8 MiB and the total manifest-referenced input has
a limit of 64 MiB. IDs are unique in each manifest namespace. Case and record
list order has no semantic effect. The same file path may be named once
within the manifest, including the records path.

Each record has local `record_id`, enum `kind`, local `source_id`, local
`artifact_id`, and `known_at`. This instant captures when the named source
record became available for replay. The artifact is the exact, local source
export or synthetic record that supports the row. Artifact digests establish
byte identity. Authority depends on the registered source.

### Normalized records and authority

Each space-separated field list below describes one JSON object variant. Fields
ending in `_id` are local IDs referring to the named entity, typed record or
manifest entry. Fields ending in `_ids` are reference lists. The sole
`supersedes_id` in any kind, where present below, is optional and references a
prior record of that kind for the same subject. It requires a strictly later
`known_at`. A chain has at most 32 links and one successor per record.

| Kind | Additional fields and values | Authority |
| --- | --- | --- |
| `organisation` | `organisation_id`, `role` = `operator` or `supplier`, `label` | Scenario manifest steward |
| `site` | `site_id`, operator `organisation_id`, `domain` = `t7` or `fleet`, `label` | Operator asset register |
| `equipment` | `site_id`, `equipment_id`, `label` | Operator asset register |
| `alias` | `site_id`, `equipment_id`, `mapping_source_id`, local `alias`, `interval` | Operator asset register, for the named export source |
| `actor` | `actor_id`, `organisation_id`, `role` = `approver`, `group_admin`, `supplier_diagnostician`, `issuer`, `operator_reviewer`, or `independent_reviewer` | Scenario manifest steward |
| `release` | `release_id`, supplier `organisation_id`, `issuer_actor_id`, local `version`, `build_digest`, `tested_config_digest`, nonempty `requirements` of local IDs, `component_version` as a local ID, `package_artifact_id` | Supplier release package |
| `baseline` | `site_id`, `equipment_id`, `expected_release_id`, `interval`, `approval_id`, optional `supersedes_id` | Operator approved baseline |
| `approval` | Approver `actor_id`, `site_id`, `equipment_id`, `action`, `interval`, optional `release_id`, optional `grantee_role`. `approve_installation` requires a release and omits `grantee_role`. Other actions require `grantee_role: supplier_diagnostician` and omit the release. | Operator approvals |
| `grant` | `site_id`, `equipment_id`, `group_id`, administrator `admin_actor_id`, `action`, `interval`, `approval_ids`, `snapshot_id` | Configured access export |
| `membership` | `site_id`, local `group_id`, `actor_id`, administrator `admin_actor_id`, `interval`, `snapshot_id` | Configured access export |
| `installation` | `snapshot_id`, `site_id`, `equipment_id`, local `instance_id`, `installed_digest`, `config_digest`, `effective_at`, `transition` = `install`, `replace`, `rollback`, or `observe`, optional `previous_instance_id` | Operator installation export |
| `snapshot` | `dataset` = `access`, `inventory`, `actions`, or `brake_samples`, `site_id`, nonempty site-scoped `equipment_ids`, `observed_at`, positive integer `expected_count` 1–4,096, integer `seen_count` 0–4,096, `completeness` = `full` or `partial`. `coverage` interval required for `actions` and `brake_samples`, forbidden for `access` and `inventory`. | Registered export source for the dataset |
| `action_event` | `snapshot_id`, `site_id`, `equipment_id`, `actor_id`, `action`, `occurred_at`, `event` = `attempted`, `denied`, or `executed`, local `attempt_id`. Optional `recipient` for an executed read only, one of `HISTORIAN` or `SUPPLIER-ANALYTICS`. | Action or telemetry audit export |
| `advisory` | `advisory_id`, supplier `organisation_id`, issuer `actor_id`, `affected_release_ids`, `awareness_at`, `mitigation_owner_id`, optional `corrective_release_id`, optional `supersedes_id` | Supplier advisory |
| `review` | `actor_id`, `site_id`, `equipment_id`, `release_id`, `snapshot_ids`, `requirement_ids`, `result` = `retested` or `accepted`, `reviewed_at`. The actor is an operator reviewer, both lists are nonempty, and requirement IDs are drawn from the named release. | Operator retest or acceptance record |
| `monitor_capture` | `snapshot_id`, local `rule_id`, local `rule_revision`, `request_artifact_id`, `input_artifact_id`, `output_artifact_id`, local `tool_version`, `mode` = `simulated`, `recorded`, or `live_local` | Simulator for synthetic samples or Filament driver for captured tool output |

The action vocabulary is `read_vibration`, `read_brake_diagnostics`,
`change_settings`, `dispatch`, `approve_installation`. A
`previous_instance_id` is required for replacement and rollback, refers to the
prior instance at the same equipment key, and is forbidden on install and
observe. Each transition other than `observe` starts a distinct instance. An
observation keeps the instance ID. For each installation,
`effective_at <= snapshot.observed_at <= known_at`. Snapshot children share
the snapshot's dataset, source and site, fall within its equipment scope, and
are known by its `known_at`. An event falls within the snapshot's coverage and
at or before its observation time. A denial or execution references a prior or
simultaneous attempt for the same actor, action, and equipment. A denied
attempt and an executed attempt are mutually exclusive for one `attempt_id`.
An issue, approval or review artifact binds the same identifiers as its
normalized record. Its registered issuer must hold the required role in the
organisation that controls the recorded site or release.

The fixture authority registry is fixed in revision 1. Source IDs `SCENARIO`,
`ASSETS`, `RELEASES`, `BASELINE`, `APPROVALS`, `ACCESS`,
`INVENTORY-A`, `INVENTORY-B`, `AUDIT`, `ADVISORIES`, `REVIEWS`,
`SIMULATOR`, and `FILAMENT` respectively identify the authorities in
the table. `ACCESS` owns access snapshots, the two inventory sources own
inventory snapshots, `AUDIT` owns action snapshots, and `SIMULATOR` owns
brake sample snapshots. `FILAMENT` owns captured real tool output
(`recorded` and `live_local`). A simulated verdict has source `SIMULATOR`.
Every input is synthetic, including inputs to a real local tool.

### Revision 1 identifiers

| Identity | Stable ID and scope |
| --- | --- |
| Operator and supplier | `NORTH-OP` (North Reach Wind), `MERE-SUP` (Mere Turbine Works) |
| Actors | `OP-APPROVER`, `OP-GROUP-ADMIN`, `VENDOR`, `SUP-ISSUER`, `OP-REVIEWER`, `INDEP-REVIEWER` respectively have the six roles above. The diagnostician and issuer belong to the supplier, the others to the operator. The independent reviewer is distinct from the approver, issuer and operator reviewer. |
| Original maintenance identity | Site `LEGACY`, equipment `T7`, corpus member `example/wind`. Original query subjects are `ix://example/wind/T7`, `ix://example/wind/T7-VIBRATION` and `ix://example/wind/T7-COMMAND`. The group IDs are `DIAGNOSTICS` and `RESIDUAL-DIAGNOSTICS`. |
| Fleet equipment | `NORTH/T-01`, `NORTH/T-02`, `SOUTH/T-03`, `SOUTH/T-04`. These are tuples of site and equipment IDs. |
| Supplier releases | `FW-1` version `1.0.0`, `FW-2` version `1.1.0`, `FW-3` version `1.1.1`. All are synthetic. |
| Fleet change | `REQ-BRAKE-VIEW` changes read-only brake diagnostics in `FW-2`. Its tested condition excludes supplier `change_settings` and `dispatch` grants. `FW-3` retains this requirement with a corrective component release. |
| Fleet advisory and monitor example | `ADV-FW-2` affects only `FW-2`. `BRAKE-SAMPLE` revision `1` is the optional Filament sample rule. |

## Behavior

The fixture loader SHALL identify equipment by the tuple of operator, site and
equipment ID. An input with an external alias resolves only through one active
mapping for the tuple of registered source, site and alias at its observation
instant. Display names can repeat. An absent mapping yields
`identity_unresolved`. Conflicting mappings, an explicit ID that disagrees
with its mapping, and any proposed mapping between `LEGACY/T7` and a fleet
unit yield `identity_conflict`. Import retains the source and rejection reason
and withholds the typed join. Exact duplicate records are idempotent across
imports. Different records with one `record_id` produce
`record_id_collision`, preserving the previous record and its provenance.

The fixture loader SHALL reject an invalid shape, reference, provenance role,
path or size with `invalid_fixture` and a safe field identifier. It returns
`content_mismatch` for absent or altered referenced bytes. Unsupported manifest
versions or fixture revisions return `unsupported_replay`. Each rejection
precedes use of any case input. A valid bundle can contain partial source
exports and records of rejected source rows. The PLAT-2473 normalization
adapter retains the raw export and its row rejections. The typed case
uses the corresponding partial snapshot and omits the rejected join.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-266-AC-1 | The revision 1 bundle resolves the two organisations, all six actor roles, three release IDs, legacy site and four fleet units with the exact identities above and verifies every cited artifact digest. | Test |
| FR-266-AC-2 | A repeated display label resolves through source, site and alias together. Missing, conflicting and cross-domain aliases report the specified failure and produce no joined equipment row. | Test |
| FR-266-AC-3 | An exact repeated source record produces one record. A duplicate ID with different content retains the original and reports `record_id_collision`. | Test |
| FR-266-AC-4 | An unknown schema or fixture revision, malformed timestamp, forbidden field, dangling typed reference, unregistered authority, escaping path, oversized input or changed artifact yields the specified admission failure before case evaluation. | Test |
| FR-266-AC-5 | Imported histories keep the same release on multiple distinct equipment instances and preserve replaced and rolled-back instances. A rollback with no prior instance at that equipment key fails validation. | Test |

## Dependencies

- [US-016](../usecase/US-016-assess-operational-controls.md) defines the
  practitioner need. [FR-059](./FR-059-operational-evidence-records.md) owns
  operational evidence envelopes. The synthetic scenario records carry no
  operational evidence strength and use a separate manifest discriminator.
- [FR-267](./FR-267-wind-reference-replay.md) consumes these records.
  [IT-005](../integration/IT-005-wind-reference-offline-replay.md) specifies
  integration acceptance.
