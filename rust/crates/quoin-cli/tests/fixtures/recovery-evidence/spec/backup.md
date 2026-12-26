---
id: BKP-001
title: "SAMPLE OrderDatabaseBackup"
type: backup
object: backup
interval_minutes: 15
retention_days: 35
# State the last check only when there was one, both keys together.
checked_on: 2026-12-01
check_result: passed
relationships:
  - {type: backs_up, target: "ix://example-org/example-kb/AST-001"}
---
<!-- backup authoring skeleton (spec-objects-operational). Contract:
     - interval_minutes and retention_days are whole numbers, at least one.
     - checked_on and check_result (passed or failed) come together, or not at
       all when the backup was never checked. Never assume a check date.
     - "## Location", "## Key" and "## Key Held At": one inline-code line each.
       Name the key; never write its value.
     - Exactly one frontmatter backs_up relationship, naming the system
       (a governed_asset). -->
# [BKP-001] OrderDatabaseBackup

Snapshots of the order database, kept away from the system they protect.

## Location

`Backup account, second region, bucket orders-db`

## Key

`orders-backup encryption key`

## Key Held At

`Operations safe, sealed envelope 4`
