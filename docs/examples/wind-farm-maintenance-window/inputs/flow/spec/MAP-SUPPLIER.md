---
id: MAP-SUPPLIER
title: Deliver T7 vibration to supplier analytics
type: field_mapping
object: field_mapping
kind: transform
operation: copy
relationships:
  - {type: maps_from, target: 'ix://example/wind-flow/T7-VIBRATION'}
  - {type: maps_to, target: 'ix://example/wind-flow/SUP-VIBRATION'}
---
# Declared supplier mapping
