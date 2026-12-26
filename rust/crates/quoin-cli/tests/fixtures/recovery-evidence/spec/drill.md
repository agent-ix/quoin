---
id: DRL-001
title: "SAMPLE OrderServiceRestoreDrill"
type: recovery_drill
object: recovery_drill
record_source: exercise
environment: "recovery sandbox"
started: 2026-12-01T02:00:00Z
ended: 2026-12-01T04:30:00Z
result: passed
measured_downtime_minutes: 150
measured_data_loss_minutes: 10
# SAMPLE: the interval is far longer than a real one so that this stays in effect.
validity_interval:
  start: 2026-12-01T04:30:00Z
  end: 2125-01-01
relationships:
  - {type: drills, target: "ix://example-org/example-kb/AST-001"}
  - {type: follows, target: "ix://example-org/example-kb/RUN-001"}
  - {type: restores_from, target: "ix://example-org/example-kb/BKP-001"}
  - {type: measured_against, target: "ix://example-org/example-kb/RTG-001"}
  - {type: performed_by, target: "ix://example-org/example-kb/PRN-001"}
---
# [DRL-001] SAMPLE OrderServiceRestoreDrill

SAMPLE RECORD: an invented drill of an invented system, signed with a test key.
It is evidence of nothing.

The order service was restored from backup into the recovery sandbox.

## Steps

| Step | Result | Finished At |
|---|---|---|
| Provision an empty database | passed | 2026-12-01T02:40:00Z |
| Restore the latest snapshot | passed | 2026-12-01T03:55:00Z |
| Check order totals | passed | 2026-12-01T04:30:00Z |

## Corrective Actions

| Action | Reference |
|---|---|
| Add the backup key to the restore runbook | RUN-001 |

## Signature

```text
-----BEGIN SSH SIGNATURE-----
U1NIU0lHAAAAAQAAADMAAAALc3NoLWVkMjU1MTkAAAAgyz/o+OZaIKXtgQHYKN3RXc5hfW
oXPJDlROy3D4znBWUAAAA4cXVvaW4tcmVjb3ZlcnktZHJpbGw6aXg6Ly9leGFtcGxlLW9y
Zy9leGFtcGxlLWtiL0FTVC0wMDEAAAAAAAAABnNoYTUxMgAAAFMAAAALc3NoLWVkMjU1MT
kAAABA68seUiAIiX2DqPHUAqKIqEZ4627tnAEbOkQ0nliqu4impytkePmUfqnF+SKL8qva
PsRaJPCEEzDiPzpZ+wMCBQ==
-----END SSH SIGNATURE-----
```
