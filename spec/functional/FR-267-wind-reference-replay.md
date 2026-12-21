---
id: FR-267
title: "Replay wind reference decisions with scoped evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: implements
  - target: "ix://agent-ix/quoin/FR-266"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-060"
    type: references
---

# FR-267: Replay wind reference decisions with scoped evidence

## Description

When an isolated consumer replays a named wind reference case, it SHALL
produce the same semantic decisions from the same fixture bytes, case clock
and tool stack. Decisions remain scoped to that case, its evidence and its
audience. The replay runs offline against synthetic inputs.

## Inputs

The [FR-266 manifest](./FR-266-wind-reference-scenario.md) supplies the fixture
and the exact record IDs for each case. The caller selects a case, exact tool
versions and an audience. The manifest supplies `as_of` (domain time) and
`known_at` (evidence cutoff). The caller also supplies the installed
tool identities when reproducing real tool output. The fixture authors pin
the supported stack for each runnable case. The runner probes the pin using
the respective tool's public interface and reports `blocked` if an executable
is missing or its version differs.

## Behavior

### Time, authority and decision rules

- The replay SHALL evaluate domain time exclusively at `as_of`, using only
  listed records with `known_at` at or before the case cutoff. Wall time,
  timezone, file timestamps, import order and cache state cannot affect
  decisions. Future observations and effective changes cannot answer a
  present query. A superseded source record remains visible on replay at the
  old cutoff. A later cutoff takes an eligible successor for the same
  decision input and leaves the earlier case and its outputs intact.
- A point snapshot is fresh when its age at `as_of` is 0–900 seconds inclusive.
  The end of event coverage is exclusive. A full snapshot requires matching
  expected and seen coverage counts and zero rejected or conflicting rows
  within the requested scope. Counts measure source-declared coverage units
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
  needs a fresh full snapshot after the relevant removal showing no active
  path, with the old grant and its administrator still traceable. Attempts,
  recorded denials and executions come from their own events. The replay
  keeps potential destinations and observed recipients separate.
- An installation digest joins a supplier release only on an exact, unique
  digest. A named or expected release identifies the baseline. A signed
  supplier package verifies release, issuer, tested configuration, included
  requirements, assumptions, limitations and disclosed evidence under the
  existing signed export contract. Local rollout eligibility additionally
  requires a fresh full inventory, matching installed and tested
  configuration, an active installation approval for the installed release,
  and a fresh full access snapshot without an out-of-condition action.
  Missing or stale inputs yield `unknown`. A fresh known mismatch yields
  `withheld` with the conflicting input and the responsible actor. A
  confirmed correction requires new full exports and a review record tied
  to that release and those exports. `eligible` records a testable match
  to conditions. Only a separate signed operator review can record
  `accepted`. A verified supplier package alone yields no local acceptance.
  A rollback is a new instance on the earlier release, and current
  eligibility is evaluated again against its baseline and evidence.
- For a covered equipment identity, a fresh uniquely identified installed
  release in the advisory's affected set yields `confirmed`, another known
  release yields `excluded`, and incomplete, missing, stale or conflicting
  inventory yields `unknown`. The source pack revision, immutable awareness
  time, mitigation owner, corrective release, incident review and staged
  receipt evidence join the existing reporting-clock exercise. Only a
  deliberate new awareness record recomputes that exercise. Duplicate input
  keeps one advisory fact and one per-unit result. Receipt delivery uses a
  local stub. A current decision records its earlier evidence when
  superseded. The advisory replay leaves the original PLAT-2463 journey
  independently runnable.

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

For `WIND-T7-OPEN`, the listed audit snapshot covers 09:00:00 through
09:05:00 UTC and is known by 09:05:00. The access decision remains at 09:00:00.
Audit rows are presented as subsequently observed events in that stated
interval, with a separate audit coverage claim and case cutoff of 09:05:00.
Other T7 cases have cutoff equal to their decision time.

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
the access path. T-04 has `FW-1` still installed, with its earlier
installation retained in history. Marks on the shared fixture timeline
describe read-only assurance decisions.

| Case ID | Decision ID | Expected result |
| --- | --- | --- |
| `WIND-FLEET-ROLLOUT` | `WF-D011` (T-01), `WF-D012` (T-02), `WF-D013` (T-03), `WF-D014` (T-04) | In order, `eligible`, `withheld` with `scope_override` and retest required, `unknown` with `stale_inventory`, and `withheld` with `prior_release`. The T-02 permission is a configured path. Its separate audit rows report an attempted and denied settings action, with no execution claim. |
| `WIND-FLEET-ADVISORY` | `WF-D021` through `WF-D024` in equipment order | `ADV-FW-2` confirms T-01 and T-02, keeps T-03 unknown, and excludes T-04. The local T-02 override changes rollout eligibility without changing installed-release impact. Missing inventory stays unknown. |
| `WIND-FLEET-RETEST` | `WF-D031` (T-02) at 10:31:00 | Preserve `WF-D012`. New full access and inventory exports at 10:30:00 show that the override is removed and the installed configuration matches. A 10:31:00 operator retest cites both exports and `REQ-BRAKE-VIEW`. The decision is `eligible`. |
| `WIND-FLEET-ACCEPTED` | `WF-D032` (T-02) at 10:32:00 | `OP-REVIEWER` supplies a signed `accepted` review of the same subject, release, requirement and exports as `WF-D031`. The decision is `accepted` with `WF-D031` as its previous decision. |
| `WIND-FLEET-ROLLBACK` | `WF-D041` (T-01) at 10:46:00 | A new operator-approved baseline effective at 10:45:00 names `FW-1`. The new rollback instance at 10:45:00 references the prior T-01 instance. Inventory and access observed at 10:46:00 confirm eligibility for the old release. `WF-D011` and the historical confirmed advisory result remain replayable at the initial cutoff. |
| `WIND-FLEET-ADVISORY-UPDATE` | `WF-D051` (T-02) at 11:00:00 | A corrected advisory known at 10:40:00 replaces awareness time 09:55:00 with 09:50:00. The existing clock derives stages using the corrected time and the same pinned source pack and local-stub receipts. T-02 has installed the corrective `FW-3` according to a full 10:59:00 snapshot, so the current impact is `excluded`. The amended clock and original staged results retain their own cutoff and source records. |

The optional `WIND-BRAKE-EXAMPLE` cases use driver
[FR-025](ix://agent-ix/filament-driver/FR-025). The synthetic example expects
brake indication on every observed sample with speed at or above 18 RPM.
Samples at 17 with no brake and at 18 and 19 with brake leave that
infinite-trace rule pending. A valid sample at 18 or 19 with no brake settles a
violation. A delayed, malformed, or interrupted stream keeps an explicit
coverage gap with its captured tool events and summary. Timing expectations
come from the pinned local input and its interval, including the explicit
dropped observation. Replay preserves the reported logical verdict
independently of completeness. QSL-4958 owns the pinned rule, captured bytes
and detailed monitor vectors. These readings and verdicts concern synthetic
records and carry no physical safety claim.

### Decision records and replay compatibility

The operator replay returns one JSON object with `schema_version: 1`,
`scenario_id`, `fixture_revision`, `fixture_digest` (the manifest bytes),
`case_id`, `as_of`, `known_at`, `decisions` (sorted by decision ID) and
`tools` (0–16 entries sorted by repository and version). Each tool entry
records `repository` as a local ID, exact `version` as a text label, and
`mode` = `simulated`, `recorded`, or `live_local`. Captured output
retains its original mode and tool identity with its artifact reference.
Each decision has these fields.

| Field | Wire value |
| --- | --- |
| `decision_id` | Stable, manifest-declared local ID, unique within a fixture revision |
| `subject` | Object with `site_id` and `equipment_id` |
| `kind` | `access`, `rollout`, `advisory`, or `monitor` |
| `outcome` | `allowed`, `out_of_scope`, `residual_access`, `closed`, `eligible`, `accepted`, `withheld`, `confirmed`, `excluded`, `pending`, `violation`, or `unknown` |
| `basis_ids`, `gap_codes` | Sorted lists of record IDs and local IDs. Gap codes include `missing_evidence`, `partial_coverage`, `stale_inventory`, `stale_access`, `conflicting_evidence`, `scope_override`, `prior_release` and `retest_required`. |
| `owner_id` | Actor responsible for the decision or the visible corrective action |
| `release_id`, `previous_decision_id` | Optional local IDs. Required release ID for a known joined release, optional ID of the superseded decision where present. |
| `access` | Required for kind `access`, forbidden otherwise. Object with `declared` = `allowed` or `out_of_scope`, `configured` = `present`, `absent`, or `unknown`, and sorted `event_ids` and `grant_ids`. |

A missing required decision input produces a case result with a named gap or
the runner's `blocked` state for an unmet executable prerequisite. An
unsupported version, digest mismatch and invalid fixture are admission
errors. A declared, expected negative fixture assertion is a regressible
check. A skipped, blocked or unexpected assertion failure yields a
nonpassing run and retains its explicit reason.

The replay SHALL preserve the meaning of revision 1 outputs. A revised
fixture uses a new revision and digest, keeps existing identities for the
same subjects and cases, and never reuses a decision ID for a changed
meaning. Consumers report unsupported versions or revisions before producing a
decision. The cases are additive to the released customer journey registry
(PLAT-2459) and use its case IDs, pinned stack, fixture revision and digest,
per-assertion expected/actual/coverage/results, safe evidence references and
source-project routing. The manifest case IDs above are new registry entries.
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

The run envelope retains a local `run_id` (a fresh local ID per execution)
and the stable case ID, fixture digest, tool identities and artifact digests.
Structured logs and events can include this `run_id`. Metric labels may
use the bounded case-domain and outcome vocabularies only. Run IDs,
subject IDs and content digests are excluded from labels. The semantic
comparison excludes the run envelope, timing diagnostics and local paths.
Independent runs from clean directories with identical inputs compare equal
on the serialized decision object, using UTF-8 JSON with object keys sorted
in ASCII order, no insignificant whitespace and a single terminal LF.
Arrays preserve only declared semantic order. A recorded tool output is
labeled as recorded even when consumed by an actual local replay.

Publication SHALL build each audience's document from a recursive field
allowlist before signing or release.

| Audience | Admitted scenario data |
| --- | --- |
| Operator | The decision object, typed case records and cited source artifacts the operator may read, including local identity, approvals, inventory, grant paths and incident evidence. |
| Supplier | The existing signed export fields for issuer, disclosed release identity and digest, scope, requirements, tested assumptions, limitations and references to included evidence bytes. Only artifacts marked `shared` or `public` may be included, and their subject and scope must match the disclosed release. |
| Public | A closed JSON object with `schema_version: 1`, `scenario_id`, `fixture_revision` and `observations`. Each observation has `label` (approved public text label), `outcome` (decision outcome enum) and `gap_codes` (sorted subset of `missing_evidence`, `partial_coverage`, `stale_inventory`, `stale_access`, `conflicting_evidence`, `retest_required`). The project supplies an explicit mapping of public labels to approved synthetic decisions. Observations are sorted by label. |

Reject references that would require excluded bytes to verify. Content paths,
filenames, hashes, source row keys, error text, timestamps and nested metadata
appear only when admitted by the audience contract. An audience view's hashes
identify its own included bytes. Retain independent verification and the
signed local decision under operator access. Local processing uses synthetic
files and local stubs and cannot connect to production equipment or issue
commands.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-267-AC-1 | At 09:00 and 11:00 UTC the T7 declared decision changes exactly at the boundaries and the residual configured path remains visible through its administrator until full fresh closure evidence. | Test |
| FR-267-AC-2 | An absent, stale, partial or conflicting source prevents claims of absence or closure. An authorization record without matching events never supplies an event or recipient. | Test |
| FR-267-AC-3 | The four initial rollout decisions and the retest and rollback match the expected results, with immutable prior decisions. Wrong-release, missing-signer or unsupported-scope evidence never supplies eligibility or acceptance. | Test |
| FR-267-AC-4 | Advisory classifications match all four expected units. A duplicate is idempotent and the corrected awareness produces a separately attributable recomputation using only local receipt evidence. | Test |
| FR-267-AC-5 | Two clean offline runs produce byte-identical decisions from the pinned stack while giving distinct local run IDs. An unsupported input, absent required executable or mismatched version never yields a passing case. | Test |
| FR-267-AC-6 | Operator-only canary values in contents, nested metadata, filenames, identifiers and digests are absent from supplier and public outputs. The supplier's included evidence verifies offline using the existing signature contract. | Test |
| FR-267-AC-7 | Recorded, simulated and live-local provenance survive replay. Missing samples leave a coverage gap and a pending verdict stays distinct from a violation. Offline core acceptance succeeds without the optional monitor or lab. | Test |

## Dependencies

- [FR-266](./FR-266-wind-reference-scenario.md) owns fixture structure and
  identity. [FR-060](./FR-060-operational-evidence-intake-report.md) owns
  operational intake and clocked obligation discharge. Scenario outcomes
  supply no operational discharge.
- [IT-005](../integration/IT-005-wind-reference-offline-replay.md) defines
  integration acceptance and the architecture review record.
