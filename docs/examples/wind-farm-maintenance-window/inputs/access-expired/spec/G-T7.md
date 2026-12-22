---
id: G-T7
title: Expired T7 vibration grant
type: grant
object: grant
tenant: cedar
decision: allow
validity_interval: {start: '2026-02-10T09:00:00Z', end: '2026-02-10T11:00:00Z'}
relationships:
  - {type: granted_to, target: 'ix://example/wind-access/DIAGNOSTICS'}
  - {type: confers_permission, target: 'ix://example/wind-facility/PERM-read-vibration'}
  - {type: applies_to_scope, target: 'ix://example/wind-facility/T7'}
  - {type: approval_participant, target: 'ix://example/wind-identity/VENDOR'}
  - {type: approval_participant, target: 'ix://example/wind-identity/OP-APPROVER'}
---
# The original grant is retained but expired at the query time.
