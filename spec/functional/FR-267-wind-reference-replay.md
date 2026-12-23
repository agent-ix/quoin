---
id: FR-267
title: "Publish the expected wind reference decisions with scoped evidence"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: implements
  - target: "ix://agent-ix/quoin/FR-266"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-060"
    type: references
  - target: "ix://agent-ix/quoin/FR-098"
    type: references
  - target: "ix://agent-ix/engineering-assurance/FR-041"
    type: depends_on
---

# FR-267: Publish the expected wind reference decisions with scoped evidence

## Description

Quoin SHALL publish, for each named wind reference case, the decisions that
follow from its fixture, case clock and evidence. Quoin checks the form of these
decisions and does not calculate them. In this document a replay is a
calculation by another program. What that program states about a case belongs to
the program that writes the page. Decisions remain scoped to their case, its
evidence and its audience. The inputs are synthetic.

## Inputs

The [FR-266 manifest](./FR-266-wind-reference-scenario.md) supplies the fixture
and the exact record IDs for each case. The caller selects a case and audience.
The manifest supplies `as_of` (domain time) and `known_at` (evidence cutoff).
[IT-004](../integration/IT-004-customer-journey-acceptance.md) selects the
supported stack and owns executable prerequisite and admission decisions.
The wind cases use its registry and entry point. Captured tool data identifies
the tool that produced it.

## Behavior

### Time, authority and decision rules

- The expected decisions take domain time exclusively at `as_of`, using only
  listed records with `known_at` at or before the case cutoff. Wall time,
  timezone, file timestamps, import order and cache state cannot affect
  decisions. Future observations and effective changes cannot answer a
  present query. A superseded source record remains visible on replay at the
  old cutoff. A later cutoff takes an eligible successor for the same
  decision input and leaves the earlier case and its outputs intact.
- A point snapshot is fresh when its age at `as_of` is 0–900 seconds inclusive.
  The end of event coverage is exclusive. A full snapshot requires matching
  expected and seen coverage counts and the FR-266 validation result for the
  snapshot, with zero rejected or conflicting rows within the requested scope.
  An unverified binding produces `coverage_unverified`. Counts measure source-declared coverage units
  such as site partitions or fixed observation segments, including explicit
  empty units. Counts of retained events alone cannot establish coverage.
  A partial, stale or absent snapshot can supply an attributed observation,
  but absence of an event, grant or installation in it supplies no negative
  finding. Choose the latest eligible observation per dataset and equipment
  scope. Admissible equal-time exports that disagree yield
  `conflicting_evidence`, and a latest partial snapshot cannot be replaced
  by an older full snapshot to assert current completeness.
- At each instant, an operator approval defines declared authority for its
  exact actor role, equipment and action. A configured path exists only
  through active membership and grant rows in the selected access snapshot.
  Approval and configured paths are evaluated separately. An access closure
  ends the access of its case. It needs a fresh full snapshot after the
  relevant removal showing no active path for the persons of the case, with the
  old grant and its administrator still traceable. The operator
  is the organisation that the register names for the site. The persons of the
  case are the actors with a role of a cited approval, the actors of the cited
  memberships and every actor of another registered organisation, whatever its
  role. The crew is each registered actor of the operator who is no person of
  the case. A grant may remain as standing access only when all of this holds.
  The grant and at least one membership in force of its group are in a current
  full export of the equipment. The grant and every membership in force of its
  group, in any export, began before the first cited approval. The
  administrator of the grant, and the member and the administrator of each of
  these memberships, are crew. Each approval that the grant names is known, in
  force and only for a role of the crew. A grant that names no approval may
  remain. Attempts,
  recorded denials and executions come from their own events. The replay
  keeps potential destinations and observed recipients separate. For each
  case `audit_requests` entry, join the expected decision ID and equipment
  subject, and report the declared interval at the case `known_at` cutoff.
  A full audit result requires validated action exports that cover the whole
  interval and were observed and known by its cutoff. Retain partial evidence,
  including events seen, when full coverage cannot be shown. If no export is
  admissible, retain the same interval and cutoff with `unknown`, empty
  `snapshot_ids` and `event_ids`, and `missing_evidence`.
- An installation digest joins a supplier release only on an exact, unique
  digest. Select the unique effective baseline and its approval at `as_of`.
  Missing, stale or conflicting inventory, or a missing or ambiguous baseline,
  yields `unknown` before any release comparison. If both releases are known
  and differ, yield `withheld` with `prior_release` even when the installed
  release was independently approved or other eligibility evidence is missing.
  Once the releases match, evaluate the remaining evidence. A signed
  supplier package verifies release, issuer, tested configuration, included
  requirements, assumptions, limitations and disclosed evidence under the
  existing signed export contract. Local rollout eligibility additionally
  requires matching installed and tested configuration, an active installation approval for the installed release,
  and a fresh full access snapshot without an out-of-condition action.
  Missing or stale inputs yield `unknown`. A fresh known mismatch yields
  `withheld` with the conflicting input and the responsible actor. A
  confirmed correction requires new full exports and a review record tied
  to that release and those exports. `eligible` records a testable match
  to conditions. Record `accepted` only after verifying a separate signed
  operator review against that eligible decision.
  A rollback is a new instance on the earlier release, and current
  eligibility is evaluated again against its baseline and evidence.
- For a covered equipment identity, a fresh uniquely identified installed
  release in the advisory's affected set yields `confirmed`, another known
  release yields `excluded`, and incomplete, missing, stale or conflicting
  inventory yields `unknown`. Duplicate input keeps one advisory fact and one
  per-unit result. A current decision records its earlier evidence when
  superseded. The advisory replay leaves the original PLAT-2463 journey
  independently runnable.

### Local operator acceptance

Verify the `accepted` review through Engineering Assurance
[FR-041](ix://agent-ix/engineering-assurance/FR-041), using `approval-verify --request -`
with its `engineering-assurance.approval-verify-request/v1` JSON request.
Materialize the case's `operator_approval.repository_bundle_artifact_id` as a
fresh local Git repository inside the isolated run. Pass its absolute path as
`repository` and select the normalized review's `approval_tag` there as `tag`.
Pass the absolute file path of `operator_approval.allowed_signers_artifact_id`
as `allowed_signers`. The operator case author supplies these two distinct
operator artifacts outside the supplier disclosure. Use only local objects,
without Git transport or inherited signer configuration.

The request's `record_id` is the review's `record_id`. For `record_digest`,
remove `approval_tag`, sort `snapshot_ids` and `requirement_ids` by ASCII ID,
and compute SHA-256 over the RFC 8785 canonical UTF-8 JSON bytes of the remaining
review, without a terminal newline. Encode the result as `sha256:` followed by
64 lowercase hexadecimal digits. This binds the site and equipment, release,
review outcome and time, reviewer, both evidence lists and the review's source
reference. Accept only a successful `approved` result that matches the selected
tag, ID, digest and allowed-signers source, with exactly the signed meaning
`wind-site-rollout-accepted`. The verified principal must equal the `actor_id`
of the recorded `operator_reviewer`. Use the same admitted release, requirements
and evidence as the eligible decision.
Verification failure, a mismatch, or a missing or untrusted signer leaves
eligibility intact and records `local_approval_unverified` without acceptance.
The supplier trust source grants no operator authority.

### Advisory clock binding

Core replay uses the fixture's supplied `clock_result` records on the IT-004
stack. Select the unique case-listed applicable `advisory_clock` binding that
references the eligible advisory revision and its operator-reviewed incident and
source pack. Its `reviewed_at` must be at or before the case `as_of`. Select a
unique case-listed `clock_result` known by the cutoff.
Its `case_id`, `as_of` and `case_known_at` must equal the manifest case values.
Its advisory record and awareness instant must match the selected advisory.
Its `clock_record_id`, incident ID, source pack ID and revision, and set of
receipt IDs must match the selected review. Every receipt must belong to that
incident and be known by the case cutoff, with `sent_at <= as_of`.

For the `early_warning` stage, a sent status requires one receipt in the
selected set, with its stage and ID matching the result. `sent_on_time`
requires `sent_at <= due_at` and
`sent_late` requires `sent_at > due_at`. With no receipt, `due` applies at or
before `due_at` and `overdue` after it. If a binding or status check fails,
withhold the stage with `clock_input_unverified` and keep the equipment impact.
Copy the supplied stage and cite the result, review, advisory and receipt
records. An awareness correction selects a new advisory revision, review and
supplied result. Earlier case inputs and outcomes remain replayable. Core
acceptance records a replay of the supplied result. A future released-tool
clock adapter can calculate and compare an independent result in a separate
case once its release is admitted. Receipt delivery is local-stub only.

### Revision 1 worked decisions

The T7 clock date is `2026-02-10` UTC. Approval `A-T7` is issued by
`OP-APPROVER` to the `supplier_diagnostician` role for `LEGACY/T7`
`read_vibration`, from `09:00:00Z` inclusive to `11:00:00Z` exclusive.
`VENDOR` is the only supplier diagnostician. Grant `G-T7` for
`DIAGNOSTICS` covers the same interval. Grant `G-RESIDUAL` for
`RESIDUAL-DIAGNOSTICS` has no approval, is effective from `10:30:00Z`
to `12:00:00Z`, and has administrator `OP-GROUP-ADMIN`. Its active
membership and grant still appear in `ACCESS-T7-EXPIRED` and are removed
from `ACCESS-T7-CLOSED`. Each point query below uses a full access snapshot
observed at its query time with distinct IDs `ACCESS-T7-BEFORE`,
`ACCESS-T7-OPEN`, `ACCESS-T7-EXPIRED`, and `ACCESS-T7-CLOSED`.

| Case ID | Decision ID and time | Expected result |
| --- | --- | --- |
| `WIND-T7-BEFORE` | `WF-D001` at 08:59:59 | Vibration yields `out_of_scope` and configured access is absent. |
| `WIND-T7-OPEN` | `WF-D002` at 09:00:00 | Vibration is `allowed` through `DIAGNOSTICS`. T7 settings, dispatch, and every other turbine remain outside approval. The audit export captures a vibration read to `HISTORIAN` and separately to `SUPPLIER-ANALYTICS`, with matching attempts and executions. A dispatch attempt has a denial, with no execution in its fully covered segment. |
| `WIND-T7-EXPIRED` | `WF-D003` at 11:00:00 | The original permission expires and `residual_access` cites `RESIDUAL-DIAGNOSTICS`, its administrator and the observation gap from the partial action export. |
| `WIND-T7-CLOSED` | `WF-D004` at 11:15:00 | Fresh full access after the removal yields `closed`. A fresh partial export would leave closure `unknown`. |

Use these manifest audit requests. The T7 access decision stays at the named
instant even when its action evidence has a later cutoff.

| Case and decision | Subject | Interval (UTC) | Evidence cutoff (UTC) |
| --- | --- | --- | --- |
| `WIND-T7-OPEN`, `WF-D002` | `LEGACY/T7` | 2026-02-10 [09:00:00, 09:05:00) | 2026-02-10 09:05:00 |
| `WIND-T7-EXPIRED`, `WF-D003` | `LEGACY/T7` | 2026-02-10 [10:55:00, 11:00:00) | 2026-02-10 11:00:00 |
| `WIND-FLEET-ROLLOUT`, `WF-D012` | `NORTH/T-02` | 2026-12-21 [09:50:00, 10:00:00) | 2026-12-21 10:00:00 |

Use a full action export for `WF-D002`. Omit one or more coverage units from
the action export for `WF-D003`. Other T7 cases have cutoff equal to their
decision time.

The fleet uses `2026-12-21` UTC. The initial decision and cutoff are
`10:00:00Z`. Both sites have an approved expected baseline of `FW-2`.
The fixture holds the installed, tested and overridden configuration digests
as references to distinct synthetic artifact bytes. Installed inventory for
T-01, T-02 and T-04 is full and observed at `09:55:00Z`. T-03 has a full
export observed at `09:44:59Z` with `FW-2`, exactly one second outside
freshness at the decision. At `09:45:00Z` the same observation would be fresh.
T-01 has matching access and an active installation approval. T-02 has an
operator-local override that gives the supplier effective `change_settings`
and conflicts with the tested configuration. `OP-GROUP-ADMIN` owns
the access path. T-04 has `FW-1` still installed, with matching `FW-1`
configuration, active `FW-1` installation approval and fresh clean access.
It would be eligible under a current `FW-1` baseline. T-01 also has an earlier
`FW-1` installation retained in history. Marks on the shared fixture timeline
describe read-only assurance decisions.

| Case ID | Decision ID | Expected result |
| --- | --- | --- |
| `WIND-FLEET-ROLLOUT` | `WF-D011` (T-01), `WF-D012` (T-02), `WF-D013` (T-03), `WF-D014` (T-04) | In order, `eligible`, `withheld` with `scope_override` and retest required, `unknown` with `stale_inventory`, and `withheld` with `prior_release`. The T-02 permission is a configured path. Its separate audit rows report an attempted and denied settings action, with no execution claim. |
| `WIND-FLEET-ADVISORY` | `WF-D021` through `WF-D024` in equipment order | `ADV-FW-2` confirms T-01 and T-02, keeps T-03 unknown, and excludes T-04. The local T-02 override changes rollout eligibility without changing installed-release impact. Missing inventory stays unknown. |
| `WIND-FLEET-RETEST` | `WF-D031` (T-02) at 10:31:00 | Preserve `WF-D012`. New full access and inventory exports at 10:30:00 show that the override is removed and the installed configuration matches. A 10:31:00 operator retest cites both exports and `REQ-BRAKE-VIEW`. The decision is `eligible`. |
| `WIND-FLEET-ACCEPTED` | `WF-D032` (T-02) at 10:32:00 | `OP-REVIEWER` supplies a signed `accepted` review of the same subject, release, requirement and exports as `WF-D031`. The case uses `OP-REVIEW-REPO` as its repository bundle artifact and `OP-LOCAL-SIGNERS` as its separate trust artifact. The decision is `accepted` with `WF-D031` as its previous decision. |
| `WIND-FLEET-ROLLBACK` | `WF-D041` (T-01) at 10:46:00 | A new operator-approved baseline effective at 10:45:00 names `FW-1`. The new rollback instance at 10:45:00 references the prior T-01 instance. Inventory and access observed at 10:46:00 confirm eligibility for the old release. `WF-D011` and the historical confirmed advisory result remain replayable at the initial cutoff. |
| `WIND-FLEET-ADVISORY-UPDATE` | `WF-D051` (T-02) at 11:00:00 | A corrected advisory known at 10:40:00 replaces awareness time 09:55:00 with 09:50:00. T-02 has installed the corrective `FW-3` according to a full 10:59:00 snapshot, so the current impact is `excluded`. The amended clock and original stages retain their own cutoff and source records. |

The initial advisory case binds `ADV-FW-2-INITIAL` to `CLOCK-INITIAL`, incident
`INC-FW-2`, and synthetic source pack `CLOCK-EXAMPLE` revision `1`. Supplied
result `CLOCK-RESULT-INITIAL` carries awareness at 2026-12-21T09:55:00Z, `as_of`
and `case_known_at` at 2026-12-21T10:00:00Z, and an empty receipt list. Its
`early_warning` stage is `due` at 2026-12-22T09:55:00Z. The update binds
`ADV-FW-2-CORRECTED` to `CLOCK-CORRECTED` for the same incident and source pack.
Supplied result `CLOCK-RESULT-CORRECTED` carries awareness at
2026-12-21T09:50:00Z and both case times at 2026-12-21T11:00:00Z. Its
`early_warning` stage is `sent_on_time` with a due instant of
2026-12-22T09:50:00Z. Its only receipt is `RECEIPT-EARLY`, which records the
local-stub receipt at 2026-12-21T10:10:00Z. The supplied results apply only to
these synthetic cases.

Fixture revision 1 has no `WIND-BRAKE-EXAMPLE` case. QSL-4958 owns the versioned
rule, captured bytes and detailed monitor vectors of that example. What a page
says about its readings belongs to the program that writes the page.

### Decision records and replay compatibility

The operator replay returns one JSON object with `schema_version: 1`,
`scenario_id`, `fixture_revision`,
`case_id`, `as_of`, `known_at`, `decisions` (sorted by decision ID) and
`tools` (0–16 entries sorted by repository, version, mode and artifact ID, with
absent IDs before present IDs). Each tool entry
records `repository` as `<org>/<repo>` with each part a local ID, exact
`version` as a text label, and
`mode` = `simulated`, `recorded`, or `live_local`. Captured output
retains its original mode and tool identity and requires `artifact_id`.
The field is omitted for observations with no capture.
Each decision has these fields.

| Field | Wire value |
| --- | --- |
| `decision_id` | Stable, manifest-declared local ID, unique within a fixture revision |
| `subject` | Object with `site_id` and `equipment_id` |
| `kind` | `access`, `rollout`, `advisory`, or `monitor` |
| `outcome` | `allowed`, `out_of_scope`, `residual_access`, `closed`, `eligible`, `accepted`, `withheld`, `confirmed`, `excluded`, `pending`, `violation`, or `unknown` |
| `basis_ids`, `gap_codes` | Sorted lists of record IDs and local IDs. Gap codes include `missing_evidence`, `partial_coverage`, `coverage_unverified`, `stale_inventory`, `stale_access`, `conflicting_evidence`, `installation_conflict`, `scope_override`, `prior_release`, `retest_required`, `local_approval_unverified` and `clock_input_unverified`. |
| `owner_id` | Actor responsible for the decision or the visible corrective action |
| `release_id`, `previous_decision_id` | Optional local IDs. Required release ID for a known joined release, optional ID of the superseded decision where present. |
| `access` | Required for kind `access`, forbidden otherwise. Object with `declared` = `allowed` or `out_of_scope`, `configured` = `present`, `absent`, or `unknown`, and sorted `grant_ids`. |
| `audit` | Required for a decision with a matching manifest audit request, omitted otherwise. Object with the request's `interval`, evidence `known_at` (the case cutoff), sorted `snapshot_ids`, `completeness` = `full`, `partial`, or `unknown`, and sorted `event_ids`. The snapshot IDs resolve to action exports for the requested subject. |
| `clock` | Present on an advisory decision with an admitted supplied result. Object with `advisory_record_id`, `clock_record_id`, `clock_result_id`, sorted `receipt_ids` and `stages` copied from that result. |

A missing decision input produces the domain outcome and its named gap.
In IT-004, a declared bad-fixture negative has `actual_result: failed`.
Its `matches_expected` is `true` only when the failure step, reason and gaps
match the registry declaration. It can contribute to a passing suite while
its actual result stays `failed`. An unmet executable prerequisite has
`actual_result: blocked` and `matches_expected: false` and fails the suite.
`WIND-NEG-VERSION` uses separate bad-fixture and prerequisite invocations so
the two actual results remain distinct.

Quoin SHALL preserve the meaning of the revision 1 decisions. A revised
fixture uses a new revision, keeps existing identities for the
same subjects and cases, and never reuses a decision ID for a changed
meaning. Consumers report unsupported versions or revisions before producing a
decision. Wind cases are additive to the released customer journey registry
(IT-004). The registry owns stack selection, input identity, per-assertion
results, safe evidence references and source-project routing. The manifest
case IDs above are new registry entries.
Each registry outcome keeps independent rehearsal and client acceptance
separate from the automated observation. Existing journey fixtures, release
gates and operational evidence records can still be read and exercised.

### Trust boundaries and publication

| Owner | Authority and handoff |
| --- | --- |
| PLAT / `quoin` | Shared scenario and replay contract, fixture publication (PLAT-2472), offline acceptance registry (Regulated 11), evidence integration and Dossier projections. Existing baseline, asset, signed report and advisory-clock contracts own their production semantics. PLAT-2473 adapts two offline inventory exports and keeps provenance and row rejections. PLAT-2482 is demand-gated, outside replay. |
| PLAT / `quire-rs`, `quire-cli`, Regulated 10 | Qualified source identity and navigation, configured-entitlement and telemetry-path replay, with separate declared authority, execution and coverage. Preserve the original T7 evidence and PLAT-2457 audience boundaries. |
| `engineering-assurance` and Dossier | Retain content identity, attributable evidence and verification results. The supplier issuer signs its release disclosure. The operator reviewer signs the local decision separately, after verifying its own evidence and scope. |
| AGE / reference simulator and presentation (`filament-site` visual source) | Consume public-safe scenario facts and captured factory evidence. Presentation cannot create evidence or approve a release. |
| QSL / `filament-driver` and `filament-spec-language` | Own the optional monitor, native request, rule and output. Replay is possible from admitted captured bytes. |
| OBS / isolated observability lab (`ix-local-observability` conventions) | Own local-only collection, optional dashboards, exception demonstration and teardown. Core acceptance works with no monitor, lab or external service. |

Local structured logs and events can correlate a fresh `run_id` per execution
with the stable case ID and fixture revision. Metric labels may
use the bounded case-domain and outcome vocabularies only. Run IDs,
subject IDs and content digests are excluded from labels. The semantic
comparison excludes execution IDs, timing diagnostics and local paths.
Independent runs from clean directories with identical inputs compare equal
on the decision object serialized using [FR-098](./FR-098-semantic-and-identity-parity.md)
RFC 8785 encoding through `quire-canonical`. Compare the encoded bytes without
a terminal newline. A version label containing `Français` retains the UTF-8
character `ç` even when an input encodes it as `\u00e7`.
Arrays preserve only declared semantic order. A recorded tool output is
labeled as recorded even when consumed by an actual local replay.

Publication SHALL build each audience's document from a recursive field
allowlist before signing or release.

| Audience | Admitted scenario data |
| --- | --- |
| Operator | The decision object, typed case records and cited source artifacts the operator may read, including local identity, approvals, inventory, grant paths and incident evidence. |
| Supplier release | The existing signed export fields for issuer, disclosed release identity and digest, scope, requirements, tested assumptions, limitations and references to included evidence bytes. Only artifacts marked `shared` or `public` may be included, and their subject and scope must match the disclosed release. |
| Supplier maintenance | The Quoin Dossier projection owned by PLAT-2457. A closed object with `scenario_id`, `fixture_revision`, `equipment_id: T7`, `action: read_vibration`, the approved `interval`, `as_of`, `outcome`, `gap_codes` drawn from the public set below, and `evidence_refs` of IDs resolving only to included `shared` or `public` artifacts approved for T7 maintenance. Omit operator roles, identities, group paths, nonapproved commands and fleet or release data. The supplier approval window is visible even when a closure gap remains. |
| Public | A closed JSON object with `schema_version: 1`, `scenario_id`, `fixture_revision` and `observations`. Each observation has `label` (approved public text label), `outcome` (decision outcome enum) and `gap_codes` (sorted subset of `missing_evidence`, `partial_coverage`, `stale_inventory`, `stale_access`, `conflicting_evidence`, `retest_required`). The project supplies an explicit mapping of public labels to approved synthetic decisions. Observations are sorted by label. |

Reject references that would require excluded bytes to verify. Content paths,
filenames, hashes, source row keys, error text, timestamps and nested metadata
appear only when admitted by the audience contract. An audience view's hashes
identify its own included bytes. Retain independent verification and the
signed local decision under operator access. Local processing uses synthetic
files and local stubs and cannot connect to production equipment or issue
commands.

## Schema

`WindReplayV1` specifies the operator decision object. `clock.stages` copies
the supplied FR-266 stage records. The decision and audience constraints
above also apply.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://agent-ix.github.io/quoin/schemas/wind-replay-v1.schema.json",
  "title": "WindReplayV1",
  "type": "object",
  "properties": {
    "schema_version": {"const":1},
    "scenario_id": {"const":"wind-reference"},
    "fixture_revision": {"type":"integer","minimum":1,"maximum":2147483647},
    "case_id": {"$ref":"#/$defs/local_id"},
    "as_of": {"$ref":"#/$defs/instant"},
    "known_at": {"$ref":"#/$defs/instant"},
    "decisions": {
      "type": "array",
      "items": {"$ref":"#/$defs/decision"},
      "minItems": 1,
      "maxItems": 256,
      "uniqueItems": true
    },
    "tools": {
      "type": "array",
      "items": {"$ref":"#/$defs/tool"},
      "minItems": 0,
      "maxItems": 16,
      "uniqueItems": true
    }
  },
  "required": [
    "schema_version",
    "scenario_id",
    "fixture_revision",
    "case_id",
    "as_of",
    "known_at",
    "decisions",
    "tools"
  ],
  "additionalProperties": false,
  "$defs": {
    "local_id": {"type":"string","maxLength":64,"pattern":"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"},
    "instant": {
      "type": "string",
      "maxLength": 20,
      "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$",
      "format": "date-time"
    },
    "interval": {
      "type": "object",
      "properties": {"from":{"$ref":"#/$defs/instant"},"until":{"$ref":"#/$defs/instant"}},
      "required": ["from","until"],
      "additionalProperties": false
    },
    "label": {
      "type": "string",
      "maxLength": 256,
      "pattern": "^[^\\u0000-\\u001f\\u007f-\\u009f]+$",
      "minLength": 1
    },
    "ids": {
      "type": "array",
      "items": {"$ref":"#/$defs/local_id"},
      "minItems": 0,
      "maxItems": 256,
      "uniqueItems": true
    },
    "nonempty_ids": {
      "type": "array",
      "items": {"$ref":"#/$defs/local_id"},
      "minItems": 1,
      "maxItems": 256,
      "uniqueItems": true
    },
    "outcome": {
      "enum": [
        "allowed",
        "out_of_scope",
        "residual_access",
        "closed",
        "eligible",
        "accepted",
        "withheld",
        "confirmed",
        "excluded",
        "pending",
        "violation",
        "unknown"
      ]
    },
    "subject": {
      "type": "object",
      "properties": {"site_id":{"$ref":"#/$defs/local_id"},"equipment_id":{"$ref":"#/$defs/local_id"}},
      "required": ["site_id","equipment_id"],
      "additionalProperties": false
    },
    "tool": {
      "type": "object",
      "properties": {
        "repository": {
          "type": "string",
          "maxLength": 129,
          "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}/[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"
        },
        "version": {"$ref":"#/$defs/label"},
        "mode": {"enum":["simulated","recorded","live_local"]},
        "artifact_id": {"$ref":"#/$defs/local_id"}
      },
      "required": ["repository","version","mode"],
      "additionalProperties": false
    },
    "access": {
      "type": "object",
      "properties": {
        "declared": {"enum":["allowed","out_of_scope"]},
        "configured": {"enum":["present","absent","unknown"]},
        "grant_ids": {"$ref":"#/$defs/ids"}
      },
      "required": ["declared","configured","grant_ids"],
      "additionalProperties": false
    },
    "audit": {
      "type": "object",
      "properties": {
        "interval": {"$ref":"#/$defs/interval"},
        "known_at": {"$ref":"#/$defs/instant"},
        "snapshot_ids": {"$ref":"#/$defs/ids"},
        "completeness": {"enum":["full","partial","unknown"]},
        "event_ids": {"$ref":"#/$defs/ids"}
      },
      "required": ["interval","known_at","snapshot_ids","completeness","event_ids"],
      "additionalProperties": false
    },
    "clock": {
      "type": "object",
      "properties": {
        "advisory_record_id": {"$ref":"#/$defs/local_id"},
        "clock_record_id": {"$ref":"#/$defs/local_id"},
        "clock_result_id": {"$ref":"#/$defs/local_id"},
        "receipt_ids": {"$ref":"#/$defs/ids"},
        "stages": {"type":"array","minItems":1,"maxItems":1,"items":{"$ref":"#/$defs/clock_stage"}}
      },
      "required": ["advisory_record_id","clock_record_id","clock_result_id","receipt_ids","stages"],
      "additionalProperties": false
    },
    "clock_stage": {
      "type": "object",
      "properties": {
        "stage_id": {"const":"early_warning"},
        "due_at": {"$ref":"#/$defs/instant"},
        "status": {"enum":["due","overdue","sent_on_time","sent_late"]},
        "receipt_id": {"$ref":"#/$defs/local_id"}
      },
      "required": ["stage_id","due_at","status"],
      "additionalProperties": false
    },
    "decision": {
      "type": "object",
      "properties": {
        "decision_id": {"$ref":"#/$defs/local_id"},
        "subject": {"$ref":"#/$defs/subject"},
        "kind": {"enum":["access","rollout","advisory","monitor"]},
        "outcome": {"$ref":"#/$defs/outcome"},
        "basis_ids": {"$ref":"#/$defs/ids"},
        "gap_codes": {"$ref":"#/$defs/ids"},
        "owner_id": {"$ref":"#/$defs/local_id"},
        "release_id": {"$ref":"#/$defs/local_id"},
        "previous_decision_id": {"$ref":"#/$defs/local_id"},
        "access": {"$ref":"#/$defs/access"},
        "audit": {"$ref":"#/$defs/audit"},
        "clock": {"$ref":"#/$defs/clock"}
      },
      "required": ["decision_id","subject","kind","outcome","basis_ids","gap_codes","owner_id"],
      "additionalProperties": false
    }
  }
}
```

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-267-AC-1 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-267-AC-2 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-267-AC-3 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-267-AC-4 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-267-AC-5 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-267-AC-6 | Operator-only canary values in contents, metadata, filenames, identifiers and digests are absent from both supplier projections and the public output. The signed supplier release verifies with its own included evidence. A wrong local subject or untrusted operator signer leaves acceptance unavailable. | Test |
| FR-267-AC-7 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |

> **CR note (2026-12-22, PLAT-2744):** FR-267-AC-1 to FR-267-AC-5 and
> FR-267-AC-7 are withdrawn. They said what a page shows about a case. Quoin
> publishes the expected decisions and calculates none of them. The rules above
> stay as the explanation of these decisions.
> [Dossier FR-306](ix://agent-ix/dossier/FR-306) now states the withdrawn
> criteria for its pages, except what FR-267-AC-7 said about missing samples and
> a pending verdict.

## Dependencies

- [FR-266](./FR-266-wind-reference-scenario.md) owns fixture structure and
  identity. [FR-060](./FR-060-operational-evidence-intake-report.md) owns
  operational intake and clocked obligation discharge. Scenario outcomes
  supply no operational discharge.
- [IT-006](../integration/IT-006-wind-reference-offline-replay.md) defines
  integration acceptance and the architecture review record.
