---
id: AST-001
title: "SAMPLE OrderService"
type: governed_asset
object: governed_asset
asset_kind: system
criticality: critical
---
# OrderService

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| name | String | 1..1 | |

## Relationships

| Name | Verb | Target | Multiplicity |
|---|---|---|---|
| owner | owned_by_unit | ix://example-org/example-kb/UNT-001 | 0..1 |
