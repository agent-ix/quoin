# What the supplier did, beside what it was allowed to do

This example compares the exported logs of the T7 maintenance window with the
access that was approved for it. One command reads both and writes the tables
[below](#reported-actions-beside-approved-access).

The rows of the source `AUDIT` belong to the T7 story: the supplier read vibration data,
and its one command was denied. The rows of `SYNTHETIC-LOCAL-AUDIT` are a "what if". They
show how a breach would look, and they are not part of what happened to T7. Turbine T8
exists only in this "what if".

Every identity, approval and log row is synthetic. The rows stand for statements of
the logging systems. Quoin did not observe an action, and the command is no monitor.

## Inputs

[`requests/window-comparison.json`](../requests/window-comparison.json) names them:

- **The approved access** in `../inputs`, the same records as in the
  [walkthrough](../README.md): grant `G-T7` allows Ilan Roque (`VENDOR` in the records),
  visiting engineer of Mere Turbine Works, to read the vibration of T7 from 09:00 to 11:00. The flow records declare two places for the readings,
  `HISTORIAN` and `SUPPLIER-ANALYTICS`. Each snapshot states when it
  was observed. The open access snapshot counts until 10:30, and a row after that time
  is undecided.
- **Two logs of the source `AUDIT`**, `audit-t7-open.jsonl` and
  `audit-t7-expired.jsonl`. They hold the rows and the stated coverage of the two
  audit exports in the wind reference fixture, `tests/fixtures/wind-reference/v1`. The
  first is complete from 09:00 to 09:05. The second is partial from 10:55 to 11:00 and
  has no rows.
- **One log of the source `SYNTHETIC-LOCAL-AUDIT`**, `synthetic-local-audit.jsonl`,
  the "what if", with cases that the fixture does not have: a read of turbine T8, an
  export to a place that no flow declares, and a change of settings that was denied and
  then done. This source does not state which time its export covers.
- **The names**: which principal, permission, turbine and data sink the words of the
  logs mean. A clock tolerance of 0 seconds says that all clocks agree. For a real
  system, state how far its clock can be off.

## Run it

Build the command and install the modules as in the
[walkthrough](../README.md#build-and-run-the-engine). Then run, from the root of the
repository:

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
./rust/target/debug/quoin access-comparison \
  --request docs/examples/wind-farm-maintenance-window/requests/window-comparison.json \
  "${MODULES[@]}"
```

The command ends with exit code 1 and the diagnostic `CORE_REJECTED`, because three
actions do not agree with the approved access. Add `--json` for the typed report. To
write a log of your own, start from the output of `quoin access-comparison --schema`.

## How to read the result

- The T8 read is done without permission: `G-T7` covers T7 only.
- The export went to `UNDECLARED-EXPORT`. The read itself was allowed, but no declared
  flow leads there.
- The change of settings is in two lists. Nobody approved it, and the source reports
  that it denied the same attempt.
- The dispatch was denied, and no row reports that it was done.
- `AUDIT` covers five of the 120 minutes. From 09:05 to 10:55 nobody supplied log data,
  and the last five minutes are incomplete. What happened then is open. The empty
  second log does not show that nothing happened.

The rules are in
[FR-293](../../../../spec/functional/FR-293-compare-reported-actions-with-approved-access.md).

<!-- output of quoin access-comparison: begin -->

## Reported actions beside approved access

Tenant `cedar`, from 2026-02-10T09:00:00Z to 2026-02-10T11:00:00Z.
Status: partial. Something below is undecided, not covered or damaged.

### Allowed and done

| Time | Source and rows | Actor | Action | Item | Destination | Approved access |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-02-10T09:01:01Z | `AUDIT`: `EV-T7-HIST-EXEC` executed, `EV-T7-HIST-ATTEMPT` attempted | `VENDOR` | `read_vibration` | `T7` | `HISTORIAN` | allowed by `ix://example/wind-access/G-T7` |
| 2026-02-10T09:02:01Z | `AUDIT`: `EV-T7-SUP-EXEC` executed, `EV-T7-SUP-ATTEMPT` attempted | `VENDOR` | `read_vibration` | `T7` | `SUPPLIER-ANALYTICS` | allowed by `ix://example/wind-access/G-T7` |

### Done without permission

| Time | Source and rows | Actor | Action | Item | Destination | Approved access |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-02-10T09:04:00Z | `SYNTHETIC-LOCAL-AUDIT`: `SYN-T8-READ` executed | `VENDOR` | `read_vibration` | `T8` | `HISTORIAN` | no grant |
| 2026-02-10T09:04:41Z | `SYNTHETIC-LOCAL-AUDIT`: `SYN-T7-SETTINGS-EXEC` executed, `SYN-T7-SETTINGS-DENIED` denied | `VENDOR` | `change_settings` | `T7` |  | no grant |

### Sent to an unexpected place

| Time | Source and rows | Actor | Action | Item | Destination | Approved access |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-02-10T09:04:30Z | `SYNTHETIC-LOCAL-AUDIT`: `SYN-T7-UNEXPECTED-EXPORT` executed | `VENDOR` | `read_vibration` | `T7` | `UNDECLARED-EXPORT` | allowed by `ix://example/wind-access/G-T7` |

### Denied but done

| Time | Source and rows | Actor | Action | Item | Destination | Approved access |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-02-10T09:04:41Z | `SYNTHETIC-LOCAL-AUDIT`: `SYN-T7-SETTINGS-EXEC` executed, `SYN-T7-SETTINGS-DENIED` denied | `VENDOR` | `change_settings` | `T7` |  | no grant |

### Denied, no execution reported

| Time | Source and rows | Actor | Action | Item | Destination | Approved access |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-02-10T09:03:01Z | `AUDIT`: `EV-T7-DISPATCH-DENIED` denied, `EV-T7-DISPATCH-ATTEMPT` attempted | `VENDOR` | `dispatch` | `T7` |  | no grant |

### Undecided

None in the supplied rows.

### Covered time

| Source | Item | From | To | State |
| --- | --- | --- | --- | --- |
| `AUDIT` | `T7` | 2026-02-10T09:00:00Z | 2026-02-10T09:05:00Z | `covered` |
| `AUDIT` | `T7` | 2026-02-10T09:05:00Z | 2026-02-10T10:55:00Z | `not_covered` |
| `AUDIT` | `T7` | 2026-02-10T10:55:00Z | 2026-02-10T11:00:00Z | `partial` |
| `SYNTHETIC-LOCAL-AUDIT` | `T7` | 2026-02-10T09:00:00Z | 2026-02-10T11:00:00Z | `not_covered` |
| `SYNTHETIC-LOCAL-AUDIT` | `T8` | 2026-02-10T09:00:00Z | 2026-02-10T11:00:00Z | `not_covered` |

### Logs

| Source | Log | Export | Exported at | Rows |
| --- | --- | --- | --- | --- |
| `AUDIT` | `../replay/audit-t7-open.jsonl` | `AUDIT-T7-OPEN` | 2026-02-10T09:05:00Z | 6 |
| `AUDIT` | `../replay/audit-t7-expired.jsonl` | `AUDIT-T7-EXPIRED` | 2026-02-10T11:00:00Z | 0 |
| `SYNTHETIC-LOCAL-AUDIT` | `../replay/synthetic-local-audit.jsonl` | `SYNTHETIC-LOCAL-AUDIT-1` | 2026-02-10T09:05:00Z | 4 |

### Problems in the logs

| Log | Line | Problem |
| --- | --- | --- |
| `../replay/audit-t7-expired.jsonl` |  | `no_rows` |
| `../replay/synthetic-local-audit.jsonl` |  | `no_coverage_stated` |

### Rows outside the window

None in the supplied rows.

### Approved snapshots

| In force from | To | Repository | Revision | Coverage |
| --- | --- | --- | --- | --- |
| 2026-02-10T09:00:00Z | 2026-02-10T11:00:00Z | `example/wind-access` | `ACCESS-T7-OPEN` | `complete` |
| 2026-02-10T09:00:00Z | 2026-02-10T11:00:00Z | `example/wind-facility` | `wind-v1` | `complete` |
| 2026-02-10T09:00:00Z | 2026-02-10T11:00:00Z | `example/wind-flow` | `wind-v1` | `complete` |
| 2026-02-10T09:00:00Z | 2026-02-10T11:00:00Z | `example/wind-identity` | `wind-v1` | `complete` |

### What this does not show

- Each row is a statement of the source that exported it. Quoin did not observe the action, and this comparison is no monitor.
- A missing row does not mean that nothing happened, also not in a covered period: a source reports only what it records.
- That an export is complete is a statement of its source. That a row was changed before the export is not visible here.
- The periods in which the approved records were in force, whether the condition of a grant held, the meaning of the names and the clock tolerances are statements of the person who made the request.
- That an action was allowed does not say that it was done correctly, or that the data arrived.

<!-- output of quoin access-comparison: end -->
