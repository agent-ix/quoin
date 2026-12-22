# Offline access and sink correlation

This is a small evidence walkthrough composed from the merged access and
field-lineage queries. It is not a replay service or a monitor. It joins
declared paths, effective access decisions, and supplied audit observations by
their synthetic actor, action, item, destination, event time, and deployed
version. A supplied event is never presented as an engine decision. The
declaration/access comparison is not a claim that a transfer was observed.

The canonical source is `tests/fixtures/wind-reference/v1` (relative to the repository root). Its
`AUDIT-T7-OPEN` artifact is a full snapshot for `[09:00,09:05)` known at
09:05Z, and supplies both executed `read_vibration` events (to `HISTORIAN` and
`SUPPLIER-ANALYTICS`) and an attempted/denied `dispatch` with no execution in
that fully covered interval. The `AUDIT-T7-EXPIRED` artifact is a partial
snapshot for `[10:55,11:00)` known at 11:00Z (four of five units). Its empty
rows do not establish that no event occurred.

`synthetic-observations.json` is a separate, explicitly attributed input for
two cases absent from the immutable fixture: an executed T8 read by the
supplier, and an executed T7 read sent to an undeclared export destination.
It contains metadata only, no telemetry values or operational payload.

## Reproduce the engine results

From the repository root, reuse the build and pinned `.module-home` setup in
the parent [wind maintenance walkthrough](../README.md). That walkthrough
provides exact install commands in `../modules/SOURCES.md`. It builds the
merged CLI with `ix-build` and runs it locally; the only network access is
the initial pinned module install. With those prerequisites installed:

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
./rust/target/debug/quoin effective-access \
  --request docs/examples/wind-farm-maintenance-window/requests/access-open.json \
  "${MODULES[@]}" | jq '{as_of:.request.as_of, absence, decisions:[.decisions[]|{action:.action.value,decision,grants:[.candidates[].path.hops[]|select(.step=="grant_recipient").reached]}],status}'
./rust/target/debug/quoin field-lineage \
  --request docs/examples/wind-farm-maintenance-window/requests/lineage-open.json \
  "${MODULES[@]}" | jq '{as_of:.request.as_of,status,paths:[.paths[].hops[0].mapping],destinations:(.destinations|with_entries(.value |= {declaration,access:[.access.decisions[]?|{principal,decision}]}))}'
```

The focused engine outputs are:

```json
{"as_of":"2026-02-10T09:00:00Z","absence":"deny","decisions":[{"action":"read_vibration","decision":"allow","grants":["ix://example/wind-access/G-T7"]}],"status":"complete"}
```

```json
{"as_of":"2026-02-10T09:00:00Z","status":"complete","paths":["ix://example/wind-flow/MAP-HISTORIAN","ix://example/wind-flow/MAP-SUPPLIER"],"destinations":{"ix://example/wind-flow/HISTORIAN":{"declaration":"declared","access":[{"principal":"ix://example/wind-access/DIAGNOSTICS","decision":"allow"},{"principal":"ix://example/wind-identity/VENDOR","decision":"allow"}]},"ix://example/wind-flow/SUPPLIER-ANALYTICS":{"declaration":"declared","access":[{"principal":"ix://example/wind-access/DIAGNOSTICS","decision":"allow"},{"principal":"ix://example/wind-identity/VENDOR","decision":"allow"}]},"ix://example/wind-flow/T7-SENSOR":{"declaration":"declared","access":[{"principal":"ix://example/wind-access/DIAGNOSTICS","decision":"allow"},{"principal":"ix://example/wind-identity/VENDOR","decision":"allow"}]}}}
```

For the unmatched T8 observation, the fixture has no T8 access snapshot or
T8 effective-access request. The event therefore remains a supplied,
unmatched observation; it is not evaluated using the T7 allow result, and its
access decision is unknown. The undeclared-export URI has no modeled sink
endpoint in the complete lineage snapshot. Adding it as a request destination
returns `invalid_lineage_request` because the endpoint does not resolve. Its
declaration verdict is therefore unassessed, not structurally absent. The T7
read allow result is distinct from this unassessed sink.

The event correlation can be reproduced with projections over the two
supplied streams. These commands retain provenance and coverage metadata:

```sh
jq '{snapshot:.snapshot|{record_id,source_id,artifact_id,known_at,coverage,expected_count,seen_count,completeness}, observations:[.rows[]|{record_id,source_id,artifact_id,known_at,occurred_at,actor_id,action,item_id:.equipment_id,destination_id:.recipient,event,attempt_id}]}' \
  tests/fixtures/wind-reference/v1/artifacts/audit-t7-open.json
jq '{artifact_id,provenance,observations}' \
  docs/examples/wind-farm-maintenance-window/replay/synthetic-observations.json
jq '{snapshot:.snapshot|{record_id,source_id,artifact_id,known_at,coverage,expected_count,seen_count,completeness},coverage_units}' \
  tests/fixtures/wind-reference/v1/artifacts/audit-t7-expired.json
```

The engine queries do not consume audit data. This projection sequence joins
the independently supplied rows with engine reports by actor, action, item,
destination and UTC event time, while retaining each evidence cutoff and
source coverage. Fixture audit observations have no deployed version field,
so `deployed_version` is `unknown`; replay-tool and dependency versions are
separate fields in the synthetic artifact. This run used Quoin
`0.46.0-3-gbe3e236c` with quire-rs `0.72.0` at `eeb122d5`. The expired source
reports a missing observation interval as partial coverage, not as proof that
no action occurred.

The exact whole reports can be inspected directly, avoiding the jq projection:

```sh
./rust/target/debug/quoin effective-access --request docs/examples/wind-farm-maintenance-window/requests/access-open.json "${MODULES[@]}"
./rust/target/debug/quoin field-lineage --request docs/examples/wind-farm-maintenance-window/requests/lineage-open.json "${MODULES[@]}"
```

## Correlated evidence ledger

| Supplied event | Declared path / sink | Engine effective access at 09:00Z | Supplied observation and source | Correlation result |
| --- | --- | --- | --- | --- |
| `EV-T7-HIST-EXEC`, `VENDOR` / `read_vibration` / T7 / `HISTORIAN` | `T7-VIBRATION` → `MAP-HISTORIAN` → declared `HISTORIAN` sink | allow through `G-T7` | executed at 09:01:01Z; `AUDIT-T7-OPEN`, full coverage `[09:00,09:05)`, known 09:05Z | Declared sink and allowed action match supplied destination. This records an observed event, not proof of payload contents or sink receipt. |
| `EV-T7-SUP-EXEC`, `VENDOR` / `read_vibration` / T7 / `SUPPLIER-ANALYTICS` | `T7-VIBRATION` → `MAP-SUPPLIER` → declared supplier analytics sink | allow through `G-T7` | executed at 09:02:01Z; same full audit artifact and cutoff | Declared sink and allowed action match supplied destination. |
| `EV-T7-DISPATCH-ATTEMPT` + `EV-T7-DISPATCH-DENIED`, `VENDOR` / `dispatch` / T7 | No matching declared telemetry path is asserted | no dispatch decision in the query result; `absence: deny` | attempted 09:03:00Z, denied 09:03:01Z; same full artifact | Request/denial is observed; there is no supplied executed event. A denial is not an execution. |
| `SYN-T7-UNMATCHED-READ`, `VENDOR` / `read_vibration` / T8 / `HISTORIAN` | T7 flow path is scoped to T7; this event's T8 item does not match that declaration | unknown: no T8 effective-access snapshot or request is present | executed 09:04:00Z, known 09:05Z; `PLAT-2453-SYNTHETIC-OBSERVATIONS-1` | Supplied observation is unmatched to this T7 case; no T8 engine decision is claimed. |
| `SYN-T7-UNEXPECTED-EXPORT`, `VENDOR` / `read_vibration` / T7 / `UNDECLARED-EXPORT` | Field lineage declares historian and supplier analytics only; the extra endpoint is unresolved | allow on the action; sink declaration verdict unassessed | executed 09:04:30Z, known 09:05Z; same separately authored synthetic artifact | Supplied destination is outside the declared modeled sinks. No structural-absence claim, receipt claim, or Quoin monitor verdict is made. |
| `AUDIT-T7-EXPIRED` (no rows) | T7 flow declarations remain separate from observation coverage | open snapshot's query is not a later decision | partial, four of five units, `[10:55,11:00)`, known at 11:00Z | Coverage gap only. The empty rows cannot support “no access” or “no export.” |

The only engine outputs in this walkthrough are the `effective-access` and
`field-lineage` reports above. The correlations and mismatch labels in the
table are human-readable comparisons of those reports with attributed source
records; they are not a third tool verdict. The engine report's `status` is
complete for the requested query inputs, which does not upgrade the separate
audit snapshot's completeness. Event time, observation time and engine query
time remain distinct. The engine version is captured at run time with `./rust/target/debug/quoin
--version`; the command output is `0.46.0-3-gbe3e236c` for the build used
while preparing this walkthrough. This is the Quoin binary version, not the
quire-rs dependency version. Cargo resolved quire-rs `v0.72.0` at
`eeb122d5` in that same build. Record both values with any replay output so
engine and dependency versions are not conflated. The synthetic input
identifies its demonstration context without asserting a binary version.

No absence claim follows from the partial expired snapshot. No live service,
authorization service, Cedar evaluation, QSL evaluation, raw clinical values,
or operational payload is used.
