---
id: RTG-001
title: "SAMPLE OrderServiceRecoveryTarget"
type: recovery_target
object: recovery_target
max_downtime_minutes: 240
max_data_loss_minutes: 15
test_interval_days: 36500
relationships:
  - {type: target_for, target: "ix://example-org/example-kb/AST-001"}
  - {type: set_by, target: "ix://example-org/example-kb/PRN-001"}
---
<!-- recovery_target authoring skeleton (spec-objects-operational). Contract:
     - max_downtime_minutes and max_data_loss_minutes are whole minutes, zero
       or more; test_interval_days is whole days, at least one.
     - Links are frontmatter relationships: exactly one target_for (the
       governed_asset), and at
       least one set_by naming who set the target. -->
# [RTG-001] OrderServiceRecoveryTarget

The order service is back within four hours and loses at most fifteen minutes
of orders.
