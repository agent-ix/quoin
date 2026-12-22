---
id: RESIDUAL-DIAGNOSTICS
title: Residual T7 diagnostics group
type: access_group
object: access_group
tenant: cedar
relationships:
  - {type: has_member, target: 'ix://example/wind-identity/VENDOR'}
  - {type: owned_by_principal, target: 'ix://example/wind-identity/OP-GROUP-ADMIN'}
---
# The unintended membership survives after the approval window.
