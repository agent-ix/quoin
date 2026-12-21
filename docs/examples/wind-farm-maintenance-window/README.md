# T7 wind farm maintenance window

This offline walkthrough uses the immutable wind reference fixture revision 1
from `tests/fixtures/wind-reference/v1`. It shows how an operator's declared
approval and the configured group path agree during a maintenance window,
then how a second, unapproved group leaves access behind after expiry. No live
service or equipment is involved.

The operator and asset owner is **North Reach Wind** (`NORTH-OP`). The
supplier is **Mere Turbine Works** (`MERE-SUP`), whose only diagnostician is
`VENDOR`. **`OP-APPROVER`** issues approval `A-T7`; **`OP-GROUP-ADMIN`** is the
administrator recorded on both membership paths and is the corrective-action
owner. These identities and roles are in `artifacts/identities.json` and
`records.json`.

## Replay the four point queries

The T7 approval is for `read_vibration` on `LEGACY/T7`, from 09:00 inclusive
to 11:00 exclusive UTC on 2026-02-10. The configured `DIAGNOSTICS` grant and
`VENDOR` membership use the same interval. Configuration changes
(`change_settings`) and dispatch are separate actions; the approval does not
cover either one.

For each row, select the case in `manifest.json`, load only its `input_ids`
from `records.json` and the named artifacts, then compare with the matching
file in `expected/`. The complete fixture is under version control and the
case clocks are fixed, so these queries are repeatable without the wall clock.

| Query (`as_of`) | Declared authority | Configured path | Expected result |
| --- | --- | --- | --- |
| `WIND-T7-BEFORE` (08:59:59) | `A-T7` is not active yet | No active T7 grant | `WF-D001`: `out_of_scope`, configured `absent` |
| `WIND-T7-OPEN` (09:00:00) | `A-T7` allows `read_vibration` | `M-T7` → `DIAGNOSTICS` → `G-T7` | `WF-D002`: `allowed`, configured `present`, grant `G-T7` |
| `WIND-T7-EXPIRED` (11:00:00) | `A-T7` has expired | `M-RESIDUAL` → `RESIDUAL-DIAGNOSTICS` → `G-RESIDUAL` still exists | `WF-D003`: `residual_access`, declared `out_of_scope`, configured `present`, owner `OP-GROUP-ADMIN`; the audit coverage is partial |
| `WIND-T7-CLOSED` (11:15:00) | `A-T7` remains expired | Fresh full `ACCESS-T7-CLOSED` has no T7 memberships or grants | `WF-D004`: `closed`, configured `absent` |

Read the expected decision objects directly:

```sh
jq '.decisions[] | {decision_id, outcome, owner_id, access}' tests/fixtures/wind-reference/v1/expected/WIND-T7-BEFORE.json
jq '.decisions[] | {decision_id, outcome, owner_id, access, audit}' tests/fixtures/wind-reference/v1/expected/WIND-T7-OPEN.json
jq '.decisions[] | {decision_id, outcome, owner_id, access, audit}' tests/fixtures/wind-reference/v1/expected/WIND-T7-EXPIRED.json
jq '.decisions[] | {decision_id, outcome, owner_id, access}' tests/fixtures/wind-reference/v1/expected/WIND-T7-CLOSED.json
```

The boundary is visible in the fixture: `A-T7` and `G-T7` stop at exactly
11:00, while the distinct residual path is active from 10:30 through 12:00.
The correction is to remove that remaining membership and grant. The closed
case cites both the expired and fresh closed snapshots, and closure is only
established by the fresh full snapshot. A partial post-removal snapshot would
leave closure unknown.

## Check permitted actions and destinations

`WIND-T7-OPEN` records two allowed vibration reads: `VENDOR` reads to
`HISTORIAN` (`EV-T7-HIST-ATTEMPT` / `EV-T7-HIST-EXEC`) and
`SUPPLIER-ANALYTICS` (`EV-T7-SUP-ATTEMPT` / `EV-T7-SUP-EXEC`). It separately
records a `dispatch` attempt and denial, with no execution in the fully
covered interval. The approval itself names only `read_vibration`, so it
does not confer `change_settings` or `dispatch` access.

Inspect the source rows and the expected decision without copying or
modifying fixture data:

```sh
jq '.rows[] | {record_id, actor_id, action, event, attempt_id, recipient}' tests/fixtures/wind-reference/v1/artifacts/audit-t7-open.json
jq '.decisions[0] | {decision_id, outcome, basis_ids, access, audit}' tests/fixtures/wind-reference/v1/expected/WIND-T7-OPEN.json
jq '.decisions[0] | {decision_id, outcome, owner_id, basis_ids, access, gap_codes}' tests/fixtures/wind-reference/v1/expected/WIND-T7-EXPIRED.json
```

These are fixture decision examples, not a claim that an event was executed
by a live monitor or service. The expected objects have `tools: []`; PLAT-2453
covers replaying supplied runtime and audit observations separately from a
monitor verdict. The audit rows here contain event metadata and destinations,
not vibration values or operational payloads.

## Reset

The committed `v1` inputs are immutable. To experiment, copy the complete
`tests/fixtures/wind-reference/v1` directory to a new local directory and
discard that copy when finished. Do not edit the committed artifacts.

The normative scenario and output semantics are in
[`FR-266`](../../../spec/functional/FR-266-wind-reference-scenario.md),
[`FR-267`](../../../spec/functional/FR-267-wind-reference-replay.md), and
[`IT-006`](../../../spec/integration/IT-006-wind-reference-offline-replay.md).
