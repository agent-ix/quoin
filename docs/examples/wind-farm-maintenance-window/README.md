# T7 wind farm maintenance window

**North Reach Wind** runs a made-up wind farm, and **Mere Turbine Works** supplies its
turbines. On 2026-02-10 Mere may read the vibration data of turbine T7 from 09:00 to
11:00 UTC, and nothing else. The approval ends at 11:00. Mere can still read the data at
11:00, through a second group that no approval names. By 11:15 that access is gone.

T7 is one turbine of the farm. The same wind reference also holds the turbines T-01 to
T-04, and their firmware update on 2026-12-21 is a separate story with separate access.

This offline walkthrough joins two evidence sets:

- The immutable wind reference revision 1 at `tests/fixtures/wind-reference/v1`, which owns case identities, UTC times, declared approval, source observations, and the authored expected decision objects.
- The small local corpus under `inputs/`, which projects those access and flow records into Quoin's merged effective-access and field-lineage query interfaces. The query commands use complete, pinned local distributions of the upstream Architecture, Security, Governance, ISO artifact, Process artifact, Business and Safety modules. Governance supplies the canonical `regulated-assurance` policy.

Every identity and input is synthetic. The walkthrough does not query live
services or equipment. Setup downloads the build dependencies and the pinned module packages;
the queries then run locally against committed inputs. The query corpus is a
deterministic translation of the T7 scenario, not an extra runtime
observation. Its results below come from the merged `quoin` binary; they are
kept separate from the wind fixture's authored expected objects.

The operator and asset owner is **North Reach Wind** (`NORTH-OP`). The
supplier is **Mere Turbine Works** (`MERE-SUP`), whose visiting engineer
**Ilan Roque** diagnoses the turbine. **Noor Halvard**, North site manager, issues
approval `A-T7`; **Jorun Askeland**, access administrator, administers the
membership and owns the corrective action on the residual path. The records and the
command output below quote these people by code:

| In the records | Name | Job | Company |
| --- | --- | --- | --- |
| `VENDOR` | Ilan Roque | Visiting engineer | Mere Turbine Works |
| `OP-APPROVER` | Noor Halvard | North site manager, approves changes | North Reach Wind |
| `OP-GROUP-ADMIN` | Jorun Askeland | Access administrator | North Reach Wind |

The wind fixture records those identities in
`tests/fixtures/wind-reference/v1/artifacts/identities.json` and the approval
in `records.json`.

## Build and run the engine

You need:

- a checkout of this repository (`git clone https://github.com/agent-ix/quoin.git`);
- [rustup](https://rustup.rs) and a C compiler; rustup installs the toolchain that
  `rust-toolchain.toml` names;
- Node.js with `npm`, which downloads the modules from the public npm registry;
- `jq`.

Run the commands on this page in `bash`. From the repository root, build the CLI once:

```sh
cd rust
cargo build --locked -p quoin-cli --bin quoin
cd ..
```

Build from source: this walkthrough uses `access-comparison` and request fields
that are newer than the `@agent-ix/quoin` 0.53.0 npm package.

Install the pinned module packages once using the commands in
[`modules/SOURCES.md`](modules/SOURCES.md). The local installed copies are
ignored by Git; the example queries use those exact roots without following
moving tags or relying on the user's global module catalog.

Each member of a request states its `observation`: when its source was in the state
that the records show, and until when the records count. The access records count
until their source next changes. The open window, for example, was observed at 09:00
and counts until 10:30, when the residual grant of the expired window starts.

Run the four access queries against their dated, complete synthetic snapshots:

```sh
MODULES=(
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-iso
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-process
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-business
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-safety
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-architecture
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-security
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-governance
)
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-before.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,access_snapshot:[.members[]|select(.repo=="example/wind-access")|{revision,coverage}],absence,decisions:[.decisions[]|{action:.action.value,decision,grants:[.candidates[].path.hops[]|select(.step=="grant_recipient").reached]}],status}'
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-open.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,access_snapshot:[.members[]|select(.repo=="example/wind-access")|{revision,coverage}],absence,decisions:[.decisions[]|{action:.action.value,decision,grants:[.candidates[].path.hops[]|select(.step=="grant_recipient").reached]}],status}'
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-expired.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,access_snapshot:[.members[]|select(.repo=="example/wind-access")|{revision,coverage}],absence,decisions:[.decisions[]|{action:.action.value,decision,grants:[.candidates[].path.hops[]|select(.step=="grant_recipient").reached]}],status}'
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-closed.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,access_snapshot:[.members[]|select(.repo=="example/wind-access")|{revision,coverage}],absence,decisions:[.decisions[]|{action:.action.value,decision,grants:[.candidates[].path.hops[]|select(.step=="grant_recipient").reached]}],status}'
```

Actual output from those commands:

```json
{"as_of":"2026-02-10T08:59:59Z","access_snapshot":[{"revision":"ACCESS-T7-BEFORE","coverage":"complete"}],"absence":"deny","decisions":[],"status":"complete"}
{"as_of":"2026-02-10T09:00:00Z","access_snapshot":[{"revision":"ACCESS-T7-OPEN","coverage":"complete"}],"absence":"deny","decisions":[{"action":"read_vibration","decision":"allow","grants":["ix://example/wind-access/G-T7"]}],"status":"complete"}
{"as_of":"2026-02-10T11:00:00Z","access_snapshot":[{"revision":"ACCESS-T7-EXPIRED","coverage":"complete"}],"absence":"deny","decisions":[{"action":"read_vibration","decision":"allow","grants":["ix://example/wind-access/G-RESIDUAL"]}],"status":"complete"}
{"as_of":"2026-02-10T11:15:00Z","access_snapshot":[{"revision":"ACCESS-T7-CLOSED","coverage":"complete"}],"absence":"deny","decisions":[],"status":"complete"}
```

The 09:00 result follows `VENDOR` → `DIAGNOSTICS` → `G-T7` →
`read_vibration` → `T7`. At 11:00, the original grant is expired and the
independent `RESIDUAL-DIAGNOSTICS` path still allows the read. `change_settings`
and `dispatch` are separate permission records with no applicable grant. The
request API evaluates every reachable action for the principal, so the
action-specific checks below select each permission from the complete report
and resolve a missing decision through its `absence: deny` result. The 11:15
request uses a new full snapshot with no active T7 membership or grant and
finds no effective path.

Check the two separately declared permissions against the open snapshot:

```sh
MODULES=(
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-iso
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-process
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-business
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-safety
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-architecture
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-security
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-governance
)
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-open.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,action:"change_settings",permission:"ix://example/wind-facility/PERM-change-settings",decision:([.decisions[]|select(.action.value=="change_settings")|.decision][0]//.absence),matching_decisions:([.decisions[]|select(.action.value=="change_settings")]|length),status}'
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-open.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,action:"dispatch",permission:"ix://example/wind-facility/PERM-dispatch",decision:([.decisions[]|select(.action.value=="dispatch")|.decision][0]//.absence),matching_decisions:([.decisions[]|select(.action.value=="dispatch")]|length),status}'
```

Actual output:

```json
{"as_of":"2026-02-10T09:00:00Z","action":"change_settings","permission":"ix://example/wind-facility/PERM-change-settings","decision":"deny","matching_decisions":0,"status":"complete"}
{"as_of":"2026-02-10T09:00:00Z","action":"dispatch","permission":"ix://example/wind-facility/PERM-dispatch","decision":"deny","matching_decisions":0,"status":"complete"}
```

### Ask the records of the open window about a later time

The same records say nothing about 11:05, because they stop at 10:30. The answer is
unknown, not denied, and the gap says why:

```sh
MODULES=(
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-iso
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-process
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-business
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-safety
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-architecture
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-security
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-governance
)
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-open-late.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,access_snapshot:[.members[]|select(.repo=="example/wind-access")|{revision,coverage}],absence,decisions:[.decisions[]|{action:.action.value,decision}],gaps:[.gaps[]|{code,repo,reference}],status}'
```

Actual output:

```json
{"as_of":"2026-02-10T11:05:00Z","access_snapshot":[{"revision":"ACCESS-T7-OPEN","coverage":"stale"}],"absence":"unknown","decisions":[{"action":"read_vibration","decision":"unknown"}],"gaps":[{"code":"stale_source","repo":"example/wind-access","reference":"ACCESS-T7-OPEN: observed at 2026-02-10T09:00:00Z, fresh until 2026-02-10T10:30:00Z, asked for 2026-02-10T11:05:00Z"}],"status":"partial"}
```

## Trace the telemetry fields

The flow corpus starts at `T7-VIBRATION` and declares two mapping branches:
`MAP-HISTORIAN` reaches `HISTORIAN`, and `MAP-SUPPLIER` reaches
`SUPPLIER-ANALYTICS`. Each request binds those destinations to the T7 asset
and the `read_vibration` action. The source sensor location is also bound so
the complete report has no missing-access-binding gap.

Run the downstream field-lineage query at the same four times:

```sh
MODULES=(
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-iso
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-artifacts-process
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-business
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-safety
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-architecture
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-security
  --module docs/examples/wind-farm-maintenance-window/.module-home/filament/modules/spec-objects-governance
)
./rust/target/debug/quoin field-lineage --request docs/examples/wind-farm-maintenance-window/requests/lineage-before.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,status,paths:[.paths[].hops[0].mapping],historian:{declaration:.destinations["ix://example/wind-flow/HISTORIAN"].declaration,vendor_access:([.destinations["ix://example/wind-flow/HISTORIAN"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")},supplier_analytics:{declaration:.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].declaration,vendor_access:([.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")}}'
./rust/target/debug/quoin field-lineage --request docs/examples/wind-farm-maintenance-window/requests/lineage-open.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,status,paths:[.paths[].hops[0].mapping],historian:{declaration:.destinations["ix://example/wind-flow/HISTORIAN"].declaration,vendor_access:([.destinations["ix://example/wind-flow/HISTORIAN"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")},supplier_analytics:{declaration:.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].declaration,vendor_access:([.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")}}'
./rust/target/debug/quoin field-lineage --request docs/examples/wind-farm-maintenance-window/requests/lineage-expired.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,status,paths:[.paths[].hops[0].mapping],historian:{declaration:.destinations["ix://example/wind-flow/HISTORIAN"].declaration,vendor_access:([.destinations["ix://example/wind-flow/HISTORIAN"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")},supplier_analytics:{declaration:.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].declaration,vendor_access:([.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")}}'
./rust/target/debug/quoin field-lineage --request docs/examples/wind-farm-maintenance-window/requests/lineage-closed.json "${MODULES[@]}" | jq -c '{as_of:.request.as_of,status,paths:[.paths[].hops[0].mapping],historian:{declaration:.destinations["ix://example/wind-flow/HISTORIAN"].declaration,vendor_access:([.destinations["ix://example/wind-flow/HISTORIAN"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")},supplier_analytics:{declaration:.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].declaration,vendor_access:([.destinations["ix://example/wind-flow/SUPPLIER-ANALYTICS"].access.decisions[]? | select(.principal=="ix://example/wind-identity/VENDOR") | .decision][0] // "no effective path")}}'
```

Actual output from those commands:

```json
{"as_of":"2026-02-10T08:59:59Z","status":"complete","paths":["ix://example/wind-flow/MAP-HISTORIAN","ix://example/wind-flow/MAP-SUPPLIER"],"historian":{"declaration":"declared","vendor_access":"no effective path"},"supplier_analytics":{"declaration":"declared","vendor_access":"no effective path"}}
{"as_of":"2026-02-10T09:00:00Z","status":"complete","paths":["ix://example/wind-flow/MAP-HISTORIAN","ix://example/wind-flow/MAP-SUPPLIER"],"historian":{"declaration":"declared","vendor_access":"allow"},"supplier_analytics":{"declaration":"declared","vendor_access":"allow"}}
{"as_of":"2026-02-10T11:00:00Z","status":"complete","paths":["ix://example/wind-flow/MAP-HISTORIAN","ix://example/wind-flow/MAP-SUPPLIER"],"historian":{"declaration":"declared","vendor_access":"allow"},"supplier_analytics":{"declaration":"declared","vendor_access":"allow"}}
{"as_of":"2026-02-10T11:15:00Z","status":"complete","paths":["ix://example/wind-flow/MAP-HISTORIAN","ix://example/wind-flow/MAP-SUPPLIER"],"historian":{"declaration":"declared","vendor_access":"no effective path"},"supplier_analytics":{"declaration":"declared","vendor_access":"no effective path"}}
```

Field lineage establishes the two **declared** routes and carries the access
decision for the bound T7 asset. It does not claim a telemetry read or export
occurred. The wind fixture separately supplies an allowed read to the
historian, an allowed read to supplier analytics, and a denied dispatch
attempt in `WIND-T7-OPEN`. Those audit rows contain event metadata and
destinations, not vibration values or operational payloads; their expected
object has `tools: []` and is not a live monitor verdict.

## Compare what was done with what was allowed

`quoin access-comparison` reads the approved access and the exported logs of the
window and lists each reported action: allowed and done, done without permission, sent
to an unexpected place, or denied but done. It also names the time for which nobody
supplied log data. [`replay/README.md`](replay/README.md) has the command and its
output for this window.

## Keep fixture expectations separate

The normative source fixture's authored outputs are still useful as a
scenario check. They are not the engine results above. Inspect them separately:

```sh
jq '.decisions[0] | {decision_id,outcome,owner_id,access}' tests/fixtures/wind-reference/v1/expected/WIND-T7-BEFORE.json
jq '.decisions[0] | {decision_id,outcome,owner_id,access,audit}' tests/fixtures/wind-reference/v1/expected/WIND-T7-OPEN.json
jq '.decisions[0] | {decision_id,outcome,owner_id,access,audit}' tests/fixtures/wind-reference/v1/expected/WIND-T7-EXPIRED.json
jq '.decisions[0] | {decision_id,outcome,owner_id,access}' tests/fixtures/wind-reference/v1/expected/WIND-T7-CLOSED.json
```

The expected cases are `out_of_scope/absent` before the window,
`allowed/present` during it, `out_of_scope/present` at expiry with
`G-RESIDUAL` and partial audit coverage, then `closed/absent` after the
administrator removes the surviving path and a fresh full snapshot confirms
closure. This comparison separates declared authority from configured access
without treating incomplete audit coverage as proof that no action occurred.

## Reset

All files under this example are synthetic, committed inputs. To experiment,
copy the complete `inputs/` directory and edit only the copy. The published
wind fixture remains immutable.

The normative contracts are [`FR-266`](../../../spec/functional/FR-266-wind-reference-scenario.md),
[`FR-267`](../../../spec/functional/FR-267-wind-reference-replay.md),
[`FR-268`](../../../spec/functional/FR-268-effective-access.md),
[`FR-269`](../../../spec/functional/FR-269-field-lineage.md),
[`FR-293`](../../../spec/functional/FR-293-compare-reported-actions-with-approved-access.md), and
[`IT-006`](../../../spec/integration/IT-006-wind-reference-offline-replay.md).
