---
id: DIAGNOSTICS
title: T7 diagnostics group
type: access_group
object: access_group
tenant: cedar
relationships:
  - {type: has_member, target: 'ix://example/wind-identity/VENDOR'}
  - {type: owned_by_principal, target: 'ix://example/wind-identity/OWNER'}
---
# VENDOR is a member during the approved window.
