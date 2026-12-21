---
id: FR-073
title: "data_schema by emitted-schema path"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-020"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-070"
    type: "depends_on"
---

# FR-073: data_schema by emitted-schema path

## Description

Where a module declares a `semantic` block, an object type's `data_schema` SHALL
reference the module's emitted JSON Schema by relative path instead of
carrying an inline schema, so that the archetype's structural contract is the
compiled one.

## Rationale

Ticket #293 mapping (d). Inline `{type: object}` types nothing. Emission itself is the module repository's
build (filament-core-data compiler, FR-118-AC-3); Quoin verifies what ships.

## Behavior

- The `data_schema` value SHALL accept the reference form `{ schema: <relative path> }` in addition to the current inline object form.
- If an object carries `schema` together with any other key, then Quoin SHALL reject it as ambiguous.
- If the referenced file is missing, unreadable, not JSON, or not a JSON Schema 2020-12 document with an `$id`, then Quoin SHALL reject the manifest naming the path and the reason.
- If the path escapes the module root by `..` or by symlink, then Quoin SHALL reject the manifest naming the path.
- Every `$ref` in the referenced schema SHALL resolve within the module's shipped bundle, whose base is `https://schemas.agent-ix.org/<org>/<repo>/` and carries no module version, or the semantic-core bundle `https://schemas.agent-ix.org/semantic-core/<version>/`.
- If a `$ref` names an unshipped file or forms a cycle that the resolver cannot close, then Quoin SHALL reject the manifest naming the `$ref`. A semantic-core `$ref` resolves against the shipped bundle by file name; its version segment is compared with nothing.
- Quoin SHALL ship the semantic-core JSON Schema bundle at each supported version so resolution needs no network read.
- A Cargo Git checkout SHALL build the embedded semantic contract using pinned Rust schema exports and Quoin's committed sweep schema. The compiled contract SHALL materialize those schema bytes at their established runtime paths.
- Where a module declares a `semantic` block and an object type still carries an inline `data_schema`, Quoin SHALL emit a `warning` `semantic.inline-data-schema` naming the object type and the migration (FR-074).
- Quire SHALL validate each extracted `FieldDecl` against the semantic-core `FieldDecl.json` and the archetype's extracted record against the referenced `<Name>.json` (`agent-ix/quire-rs#388`).

## Constraints

| ID | Constraint | Type | Validation |
|---|---|---|---|
| FR-073-CON-1 | Quoin SHALL perform no network read to resolve a schema reference. Every referenced file ships inside the module or the semantic-core bundle embedded from the pinned Rust schema crate. | Offline | Integration test with network disabled |
| FR-073-CON-2 | A module without a `semantic` block SHALL keep the inline `data_schema` form valid with no warning. | Compatibility | Existing-fixture suite |

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-073-AC-1 | `data_schema: { schema: schemas/Entity.json }` installs, and the fixture artifact's declaration set validates against `FieldDecl.json` while its record validates against `Entity.json`. | Test |
| FR-073-AC-2 | A missing, non-JSON, or `$id`-less file fails naming the path and reason. | Test |
| FR-073-AC-3 | An unshipped `$ref` and a `$ref` cycle each fail naming the `$ref`. The clause comparing a semantic-core `$ref` version with a recorded version is withdrawn: Quoin records no version, so nothing remains to compare. | Test |
| FR-073-AC-4 | Inline `data_schema` under a module with a `semantic` block yields `semantic.inline-data-schema`; without a `semantic` block it is silent. | Test |
| FR-073-AC-5 | A path escaping the module root by `..` or by symlink is rejected; `{ schema, type: object }` is rejected as ambiguous. | Test |
| FR-073-AC-6 | In a checkout without `node_modules`, the compiled contract materializes the pinned semantic-core schemas under `schemas/semantic-core`, common and package-manifest schemas under `schemas/filament-core-data`, the module-manifest schema under `schemas`, and the sweep-report schema at the contract root, preserving their bytes. | Test |

## Dependencies

- **Upstream**: [FR-070](./FR-070-semantic-module-manifest-extension.md), [FR-029](./FR-029-consume-the-quire-json-contract.md) (schemas taken from the published package or linked engine), semantic-core emitted schemas (`agent-ix/filament-core-data` FR-033)
- **Downstream**: `agent-ix/quire-rs#388`, module tickets, [FR-074](./FR-074-legacy-authoring-forms.md)
